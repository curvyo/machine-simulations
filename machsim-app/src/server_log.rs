//! The log of an owned server: the file it goes to, the files kept, and the last lines the app shows.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::SystemTime;

/// Log files kept, the one of the server being started included.
pub const KEEP_FILES: usize = 20;
/// Lines the drawer keeps.
pub const TAIL_LINES: usize = 500;

/// `$XDG_STATE_HOME/machsim/logs`, else `$HOME/.local/state/machsim/logs`; none when neither is set (no shared `/tmp`
/// name: the caller logs inside the app's private folder then).
#[must_use]
pub fn log_dir(state_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let base = match (state_home, home) {
        (Some(state), _) if !state.is_empty() => PathBuf::from(state),
        (_, Some(home)) if !home.is_empty() => PathBuf::from(home).join(".local/state"),
        _ => return None,
    };
    Some(base.join("machsim/logs"))
}

/// [`log_dir`] of this process's environment.
#[must_use]
pub fn default_log_dir() -> Option<PathBuf> {
    log_dir(std::env::var_os("XDG_STATE_HOME"), std::env::var_os("HOME"))
}

/// `server-<YYYYMMDD-HHMMSS>-<pid>.log`; the time is UTC (no time zone database without a dependency).
#[must_use]
pub fn file_name(at: SystemTime, pid: u32) -> String {
    let seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (year, month, day) = civil(seconds / 86_400);
    let rest = seconds % 86_400;
    format!(
        "server-{year:04}{month:02}{day:02}-{:02}{:02}{:02}-{pid}.log",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// The date of a day count since 1970-01-01 (Howard Hinnant's `civil_from_days`).
pub(crate) fn civil(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// Removes the oldest `server-*.log` files of `dir` until `keep - 1` are left, so that a new one makes `keep`.
/// The names sort by time; anything else in the folder stays.
pub fn make_room(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut logs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        // Regular files only: a link or a folder named like a log is none of ours.
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("server-")
                        && Path::new(name)
                            .extension()
                            .is_some_and(|extension| extension == "log")
                })
        })
        .collect();
    logs.sort();
    let excess = logs.len().saturating_sub(keep.saturating_sub(1));
    for old in logs.into_iter().take(excess) {
        drop(std::fs::remove_file(old));
    }
}

/// The last [`TAIL_LINES`] lines of the log, oldest first.
#[derive(Debug, Default, Clone)]
pub struct Tail {
    lines: VecDeque<String>,
}

impl Tail {
    /// Adds a line; the oldest goes when there are more than [`TAIL_LINES`].
    pub fn push(&mut self, line: String) {
        if self.lines.len() == TAIL_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    /// The lines, oldest first.
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(String::as_str)
    }

    /// The newest line.
    #[must_use]
    pub fn last(&self) -> Option<&str> {
        self.lines.back().map(String::as_str)
    }

    /// How many lines are kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// No line yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Forgets everything (a new server starts a new log).
    pub fn clear(&mut self) {
        self.lines.clear();
    }
}

/// Reads `stream` line by line on a thread, writes each line to `file` and sends it on `lines`; ends at end of file.
pub fn pump(
    stream: impl Read + Send + 'static,
    file: Arc<Mutex<File>>,
    lines: Sender<String>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut raw = Vec::new();
        loop {
            raw.clear();
            if !matches!(reader.read_until(b'\n', &mut raw), Ok(n) if n > 0) {
                return;
            }
            let text = String::from_utf8_lossy(&raw);
            let line = text.trim_end_matches(['\n', '\r']).to_owned();
            {
                // A poisoned lock only means a panic in the other pump; the file is still good.
                let mut file = file
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                drop(writeln!(file, "{line}"));
            }
            if lines.send(line).is_err() {
                return;
            }
        }
    })
}
