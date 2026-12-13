//! g2core's host simulator as a batch controller (spec avqf): it runs a program to its end and the run is converted.

mod convert;
mod program;
mod recording;
mod status;

use std::fs::File;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

pub use self::convert::{ConvertError, Converted, Rejection, g2core_to_events};
use crate::Error;
use crate::process::{Process, fresh_dir, locate_program};
use crate::sender::number_lines;

/// Where `scripts/build_g2core.sh` puts the program, relative to the repository root.
const BUILT: &str = "firmware/g2core/sim/build/g2core-sim";
/// The shipped settings, relative to the repository root.
const SETUP: &str = "firmware-configs/g2core/setup.gcode";
/// The simulator's own limit on machine time (it ends a run that is not over by then with exit 1): six hours.
const MAX_SECONDS: &str = "21600";
const POLL: Duration = Duration::from_millis(10);

/// The g2core program: `given` if set, else the one `scripts/build_g2core.sh` builds.
///
/// # Errors
/// [`Error::G2CoreMissing`] when the file does not exist.
pub fn locate_g2core(given: Option<&Path>) -> Result<PathBuf, Error> {
    locate_program(given, BUILT, Error::G2CoreMissing)
}

/// How to run a g2core job.
#[derive(Clone, Debug)]
pub struct G2CoreConfig {
    /// The program, see [`locate_g2core`].
    pub executable: PathBuf,
    /// Absolute path of the event file; it is written whole when the run is over, never partly.
    pub events: PathBuf,
    /// The G-code to run.
    pub program: String,
    /// A directory to keep g2core's raw `steps.txt` and `recording.jsonl` in (fixtures are recorded from them).
    pub raw: Option<PathBuf>,
}

/// What goes to g2core for each physical line: [`number_lines`] without the whole-line commands. A `%` makes g2core-sim
/// run nothing of the program (and gets no reply) and a `$` group read is answered with dozens of replies, which
/// would shift every status after it: neither is sent.
fn lines(program: &str) -> Result<Vec<Option<String>>, Error> {
    let mut lines = number_lines(program)?;
    for line in &mut lines {
        let code = line.as_deref().map(|text| text.trim_start_matches('/'));
        if code.is_some_and(|code| code == "%" || code.starts_with('$')) {
            *line = None;
        }
    }
    Ok(lines)
}

/// Runs `config.program` through g2core to its end, writes the event file and returns the lines g2core rejected.
///
/// The program is numbered line by line (`N<physical line>`) as for the other controllers (without `%` and `$` lines,
/// `%` and `$` lines are not sent) and run in a fresh directory
/// with the setup of `firmware-configs/g2core/setup.gcode`. `cancel` is looked at every 10 ms: when it is set the
/// process group is killed, nothing is written and the result is [`Error::Cancelled`].
///
/// # Errors
/// The program is missing, exits with an error or leaves an incomplete recording, `cancel` is set, g2core rejected every
/// line, or a file cannot be read or converted.
pub fn run_g2core(config: &G2CoreConfig, cancel: &AtomicBool) -> Result<Vec<Rejection>, Error> {
    if !config.executable.is_file() {
        return Err(Error::G2CoreMissing(config.executable.clone()));
    }
    let numbered = lines(&config.program)?;
    let workdir = fresh_dir()?;
    let child = match spawn(&config.executable, &workdir, &numbered) {
        Ok(child) => child,
        Err(error) => {
            drop(std::fs::remove_dir_all(&workdir));
            return Err(error);
        }
    };
    let mut process = Process {
        child,
        workdir: workdir.clone(),
        own_group: true,
    };
    loop {
        if cancel.load(Ordering::Relaxed) {
            process.kill();
            return Err(Error::Cancelled);
        }
        if let Some(status) = process.exited()? {
            if !status.success() {
                return Err(Error::G2Core(format!(
                    "exited with {status}: {}",
                    log_tail(&workdir)
                )));
            }
            break;
        }
        thread::sleep(POLL);
    }
    let steps = read(&workdir.join("steps.txt"))?;
    let recording = read(&workdir.join("recording.jsonl"))?;
    if !recording
        .lines()
        .last()
        .is_some_and(|line| line.contains("\"t\":\"end\""))
    {
        return Err(Error::G2Core(format!(
            "the recording is incomplete: {}",
            log_tail(&workdir)
        )));
    }
    let setup = read(&root().join(SETUP))?;
    let converted = g2core_to_events(&config.program, &setup, &steps, &recording)?;
    if converted.sent > 0 && converted.rejections.len() == converted.sent {
        return Err(Error::G2Core(
            "it rejected every line of the program".to_owned(),
        ));
    }
    if let Some(raw) = &config.raw {
        keep(&workdir, raw)?;
    }
    write_whole(&config.events, &converted.events)?;
    Ok(converted.rejections)
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Writes the run directory's inputs and starts g2core in it, in a process group of its own so that a Ctrl-C meant for
/// the tool does not reach it and killing it kills everything it started.
fn spawn(
    executable: &Path,
    workdir: &Path,
    numbered: &[Option<String>],
) -> Result<std::process::Child, Error> {
    let mut text = String::new();
    for line in numbered {
        text.push_str(line.as_deref().unwrap_or(""));
        text.push('\n');
    }
    std::fs::write(workdir.join("program.nc"), text).map_err(Error::io("write the program"))?;
    std::fs::copy(root().join(SETUP), workdir.join("setup.gcode"))
        .map_err(Error::io("copy the g2core setup"))?;
    let log =
        File::create(workdir.join("g2core.log")).map_err(Error::io("create the g2core log"))?;
    Command::new(executable)
        .current_dir(workdir)
        .args([
            "program.nc",
            "--setup",
            "setup.gcode",
            "--out",
            "recording.jsonl",
            "--steps",
            "steps.txt",
        ])
        .args(["--max-seconds", MAX_SECONDS])
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(Error::io("clone the g2core log"))?)
        .stderr(log)
        .spawn()
        .map_err(Error::io("start g2core"))
}

fn read(path: &Path) -> Result<String, Error> {
    std::fs::read_to_string(path).map_err(Error::io("read a g2core file"))
}

/// Copies the raw files of the run into `raw`.
fn keep(workdir: &Path, raw: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(raw).map_err(Error::io("create the raw directory"))?;
    for name in ["steps.txt", "recording.jsonl"] {
        std::fs::copy(workdir.join(name), raw.join(name)).map_err(Error::io("keep a raw file"))?;
    }
    Ok(())
}

/// The event file appears whole: written beside it, then renamed.
fn write_whole(events: &Path, text: &str) -> Result<(), Error> {
    let mut name = events
        .file_name()
        .map_or_else(std::ffi::OsString::new, std::ffi::OsString::from);
    name.push(".part");
    let part = events.with_file_name(name);
    std::fs::write(&part, text).map_err(Error::io("write the event file"))?;
    std::fs::rename(&part, events).map_err(Error::io("finish the event file"))
}

/// The last lines g2core printed, on one line.
fn log_tail(workdir: &Path) -> String {
    let mut text = String::new();
    if let Ok(mut file) = File::open(workdir.join("g2core.log")) {
        drop(file.read_to_string(&mut text));
    }
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines[lines.len().saturating_sub(3)..].join(" | ")
}
