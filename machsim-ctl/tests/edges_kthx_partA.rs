//! Edge tests of spec kthx Part A for `machsim-ctl`, written after reading `git diff main...HEAD` of the
//! `issue-53a-scenario-dump` branch. They cover the scenario file (missing, empty, wrong types, bad names and
//! settings), a dump path that cannot be written, `machsim-ctl dump` with no run, mid-run and after the end, two
//! dump requests at once, a control socket path that is too long or in use, a run that ends in an alarm, the
//! `grblhal` controller named explicitly. Criterion numbers refer to the specification. Only the black-box
//! interface is used: the command line, stdout, stderr, exit status, the TCP port, the control socket and files.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]

use std::fs::{self};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::Value;

#[path = "../../tests/support/reap.rs"]
mod reap;

const WITHIN: Duration = Duration::from_secs(60);
const LONG: Duration = Duration::from_secs(600);

macro_rules! argv {
    ($($arg:expr),* $(,)?) => {
        vec![$(String::from($arg)),*]
    };
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

fn text(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tester-kthx-a-edge-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn running(marker: &str) -> bool {
    Command::new("pgrep")
        .args(["-f", marker])
        .output()
        .unwrap()
        .status
        .success()
}

fn stand_in_run(events: &Path, rest: Vec<String>) -> Vec<String> {
    let mut all = argv![
        "run",
        "--events",
        text(events),
        "--firmware",
        text(&stand_in())
    ];
    all.extend(rest);
    all
}

fn drain(receiver: &Receiver<String>) -> Vec<String> {
    let mut all = Vec::new();
    while let Ok(line) = receiver.recv_timeout(Duration::from_secs(5)) {
        all.push(line);
    }
    all
}

fn reader(stream: impl std::io::Read + Send + 'static) -> Receiver<String> {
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

struct Exit {
    status: ExitStatus,
    stdout: Vec<String>,
    stderr: Vec<String>,
}

struct Run {
    child: Child,
    lines: Receiver<String>,
    errors: Receiver<String>,
}

impl Run {
    fn spawn(arguments: &[String]) -> Run {
        let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
            .args(arguments)
            .current_dir(root())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = reader(child.stdout.take().unwrap());
        let errors = reader(child.stderr.take().unwrap());
        Run {
            child,
            lines,
            errors,
        }
    }

    fn line(&self) -> String {
        self.lines
            .recv_timeout(WITHIN)
            .unwrap_or_else(|e| panic!("no stdout line within {WITHIN:?}: {e}"))
    }

    fn tcp_address(&self) -> SocketAddr {
        let line = self.line();
        let rest = line
            .strip_prefix("tcp ")
            .unwrap_or_else(|| panic!("not a tcp line: {line:?}"));
        rest.parse()
            .unwrap_or_else(|_| panic!("not an address: {line:?}"))
    }

    fn stop(self) -> Exit {
        let pid = self.child.id().to_string();
        assert!(
            Command::new("kill")
                .args(["-TERM", &pid])
                .status()
                .unwrap()
                .success()
        );
        self.wait()
    }

    fn wait(mut self) -> Exit {
        let end = Instant::now() + LONG;
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(
                Instant::now() < end,
                "machsim-ctl did not exit within {LONG:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        Exit {
            status,
            stdout: drain(&self.lines),
            stderr: drain(&self.errors),
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        reap::kill_tree(&mut self.child);
    }
}

fn run_to_exit(arguments: &[String]) -> Exit {
    Run::spawn(arguments).wait()
}

struct Client {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
}

impl Client {
    fn connect(address: SocketAddr) -> Client {
        let stream = TcpStream::connect(address).unwrap();
        stream.set_read_timeout(Some(WITHIN)).unwrap();
        Client {
            reader: BufReader::new(stream.try_clone().unwrap()),
            writer: stream,
        }
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        assert!(self.reader.read_line(&mut line).unwrap() > 0, "closed");
        line.trim_end_matches(['\r', '\n']).to_owned()
    }

    fn command(&mut self, line: &str) -> Vec<String> {
        self.writer
            .write_all(format!("{line}\n").as_bytes())
            .unwrap();
        let mut all = Vec::new();
        loop {
            let next = self.line();
            let end = next == "ok" || next.starts_with("error:");
            all.push(next);
            if end {
                return all;
            }
        }
    }
}

/// What differs from a refused start at `<name>:<line>:<column>`; the message when it matches.
fn location_check(exit: &Exit, name: &str, line: u32, column: u32) -> Result<String, String> {
    if exit.status.success() {
        return Err("exit 0".to_owned());
    }
    if !exit.stdout.is_empty() {
        return Err(format!("stdout {:?}", exit.stdout));
    }
    if exit.stderr.len() != 1 {
        return Err(format!("stderr {:?}", exit.stderr));
    }
    let prefix = format!("{name}:{line}:{column}: ");
    match exit.stderr[0].split_once(&prefix) {
        Some((_, message)) => Ok(message.to_owned()),
        None => Err(format!("want {prefix:?} in {:?}", exit.stderr[0])),
    }
}

fn dump_command(control: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"));
    command
        .args(argv!["dump", "--control", text(control)])
        .current_dir(root())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// A scenario file in `dir` with `body` as its content.
fn scenario_file(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    path
}

// ---------------------------------------------------------------------------------------------------------------
// The scenario file: missing, empty, wrong types, bad names and bad settings.

#[test]
fn e01_a_missing_scenario_file_is_refused_with_one_line_naming_the_path() {
    let dir = scratch("e01");
    let missing = dir.join("no-such-scenario.toml");
    let exit = run_to_exit(&stand_in_run(
        &dir.join("events.txt"),
        argv!["--scenario", text(&missing), "--tcp", "0"],
    ));
    assert!(!exit.status.success());
    assert!(exit.stdout.is_empty(), "{:?}", exit.stdout);
    assert_eq!(exit.stderr.len(), 1, "{:?}", exit.stderr);
    assert!(
        exit.stderr[0].contains("no-such-scenario.toml"),
        "{:?}",
        exit.stderr[0]
    );
    assert!(!running(&text(&stand_in())));
}

#[test]
fn e02_an_empty_scenario_file_is_refused_at_its_first_line() {
    let dir = scratch("e02");
    let empty = scenario_file(&dir, "empty.toml", "");
    let exit = run_to_exit(&stand_in_run(
        &dir.join("events.txt"),
        argv!["--scenario", text(&empty), "--tcp", "0"],
    ));
    assert!(!exit.status.success());
    assert_eq!(exit.stdout, Vec::<String>::new());
    assert_eq!(exit.stderr.len(), 1, "{:?}", exit.stderr);
    assert!(
        exit.stderr[0].contains("empty.toml:"),
        "{:?}",
        exit.stderr[0]
    );
    assert!(!running(&text(&stand_in())));
}

#[test]
fn e03_wrong_types_and_bad_names_are_refused_at_the_offending_value() {
    // (body, line, column). Every case has format_version on line 1, the offending key on line 2.
    let cases = [
        ("format_version = \"1\"\n", 1, 18),
        ("format_version = 1\nsettings = 5\n", 2, 12),
        ("format_version = 1\nsettings = \"$110=5000\"\n", 2, 12),
        ("format_version = 1\nsettings = [5]\n", 2, 13),
        ("format_version = 1\nsettings = [\"\"]\n", 2, 13),
        ("format_version = 1\nsettings = [\"$110=\"]\n", 2, 13),
        ("format_version = 1\nsettings = [\"$a=1\"]\n", 2, 13),
        ("format_version = 1\nsettings = [\"$70000=1\"]\n", 2, 13),
        ("format_version = 1\nsettings = [\"$110=5\\n\"]\n", 2, 13),
        ("format_version = 1\njob = [\"probe-demo\"]\n", 2, 7),
        ("format_version = 1\njob = \"\"\n", 2, 7),
        ("format_version = 1\njob = \"../probe-demo\"\n", 2, 7),
    ];
    let mut failures = Vec::new();
    for (index, (body, line, column)) in cases.iter().enumerate() {
        let dir = scratch(&format!("e03-{index}"));
        let file = scenario_file(&dir, "bad.toml", body);
        let exit = run_to_exit(&stand_in_run(
            &dir.join("events.txt"),
            argv!["--scenario", text(&file), "--tcp", "0"],
        ));
        if let Err(why) = location_check(&exit, "bad.toml", *line, *column) {
            failures.push(format!("case {index} {body:?}: {why}"));
        }
        if running(&text(&stand_in())) {
            failures.push(format!("case {index}: a simulator was started"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
// ---------------------------------------------------------------------------------------------------------------
// A dump path that cannot be written. The spec does not fix when this is found: at the start (refused) or at the end
// (the run ends, the file is not written). Either way the exit is non-zero and the stderr names the path.

#[test]
fn e04_a_dump_path_that_cannot_be_written_fails_and_names_the_path() {
    let dir = scratch("e04");
    let bad = dir.join("no-such-dir").join("dump.json");
    let mut run = Run::spawn(&stand_in_run(
        &dir.join("events.txt"),
        argv!["--dump", text(&bad), "--tcp", "0"],
    ));
    // Refused at the start (the process exits by itself), or ended by SIGTERM at the end of the run.
    let end = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = run.child.try_wait().unwrap() {
            break Some(status);
        }
        if Instant::now() >= end {
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let status = status.unwrap_or_else(|| {
        let pid = run.child.id().to_string();
        assert!(
            Command::new("kill")
                .args(["-TERM", &pid])
                .status()
                .unwrap()
                .success()
        );
        run.child.wait().unwrap()
    });
    let stderr = drain(&run.errors);
    assert!(!status.success(), "{status:?}");
    assert!(
        stderr.iter().any(|line| line.contains("dump.json")),
        "the path is named: {stderr:?}"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// machsim-ctl dump: after the end, two at once.

#[test]
fn e05_a_dump_request_after_the_end_fails_with_one_line_naming_the_path() {
    let dir = scratch("e05");
    let control = dir.join("c.sock");
    let run = Run::spawn(&stand_in_run(
        &dir.join("events.txt"),
        argv!["--control", text(&control), "--tcp", "0"],
    ));
    let _tcp = run.tcp_address();
    assert!(run.stop().status.success());
    assert!(!control.exists());
    let out = dump_command(&control).output().unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty(), "{:?}", out.stdout);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
    assert!(stderr.contains("c.sock"), "{stderr:?}");
}

#[test]
fn e06_two_dump_requests_at_once_each_get_one_request_dump() {
    let dir = scratch("e06");
    let control = dir.join("c.sock");
    let run = Run::spawn(&stand_in_run(
        &dir.join("events.txt"),
        argv!["--control", text(&control), "--tcp", "0", "--speed", "1"],
    ));
    let _tcp = run.tcp_address();
    let first = dump_command(&control).spawn().unwrap();
    let second = dump_command(&control).spawn().unwrap();
    for child in [first, second] {
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert_eq!(stdout.lines().count(), 1, "{stdout:?}");
        let json: Value = serde_json::from_str(stdout.trim_end()).unwrap();
        assert_eq!(json["reason"], "request");
        assert_eq!(json["format_version"], 1);
    }
    assert!(
        run.stop().status.success(),
        "the run is still running after both dumps"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// The control socket: a path too long for the kernel, and a path in use by a live run.

#[test]
fn e07_a_control_path_too_long_for_a_unix_socket_is_refused_before_the_firmware_starts() {
    let dir = scratch("e07");
    let mut deep = dir.clone();
    for _ in 0..3 {
        deep = deep.join("a".repeat(60));
    }
    fs::create_dir_all(&deep).unwrap();
    let control = deep.join("long.sock");
    assert!(
        control.as_os_str().len() > 108,
        "the path is over 108 bytes"
    );
    let exit = run_to_exit(&stand_in_run(
        &dir.join("events.txt"),
        argv!["--control", text(&control), "--tcp", "0"],
    ));
    assert!(!exit.status.success(), "{:?}", exit.status);
    assert!(
        exit.stdout.iter().all(|line| !line.starts_with("tcp ")),
        "no port was announced: {:?}",
        exit.stdout
    );
    assert_eq!(exit.stderr.len(), 1, "{:?}", exit.stderr);
    assert!(exit.stderr[0].contains("long.sock"), "{:?}", exit.stderr[0]);
    assert!(!control.exists());
}

#[test]
fn e08_a_control_path_in_use_by_a_live_run_is_refused_and_the_first_run_keeps_answering() {
    let dir = scratch("e08");
    let control = dir.join("c.sock");
    let first = Run::spawn(&stand_in_run(
        &dir.join("first.txt"),
        argv!["--control", text(&control), "--tcp", "0"],
    ));
    let _tcp = first.tcp_address();
    assert_eq!(first.line(), format!("control {}", text(&control)));

    let second = run_to_exit(&stand_in_run(
        &dir.join("second.txt"),
        argv!["--control", text(&control), "--tcp", "0"],
    ));
    assert!(!second.status.success(), "{:?}", second.status);
    assert!(
        second.stdout.iter().all(|line| !line.starts_with("tcp ")),
        "{:?}",
        second.stdout
    );
    assert_eq!(second.stderr.len(), 1, "{:?}", second.stderr);
    assert!(
        second.stderr[0].contains("c.sock"),
        "{:?}",
        second.stderr[0]
    );

    let out = dump_command(&control).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["reason"], "request");
    assert!(first.stop().status.success());
}

// ---------------------------------------------------------------------------------------------------------------
// The grblhal controller named explicitly: it is supported, and the dump names the scenario as given.

#[test]
fn e09_the_grblhal_controller_named_explicitly_runs_with_a_scenario_and_dumps_it_as_given() {
    let dir = scratch("e09");
    let dump = dir.join("dump.json");
    let run = Run::spawn(&stand_in_run(
        &dir.join("events.txt"),
        argv![
            "--controller",
            "grblhal",
            "--scenario",
            "tests/fixtures/scenarios/settings.toml",
            "--dump",
            text(&dump),
            "--tcp",
            "0"
        ],
    ));
    let _tcp = run.tcp_address();
    assert!(run.stop().status.success());
    let json: Value = serde_json::from_str(&fs::read_to_string(&dump).unwrap()).unwrap();
    assert_eq!(json["controller"], "grblhal");
    assert_eq!(json["scenario"], "tests/fixtures/scenarios/settings.toml");
    assert_eq!(json["job"], "probe-demo");
    assert_eq!(json["reason"], "end");
}

// ---------------------------------------------------------------------------------------------------------------
// A run that ends in an alarm (built simulator): a probe with no contact, under --exit-when-idle, with a sender.

#[test]
#[ignore = "live: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn e10_a_run_that_ends_in_an_alarm_exits_on_its_own_under_exit_when_idle_and_dumps_the_alarm() {
    let dir = scratch("e10");
    let events = dir.join("events.txt");
    let dump = dir.join("dump.json");
    let arguments = argv![
        "run",
        "--events",
        text(&events),
        "--speed",
        "0",
        "--exit-when-idle",
        "--dump",
        text(&dump),
        "--tcp",
        "0"
    ];
    let run = Run::spawn(&arguments);
    let address = run.tcp_address();
    let mut client = Client::connect(address);
    let reply = client.command("G38.2 Z-10 F100");
    assert_eq!(reply.last().map(String::as_str), Some("ok"), "{reply:?}");
    // With the sender gone the run ends by itself: `--exit-when-idle` does not wait for an open connection.
    drop(client);
    let _exit = run.wait();
    let json: Value = serde_json::from_str(&fs::read_to_string(&dump).unwrap()).unwrap();
    assert_eq!(json["reason"], "end");
    assert_eq!(json["alarms"][0]["code"], 5, "{json}");
    assert_eq!(json["alarms"].as_array().unwrap().len(), 1);
}
