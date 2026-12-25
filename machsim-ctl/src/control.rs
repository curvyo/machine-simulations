//! The control socket of a run (`--control <path>`, ADR kjrm J) and the client of `machsim-ctl dump`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use rustix::fs::Mode;

/// A Unix domain socket that answers one line per command line; removed again when dropped.
pub struct Control {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// The size of `sun_path` on Linux, with its closing zero byte.
const SUN_PATH_MAX: usize = 108;

/// Refuses a path that is taken, before anything is started.
pub fn check_free(path: &Path) -> Result<()> {
    // A socket address holds 107 bytes of path; a longer one is found at the start, not when the socket is opened.
    if path.as_os_str().len() >= SUN_PATH_MAX {
        bail!(
            "--control {}: the path is {} bytes; a socket path is at most {} bytes",
            path.display(),
            path.as_os_str().len(),
            SUN_PATH_MAX - 1
        );
    }
    if std::fs::symlink_metadata(path).is_ok() {
        bail!("--control {}: the path exists already", path.display());
    }
    Ok(())
}

impl Control {
    /// Listens at `path` (mode 0600, the path must not exist); `answer` makes the reply to a command.
    pub fn start(path: &Path, answer: impl Fn(&str) -> String + Send + 'static) -> Result<Control> {
        check_free(path)?;
        // Nobody but the user may connect, not even in the moment between the socket's creation and a chmod.
        let before = rustix::process::umask(Mode::from_raw_mode(0o177));
        let bound = UnixListener::bind(path);
        rustix::process::umask(before);
        let listener =
            bound.with_context(|| format!("--control {}: cannot listen", path.display()))?;
        listener
            .set_nonblocking(true)
            .context("set the control socket's mode")?;
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => serve(stream, &answer),
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(20));
                        }
                        Err(_) => break,
                    }
                }
            })
        };
        Ok(Control {
            path: path.to_path_buf(),
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
        drop(std::fs::remove_file(&self.path));
    }
}

/// Reads command lines from one connection and answers each with one line.
fn serve(stream: UnixStream, answer: &impl Fn(&str) -> String) {
    drop(stream.set_nonblocking(false));
    drop(stream.set_read_timeout(Some(Duration::from_secs(10))));
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    for line in BufReader::new(stream).lines() {
        let Ok(command) = line else {
            break;
        };
        let reply = answer(command.trim());
        if writer.write_all(format!("{reply}\n").as_bytes()).is_err() {
            break;
        }
    }
}

/// `machsim-ctl dump`: asks the run at `path` for its state dump and returns the JSON line.
pub fn dump_of(path: &Path) -> Result<String> {
    ask(path, "dump", Duration::from_secs(60))
}

/// `machsim-ctl reset`: asks the run at `path` to start again (from `scenario` when given) and returns its answer line.
pub fn reset_of(path: &Path, scenario: Option<&Path>) -> Result<String> {
    let command = match scenario {
        Some(scenario) => format!("reset {}", wire_name(scenario)?),
        None => "reset".to_owned(),
    };
    ask(path, &command, Duration::from_secs(150))
}

/// The scenario's path as one line of the control protocol: a name the line cannot carry as it is (a line break would
/// start another command, blanks at its ends are stripped by the run, a name that is not text is not the same file after
/// it) is refused, so the run opens the file that was named or none.
fn wire_name(scenario: &Path) -> Result<&str> {
    let shown = scenario.to_string_lossy();
    let shown = shown.escape_debug();
    let text = scenario
        .to_str()
        .with_context(|| format!("the scenario name `{shown}` is not text"))?;
    if text.contains(['\n', '\r']) {
        bail!("the scenario name `{shown}` has a line break; the control socket takes one line");
    }
    if text.trim() != text {
        bail!(
            "the scenario name `{shown}` starts or ends with a blank; the control socket cannot carry it"
        );
    }
    Ok(text)
}

/// Sends one command line to the control socket and returns the one line it answers; an `{"error": ...}` answer is an error.
fn ask(path: &Path, command: &str, wait: Duration) -> Result<String> {
    let mut stream = UnixStream::connect(path)
        .with_context(|| format!("cannot reach the control socket {}", path.display()))?;
    stream
        .set_read_timeout(Some(wait))
        .context("set the control socket's timeout")?;
    stream
        .write_all(format!("{command}\n").as_bytes())
        .with_context(|| format!("cannot write to the control socket {}", path.display()))?;
    let mut reply = String::new();
    BufReader::new(stream)
        .read_line(&mut reply)
        .with_context(|| format!("no answer from the control socket {}", path.display()))?;
    let reply = reply.trim_end().to_owned();
    if reply.is_empty() {
        bail!("no answer from the control socket {}", path.display());
    }
    if let Ok(serde_json::Value::Object(answer)) = serde_json::from_str(&reply)
        && let Some(message) = answer.get("error").and_then(serde_json::Value::as_str)
    {
        // One line, the message as the run worded it (`<file>:<line>:<column>: <message>` for a scenario).
        bail!("{message}");
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scenario_name_the_line_cannot_carry_is_refused_before_anything_is_sent() {
        // A path that cannot be reached is not the error: the name is checked first.
        let socket = Path::new("/nonexistent/c.sock");
        for name in [
            "/a.toml\nreset /b.toml",
            "/a.toml\r",
            " /a.toml",
            "/a.toml ",
        ] {
            let error = reset_of(socket, Some(Path::new(name))).unwrap_err();
            assert!(
                format!("{error:#}").contains("scenario name"),
                "{name:?}: {error:#}"
            );
        }
        let error = reset_of(socket, Some(Path::new("/a b.toml"))).unwrap_err();
        assert!(format!("{error:#}").contains("cannot reach"), "{error:#}");
    }

    /// A name that is not text would be another file after the lossy conversion the line needs.
    #[test]
    fn a_scenario_name_that_is_not_utf8_is_refused_before_anything_is_sent() {
        use std::os::unix::ffi::OsStrExt;
        let socket = Path::new("/nonexistent/c.sock");
        let name = Path::new(std::ffi::OsStr::from_bytes(b"/a\xff.toml"));
        let error = reset_of(socket, Some(name)).unwrap_err();
        let text = format!("{error:#}");
        assert!(
            text.contains("is not text") && text.contains("scenario name"),
            "{text}"
        );
        assert!(
            !text.contains("cannot reach"),
            "checked before the socket: {text}"
        );
    }
}
