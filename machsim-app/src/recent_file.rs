//! The recent setups file of the start screen: `$XDG_STATE_HOME/machsim/recent.toml`, else `~/.local/state/machsim/`
//! (spec s9ke part B criterion 34). The text is `machsim_core::recent`'s; this reads and writes the file.

use std::ffi::OsString;
use std::path::PathBuf;

use machsim_core::recent::{RecentSetup, parse, remember, write};

/// `<state>/machsim/recent.toml` for the given `XDG_STATE_HOME` and `HOME`; `None` without either.
#[must_use]
pub fn path(state_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let base = match state_home {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(home.filter(|home| !home.is_empty())?).join(".local/state"),
    };
    Some(base.join("machsim").join("recent.toml"))
}

/// The file of this process's environment.
#[must_use]
pub fn default_path() -> Option<PathBuf> {
    path(
        std::env::var_os("XDG_STATE_HOME"),
        std::env::var_os("HOME"),
    )
}

/// The setups in the file; a missing or unreadable file is an empty list.
#[must_use]
pub fn load(file: &std::path::Path) -> Vec<RecentSetup> {
    std::fs::read_to_string(file)
        .map(|text| parse(&text))
        .unwrap_or_default()
}

/// Puts `setup` first in the file (an equal one moves up, at most eight stay) and returns the list now. A file that cannot
/// be written leaves the list in memory only: the list is the app's convenience, not data.
pub fn push(file: &std::path::Path, list: &[RecentSetup], setup: RecentSetup) -> Vec<RecentSetup> {
    let list = remember(list, setup);
    if let Some(folder) = file.parent() {
        drop(std::fs::create_dir_all(folder));
    }
    drop(std::fs::write(file, write(&list)));
    list
}
