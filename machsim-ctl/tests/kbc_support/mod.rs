//! Helpers shared by the black-box tests of kthx parts B and C for `machsim-ctl` (`tests/tester_kthx_bc*.rs`): the run
//! process, the TCP sender, the scenario files and the reading of the dump and the events files. Written with the tests.

#![allow(dead_code, unused_imports, clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::Value;

pub mod dialog;
#[path = "../../../tests/support/reap.rs"]
pub mod reap;

pub const WITHIN: Duration = Duration::from_secs(60);
/// Guard for a whole run or a process exit.
pub const LONG: Duration = Duration::from_secs(600);
/// The settings of criterion 1, before any fault or reset.
pub const SETTINGS: &str =
    "format_version = 1\nsettings = [\"$110=5000\", \"$111=4000\", \"$112=3000\"]\n";

macro_rules! argv {
    ($($arg:expr),* $(,)?) => {
        vec![$(String::from($arg)),*]
    };
}

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

pub fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

pub fn text(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

/// An empty directory below the target temporary directory, named for the test.
pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tester-kbc-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// An empty directory below the target temporary directory named `<prefix>-<name>`.
pub fn scratch_in(prefix: &str, name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{prefix}-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn scenario_as(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    path
}

/// A scenario with the settings of criterion 1 and the given fault tables.
pub fn with_settings(faults: &str) -> String {
    format!("{SETTINGS}{faults}")
}

/// One `[[fault]]` table with the given kind and keys, at a `line` trigger.
pub fn fault(kind_and_keys: &str, line: u32) -> String {
    format!("\n[[fault]]\n{kind_and_keys}\nline = {line}\n")
}

pub fn reader(stream: impl Read + Send + 'static) -> Receiver<String> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { break };
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    receiver
}

pub fn read_lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

pub fn read_json(path: &Path) -> Value {
    let text =
        fs::read_to_string(path).unwrap_or_else(|e| panic!("{} missing: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("not JSON: {e}\n{text}"))
}

pub fn received_path(events: &Path) -> PathBuf {
    PathBuf::from(format!("{}.received", events.display()))
}

/// The value of `$<n>` in a list of `$$` lines.
pub fn value(settings: &[String], n: u32) -> f64 {
    let prefix = format!("${n}=");
    let line = settings
        .iter()
        .find(|line| line.starts_with(&prefix))
        .unwrap_or_else(|| panic!("no ${n} in {settings:?}"));
    line[prefix.len()..].parse().unwrap()
}

/// One `machsim-ctl run` process with the stand-in (or the built simulator). Its stdout is read by a thread; its stderr
/// goes to a file in the scratch directory.
pub struct Ctl {
    pub child: Child,
    pub lines: Receiver<String>,
    /// The stdout lines printed before `control <path>` (`tcp ...` or `pty ...`).
    pub announced: Vec<String>,
    pub events: PathBuf,
    pub control: PathBuf,
    pub dump: PathBuf,
    pub stderr: PathBuf,
}

impl Ctl {
    pub fn start(dir: &Path, scenario: &Path, real: bool, extra: &[&str]) -> Ctl {
        Ctl::start_with_env(dir, scenario, real, extra, &[])
    }

    /// [`Ctl::start`] with environment variables for `machsim-ctl` and the firmware behind it.
    pub fn start_with_env(
        dir: &Path,
        scenario: &Path,
        real: bool,
        extra: &[&str],
        env: &[(&str, &str)],
    ) -> Ctl {
        let events = dir.join("events.txt");
        let control = dir.join("c.sock");
        let dump = dir.join("dump.json");
        let stderr = dir.join("stderr.txt");
        let mut args: Vec<String> = argv![
            "run",
            "--events",
            text(&events),
            "--scenario",
            text(scenario),
            "--dump",
            text(&dump),
            "--control",
            text(&control)
        ];
        if !real {
            args.extend(argv!["--firmware", text(&stand_in())]);
        }
        args.extend(extra.iter().map(|a| (*a).to_owned()));
        let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
            .args(&args)
            .envs(env.iter().copied())
            .current_dir(root())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(fs::File::create(&stderr).unwrap()))
            .spawn()
            .unwrap();
        let lines = reader(child.stdout.take().unwrap());
        let mut ctl = Ctl {
            child,
            lines,
            announced: Vec::new(),
            events,
            control,
            dump,
            stderr,
        };
        loop {
            let line = ctl.line();
            if line.starts_with("control ") {
                break;
            }
            ctl.announced.push(line);
        }
        ctl
    }

    /// The next stdout line.
    pub fn line(&self) -> String {
        self.lines
            .recv_timeout(WITHIN)
            .unwrap_or_else(|e| panic!("no stdout line within {WITHIN:?}: {e}"))
    }

    pub fn tcp(&self) -> SocketAddr {
        let rest = self
            .announced
            .iter()
            .find_map(|line| line.strip_prefix("tcp "))
            .unwrap_or_else(|| panic!("no tcp line in {:?}", self.announced));
        let address: SocketAddr = rest.parse().unwrap();
        assert_eq!(address.ip().to_string(), "127.0.0.1");
        address
    }

    pub fn pty(&self) -> String {
        self.announced
            .iter()
            .find_map(|line| line.strip_prefix("pty "))
            .unwrap_or_else(|| panic!("no pty line in {:?}", self.announced))
            .to_owned()
    }

    /// `machsim-ctl dump --control`: exactly one line of JSON, exit 0.
    pub fn dump_now(&self) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
            .args(argv!["dump", "--control", text(&self.control)])
            .current_dir(root())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert_eq!(stdout.lines().count(), 1, "{stdout:?}");
        serde_json::from_str(stdout.trim_end()).unwrap()
    }

    /// `machsim-ctl reset --control <socket> [--scenario <file>]`: status, stdout and stderr.
    pub fn reset(&self, scenario: Option<&Path>) -> (ExitStatus, String, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"));
        command
            .args(argv!["reset", "--control", text(&self.control)])
            .current_dir(root());
        if let Some(scenario) = scenario {
            command.arg("--scenario").arg(scenario);
        }
        let out = command.output().unwrap();
        (
            out.status,
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    pub fn reset_ok(&self) {
        let (status, _, stderr) = self.reset(None);
        assert!(status.success(), "reset failed: {stderr}");
    }

    /// SIGTERM, which is the run's normal end and writes the end dump; waits for the exit.
    pub fn stop(&mut self) -> ExitStatus {
        let pid = self.child.id().to_string();
        assert!(
            Command::new("kill")
                .args(["-TERM", &pid])
                .status()
                .unwrap()
                .success()
        );
        let end = Instant::now() + LONG;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < end, "machsim-ctl did not exit");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn dump_file(&self) -> Value {
        read_json(&self.dump)
    }

    /// Every line the firmware (the stand-in) received, in order.
    pub fn received(&self) -> Vec<String> {
        read_lines(&received_path(&self.events))
    }

    pub fn stderr_lines(&self) -> Vec<String> {
        read_lines(&self.stderr)
    }
}

impl Drop for Ctl {
    fn drop(&mut self) {
        reap::kill_tree(&mut self.child);
    }
}

/// A TCP client of the sender side.
pub struct Sender {
    pub writer: TcpStream,
    pub reader: BufReader<TcpStream>,
}

impl Sender {
    pub fn connect(address: SocketAddr) -> Sender {
        let stream = TcpStream::connect(address).unwrap();
        stream.set_read_timeout(Some(WITHIN)).unwrap();
        Sender {
            reader: BufReader::new(stream.try_clone().unwrap()),
            writer: stream,
        }
    }

    pub fn raw(&mut self, bytes: &[u8]) {
        self.writer.write_all(bytes).unwrap();
    }

    pub fn send(&mut self, text: &str) {
        self.raw(text.as_bytes());
    }

    /// The next line without its line end, or `None` when the broker closed the connection.
    pub fn try_line(&mut self) -> Option<String> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line.trim_end_matches(['\r', '\n']).to_owned()),
        }
    }

    pub fn line(&mut self) -> String {
        self.try_line().expect("the connection closed or timed out")
    }

    /// Lines up to and including the first one that contains `needle`.
    pub fn until(&mut self, needle: &str) -> Vec<String> {
        let mut all = Vec::new();
        loop {
            let line = self.line();
            let done = line.contains(needle);
            all.push(line);
            if done {
                return all;
            }
        }
    }

    /// Lines up to and including the next `ok` or `error:<n>`.
    pub fn until_reply(&mut self) -> Vec<String> {
        let mut all = Vec::new();
        loop {
            let line = self.line();
            let end = line == "ok" || line.starts_with("error:");
            all.push(line);
            if end {
                return all;
            }
        }
    }

    /// Sends one line and returns every line up to and including its `ok` or `error:<n>` reply.
    pub fn command(&mut self, line: &str) -> Vec<String> {
        self.send(&format!("{line}\n"));
        self.until_reply()
    }

    /// The last line of the reply to `line` (`ok` or `error:<n>`).
    pub fn reply(&mut self, line: &str) -> String {
        self.command(line).pop().unwrap()
    }

    /// The `$` lines of `$$`.
    pub fn settings(&mut self) -> Vec<String> {
        self.command("$$")
            .into_iter()
            .filter(|line| line.starts_with('$'))
            .collect()
    }

    /// A `?` and its status line (the first line that starts with `<`).
    pub fn status(&mut self) -> String {
        self.raw(b"?");
        loop {
            let line = self.line();
            if line.starts_with('<') {
                return line;
            }
        }
    }
}

/// A copy of `config/` in `dir` with the `atc-router` of spec ed3f laid over it (a magazine without macro, 8 s change time,
/// `tests/fixtures/config-ed3f`): spec zr2q part B gave the shipped one a macro, so a test of the core's modes on a magazine
/// without macro (criterion 8) reads this copy.
pub fn config_with_ed3f_atc(dir: &Path) -> PathBuf {
    fn copy_dir(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let path = entry.unwrap().path();
            let target = to.join(path.file_name().unwrap());
            if path.is_dir() {
                copy_dir(&path, &target);
            } else {
                fs::copy(&path, &target).unwrap();
            }
        }
    }
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    fs::copy(
        root().join("tests/fixtures/config-ed3f/machines/atc-router.toml"),
        config.join("machines/atc-router.toml"),
    )
    .unwrap();
    config
}
