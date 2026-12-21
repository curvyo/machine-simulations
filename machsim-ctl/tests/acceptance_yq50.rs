//! Black-box acceptance tests of spec yq50 (`specs/yq50-front-ends-run-alone/specification.md`) for
//! `machsim-ctl run`. They start the binary and talk to it only through its command line, its stdout,
//! its stderr, its exit status, its TCP and pty ports and its event files. The gate runs them against
//! `tests/stand-in/grblhal_stand_in.py`; the tests that need the built simulator are `#[ignore]`
//! (run with `--run-ignored only`). Criterion numbers in the names refer to the specification.
//! Written from the specification, before the implementation was read.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::too_many_lines
)]

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[path = "../../tests/support/reap.rs"]
mod reap;

/// The default machine of the simulator: 250 steps per millimetre (spec yq50, stand-in model).
const STEPS_PER_MM: f64 = 250.0;
/// One step pulse is 800 ticks of the 16 MHz clock in the stand-in and in the spike.
const WITHIN: Duration = Duration::from_secs(60);

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

fn spike() -> String {
    std::fs::read_to_string(root().join("tests/fixtures/grblhal-3axis.nc")).unwrap()
}

/// An empty directory below the target directory, named for the test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("acc-yq50-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn path_arg(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

/// A running `machsim-ctl run`. Dropping it kills the command and any simulator left with its event file.
struct Ctl {
    child: Child,
    out: BufReader<ChildStdout>,
    events: PathBuf,
}

impl Ctl {
    #[allow(clippy::needless_pass_by_value)]
    fn spawn(arguments: Vec<String>, events: &Path) -> Ctl {
        let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
            .args(&arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Ctl {
            child,
            out,
            events: events.to_path_buf(),
        }
    }

    /// `machsim-ctl run` with the stand-in as the simulator and `extra` appended.
    fn stand_in(events: &Path, extra: &[&str]) -> Ctl {
        let mut arguments = vec![
            "run".to_owned(),
            "--events".to_owned(),
            path_arg(events),
            "--firmware".to_owned(),
            path_arg(&stand_in()),
        ];
        arguments.extend(extra.iter().map(|a| (*a).to_owned()));
        Ctl::spawn(arguments, events)
    }

    /// `machsim-ctl run` with the default simulator location (the built grblHAL Simulator) and `extra` appended.
    fn live(events: &Path, extra: &[&str]) -> Ctl {
        let mut arguments = vec!["run".to_owned(), "--events".to_owned(), path_arg(events)];
        arguments.extend(extra.iter().map(|a| (*a).to_owned()));
        Ctl::spawn(arguments, events)
    }

    /// The next line the command prints on stdout, without its line end.
    fn line(&mut self) -> String {
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        line.trim_end_matches(['\r', '\n']).to_owned()
    }

    /// The first stdout line: `tcp 127.0.0.1:<port>`, nothing else on the line.
    fn tcp_address(&mut self) -> SocketAddr {
        let line = self.line();
        let rest = line
            .strip_prefix("tcp ")
            .unwrap_or_else(|| panic!("not a tcp line: {line:?}"));
        let address: SocketAddr = rest
            .parse()
            .unwrap_or_else(|_| panic!("not an address: {line:?}"));
        assert_eq!(address.ip().to_string(), "127.0.0.1", "{line:?}");
        assert_ne!(address.port(), 0, "{line:?}");
        address
    }

    /// The first stdout line of `--pty`: `pty <path>`, and the path exists.
    fn pty_path(&mut self) -> PathBuf {
        let line = self.line();
        let path = line
            .strip_prefix("pty ")
            .unwrap_or_else(|| panic!("not a pty line: {line:?}"));
        assert!(path.starts_with("/dev/"), "{line:?}");
        assert!(Path::new(path).exists(), "{line:?}");
        PathBuf::from(path)
    }

    fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn signal(&self, signal: &str) {
        let status = Command::new("kill")
            .args([signal, &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success(), "kill {signal}");
    }

    /// Waits for the command to exit and returns its status and stderr; fails after `within`.
    fn exit(&mut self, within: Duration) -> (ExitStatus, String) {
        let end = Instant::now() + within;
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= end {
                reap::kill_tree(&mut self.child);
                panic!("machsim-ctl still running after {within:?}");
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let mut stderr = String::new();
        if let Some(mut pipe) = self.child.stderr.take() {
            pipe.read_to_string(&mut stderr).unwrap();
        }
        (status, stderr)
    }
}

impl Drop for Ctl {
    fn drop(&mut self) {
        reap::kill_tree(&mut self.child);
        // The simulator is a child of the command and carries the event file in its command line.
        drop(Command::new("pkill").arg("-f").arg(&self.events).status());
    }
}

/// True while a process with the event file of this test in its command line exists.
fn orphan(events: &Path) -> bool {
    Command::new("pgrep")
        .arg("-f")
        .arg(events)
        .output()
        .unwrap()
        .status
        .success()
}

/// A TCP G-code sender: one line at a time, waiting for `ok`.
struct Sender {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
}

impl Sender {
    fn connect(address: SocketAddr) -> Sender {
        let writer = TcpStream::connect(address).unwrap();
        writer
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let reader = BufReader::new(writer.try_clone().unwrap());
        Sender { writer, reader }
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.writer.write_all(bytes).unwrap();
    }

    fn read_line(&mut self) -> String {
        let mut line = String::new();
        let n = self.reader.read_line(&mut line).unwrap();
        assert!(n > 0, "connection closed");
        line.trim_end_matches(['\r', '\n']).to_owned()
    }

    /// Sends one line and returns the reply up to and including the `ok` or `error:` line.
    fn send(&mut self, text: &str) -> Vec<String> {
        self.raw(format!("{text}\n").as_bytes());
        let mut reply = Vec::new();
        loop {
            let line = self.read_line();
            let last = line == "ok" || line.starts_with("error:");
            reply.push(line);
            if last {
                return reply;
            }
        }
    }

    fn status(&mut self) -> String {
        self.raw(b"?");
        loop {
            let line = self.read_line();
            if line.starts_with('<') {
                return line;
            }
        }
    }

    fn wait_idle(&mut self) {
        while !self.status().starts_with("<Idle") {}
    }

    /// Sends a program with the `ok` handshake, and `~` after an M6 once the state is Tool.
    fn program(&mut self, text: &str) {
        self.program_with(text, Duration::ZERO);
    }

    fn program_with(&mut self, text: &str, tool_wait: Duration) {
        for line in text.lines() {
            let reply = self.send(line);
            assert_eq!(
                reply.last().map(String::as_str),
                Some("ok"),
                "`{line}` -> {reply:?}"
            );
            if line.contains("M6") {
                while !self.status().starts_with("<Tool") {}
                std::thread::sleep(tool_wait);
                self.raw(b"~");
            }
        }
    }
}

/// A serial port: the slave side of a pty, opened in raw mode with echo off as a sender does.
struct Serial {
    writer: File,
    lines: mpsc::Receiver<String>,
}

impl Serial {
    fn open(path: &Path, baud: &str) -> Serial {
        let status = Command::new("stty")
            .arg("-F")
            .arg(path)
            .args([baud, "raw", "-echo"])
            .status()
            .unwrap();
        assert!(status.success(), "stty on {}", path.display());
        let writer = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        let reader = writer.try_clone().unwrap();
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(reader);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(n) if n > 0 => {
                        let text = line.trim_end_matches(['\r', '\n']).to_owned();
                        if sender.send(text).is_err() {
                            break;
                        }
                    }
                    _ => break,
                }
            }
        });
        Serial { writer, lines }
    }

    fn line(&mut self) -> String {
        self.lines
            .recv_timeout(Duration::from_secs(10))
            .expect("no line from the serial port")
    }

    fn send(&mut self, text: &str) -> Vec<String> {
        self.writer
            .write_all(format!("{text}\n").as_bytes())
            .unwrap();
        let mut reply = Vec::new();
        loop {
            let line = self.line();
            let last = line == "ok" || line.starts_with("error:");
            reply.push(line);
            if last {
                return reply;
            }
        }
    }

    fn status(&mut self) -> String {
        self.writer.write_all(b"?").unwrap();
        loop {
            let line = self.line();
            if line.starts_with('<') {
                return line;
            }
        }
    }
}

/// One line of an event file: tick, kind letter, the rest of the line.
fn lines_of(text: &str) -> Vec<(u64, String, String)> {
    text.lines()
        .map(|line| {
            let mut parts = line.splitn(3, ' ');
            let tick = parts
                .next()
                .unwrap()
                .parse::<u64>()
                .unwrap_or_else(|_| panic!("bad tick in {line:?}"));
            let kind = parts
                .next()
                .unwrap_or_else(|| panic!("no kind in {line:?}"))
                .to_owned();
            let rest = parts.next().unwrap_or("").to_owned();
            (tick, kind, rest)
        })
        .collect()
}

/// One step of one axis: `S <step bits> <direction bits>`, bit 0 = X, 1 = Y, 2 = Z; direction set = negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Step {
    tick: u64,
    axis: usize,
    negative: bool,
}

fn steps(text: &str) -> Vec<Step> {
    let mut out = Vec::new();
    for (tick, kind, rest) in lines_of(text) {
        if kind != "S" {
            continue;
        }
        let fields: Vec<u64> = rest.split(' ').map(|f| f.parse().unwrap()).collect();
        assert_eq!(fields.len(), 2, "{rest:?}");
        for axis in 0..3 {
            if (fields[0] >> axis) & 1 == 1 {
                out.push(Step {
                    tick,
                    axis,
                    negative: (fields[1] >> axis) & 1 == 1,
                });
            }
        }
    }
    out
}

/// The steps of the complete lines of a file that may still be growing.
fn complete_steps(text: &str) -> usize {
    let complete = &text[..text.rfind('\n').map_or(0, |i| i + 1)];
    steps(complete).len()
}

fn position(text: &str) -> [f64; 3] {
    let mut sum = [0i64; 3];
    for step in steps(text) {
        sum[step.axis] += if step.negative { -1 } else { 1 };
    }
    sum.map(|n| n as f64 / STEPS_PER_MM)
}

fn assert_position(text: &str, expected: [f64; 3]) {
    let actual = position(text);
    for axis in 0..3 {
        assert!(
            (actual[axis] - expected[axis]).abs() <= 1.0 / STEPS_PER_MM + 1e-9,
            "position {actual:?}, expected {expected:?}"
        );
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// The event file ends with a full line (or is empty).
fn assert_full_lines(text: &str) {
    assert!(
        text.is_empty() || text.ends_with('\n'),
        "file ends mid-line"
    );
}

fn one_line(stderr: &str) {
    assert_eq!(stderr.trim_end().lines().count(), 1, "stderr: {stderr:?}");
}

/// Intervals between consecutive steps, in ticks.
fn intervals(steps: &[Step]) -> Vec<u64> {
    steps.windows(2).map(|w| w[1].tick - w[0].tick).collect()
}

/// Two `--speed 0` runs of one program: same steps, and at most 0.1 percent of the intervals differ, by at most 2 ticks.
fn assert_same_motion(a: &str, b: &str) {
    let (sa, sb) = (steps(a), steps(b));
    assert!(sa.len() > 1000, "{} steps", sa.len());
    assert_eq!(sa.len(), sb.len(), "step count");
    for (x, y) in sa.iter().zip(&sb) {
        assert_eq!(
            (x.axis, x.negative),
            (y.axis, y.negative),
            "axis or direction"
        );
    }
    let (ia, ib) = (intervals(&sa), intervals(&sb));
    let differing: Vec<u64> = ia
        .iter()
        .zip(&ib)
        .map(|(x, y)| x.abs_diff(*y))
        .filter(|d| *d > 0)
        .collect();
    let worst = differing.iter().copied().max().unwrap_or(0);
    assert!(
        worst <= 2,
        "{} intervals differ, worst by {worst} ticks",
        differing.len()
    );
    assert!(
        differing.len() * 1000 <= ia.len(),
        "{} of {} intervals differ",
        differing.len(),
        ia.len()
    );
}

/// The gap between the two steps with the longest time between them, in ticks.
fn largest_gap(text: &str) -> u64 {
    let ticks: Vec<u64> = steps(text).iter().map(|s| s.tick).collect();
    ticks.windows(2).map(|w| w[1] - w[0]).max().unwrap()
}

/// Runs `lines` through `--speed 0 --rebased`, with `pause` after line `after`, and returns the processed file.
fn rebased_run(name: &str, lines: &[&str], pause: Duration, after: usize) -> String {
    let dir = scratch(name);
    let events = dir.join("events.txt");
    let rebased = dir.join("rebased.txt");
    let rebased_arg = path_arg(&rebased);
    let mut ctl = Ctl::stand_in(
        &events,
        &[
            "--speed",
            "0",
            "--exit-when-idle",
            "--rebased",
            &rebased_arg,
        ],
    );
    let mut sender = Sender::connect(ctl.tcp_address());
    for (i, line) in lines.iter().enumerate() {
        let reply = sender.send(line);
        assert_eq!(reply.last().map(String::as_str), Some("ok"), "{line}");
        if i == after {
            std::thread::sleep(pause);
        }
    }
    drop(sender);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
    read(&rebased)
}

// ---------------------------------------------------------------- part A

/// Criterion 1: the port line, then `$I` gets the version reply and `ok`.
#[test]
fn c01_the_port_line_and_the_version_reply() {
    let dir = scratch("c01");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::stand_in(&events, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp_address());
    let reply = sender.send("$I");
    assert!(reply[0].starts_with("[VER:"), "{reply:?}");
    assert_eq!(reply.last().map(String::as_str), Some("ok"), "{reply:?}");
    sender.raw(&[0x06]);
    drop(sender);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
}

/// Criterion 2: the status line comes through exactly as the firmware sends it, and adds no line.
#[test]
fn c02_the_status_line_is_passed_through_unchanged() {
    let dir = scratch("c02");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::stand_in(&events, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp_address());
    sender.raw(b"?");
    assert_eq!(
        sender.read_line(),
        "<Idle|MPos:0.000,0.000,0.000|Bf:100,1023|FS:0,0>"
    );
    assert_eq!(
        sender.send("G0 X1"),
        vec!["ok".to_owned()],
        "one ok, nothing else"
    );
    assert_eq!(
        sender.status(),
        "<Idle|MPos:1.000,0.000,0.000|Bf:100,1023|FS:0,0>"
    );
    sender.raw(&[0x06]);
    drop(sender);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
}

/// Criteria 3 and 4 (Ctrl-F part): the spike program runs to its recorded position, and the stopped file is complete.
#[test]
fn c03_c04_the_spike_program_ends_at_the_recorded_position() {
    let dir = scratch("c03");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::stand_in(&events, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp_address());
    sender.program(&spike());
    let status = sender.status();
    assert!(
        status.starts_with("<Idle|MPos:0.000,0.000,5.000|"),
        "{status}"
    );
    sender.raw(&[0x06]);
    drop(sender);
    let (exit, stderr) = ctl.exit(WITHIN);
    assert!(exit.success(), "{exit} {stderr}");
    let text = read(&events);
    assert_full_lines(&text);
    assert_position(&text, [0.0, 0.0, 5.0]);
    assert!(!orphan(&events), "simulator left behind");
}

/// Criterion 4: SIGINT and SIGTERM while idle stop the run with a complete file.
#[test]
fn c04_sigint_and_sigterm_while_idle_complete_the_file() {
    for signal in ["-INT", "-TERM"] {
        let dir = scratch(&format!("c04{}", signal.to_lowercase()));
        let events = dir.join("events.txt");
        let mut ctl = Ctl::stand_in(&events, &["--tcp", "0"]);
        let mut sender = Sender::connect(ctl.tcp_address());
        sender.program(&spike());
        sender.wait_idle();
        ctl.signal(signal);
        let (status, stderr) = ctl.exit(WITHIN);
        assert!(status.success(), "{signal}: {status} {stderr}");
        let text = read(&events);
        assert_full_lines(&text);
        assert_position(&text, [0.0, 0.0, 5.0]);
        assert!(!orphan(&events), "{signal}: simulator left behind");
        drop(sender);
    }
}

/// Criterion 6: a step is in the file when the `ok` for its line has come back.
#[test]
fn c06_the_event_file_follows_the_run_line_by_line() {
    let dir = scratch("c06");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::stand_in(&events, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp_address());
    assert_eq!(sender.send("G0 X1"), vec!["ok".to_owned()]);
    let begin = Instant::now();
    loop {
        let count = std::fs::read_to_string(&events).map_or(0, |t| complete_steps(&t));
        if count >= 250 {
            break;
        }
        assert!(
            begin.elapsed() < Duration::from_secs(1),
            "{count} steps on disk one second after the ok"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(ctl.running(), "the command is still running");
    sender.raw(&[0x06]);
    drop(sender);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
}

/// Criterion 7: a missing simulator exits non-zero with one line that names the build script; no orphan.
#[test]
fn c07_a_missing_simulator_names_the_build_script() {
    let dir = scratch("c07-missing");
    let events = dir.join("events.txt");
    let missing = dir.join("no-such-grblHAL_sim");
    let missing_arg = path_arg(&missing);
    let mut ctl = Ctl::spawn(
        vec![
            "run".to_owned(),
            "--events".to_owned(),
            path_arg(&events),
            "--firmware".to_owned(),
            missing_arg,
        ],
        &events,
    );
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(!status.success(), "exit {status}");
    one_line(&stderr);
    assert!(stderr.contains("scripts/build_grblhal.sh"), "{stderr}");
    assert!(!orphan(&events));
}

/// Criterion 7: a taken port exits non-zero with one line that names the port; no orphan.
#[test]
fn c07_a_taken_port_is_named_and_leaves_no_simulator() {
    let holder = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = holder.local_addr().unwrap().port();
    let port_text = port.to_string();
    let dir = scratch("c07-port");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::stand_in(&events, &["--tcp", &port_text]);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(!status.success(), "exit {status}");
    one_line(&stderr);
    assert!(stderr.contains(&port_text), "{stderr}");
    assert!(!orphan(&events), "simulator left behind");
    drop(holder);
}

/// Criterion 7: a simulator that exits early exits non-zero with one line naming the cause.
#[test]
fn c07_an_early_exit_is_named() {
    let dir = scratch("c07-early");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::spawn(
        vec![
            "run".to_owned(),
            "--events".to_owned(),
            path_arg(&events),
            "--firmware".to_owned(),
            "/bin/false".to_owned(),
        ],
        &events,
    );
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(!status.success(), "exit {status}");
    one_line(&stderr);
    assert!(!orphan(&events));
}

/// Criterion 8: a client that leaves without Ctrl-F does not stop the simulator; a new client connects.
#[test]
fn c08_a_client_that_leaves_does_not_stop_the_simulator() {
    let dir = scratch("c08");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::stand_in(&events, &["--tcp", "0"]);
    let address = ctl.tcp_address();
    let mut first = Sender::connect(address);
    assert_eq!(first.send("G0 X1").last().map(String::as_str), Some("ok"));
    drop(first);
    std::thread::sleep(Duration::from_millis(500));
    assert!(ctl.running(), "the simulator stopped with the client");
    let mut second = Sender::connect(address);
    assert!(
        second.status().starts_with("<Idle|MPos:1.000,0.000,0.000|"),
        "the new client sees the first client's motion"
    );
    second.raw(&[0x06]);
    drop(second);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
    assert_position(&read(&events), [1.0, 0.0, 0.0]);
}

/// Criterion 9: `--exit-when-idle` stops the simulator after the client has finished and exits 0 with a complete file.
#[test]
fn c09_exit_when_idle_exits_zero_after_the_file_is_complete() {
    let dir = scratch("c09");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::stand_in(&events, &["--tcp", "0", "--exit-when-idle"]);
    let mut sender = Sender::connect(ctl.tcp_address());
    sender.program(&spike());
    drop(sender);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
    let text = read(&events);
    assert_full_lines(&text);
    assert_position(&text, [0.0, 0.0, 5.0]);
    assert!(!orphan(&events));
}

/// Criterion 10: two runs of the spike program at `--speed 0` have the same motion in the rebased stream (the raw
/// stream carries host-dependent idle gaps by design; lead note in the spec).
#[test]
fn c10_two_runs_of_the_same_program_have_the_same_motion() {
    let mut texts = Vec::new();
    for run in ["c10a", "c10b"] {
        let dir = scratch(run);
        let events = dir.join("events.txt");
        let rebased = dir.join("rebased.txt");
        let mut ctl = Ctl::stand_in(
            &events,
            &[
                "--tcp",
                "0",
                "--speed",
                "0",
                "--rebased",
                &path_arg(&rebased),
            ],
        );
        let mut sender = Sender::connect(ctl.tcp_address());
        sender.program(&spike());
        sender.raw(&[0x06]);
        drop(sender);
        let (status, stderr) = ctl.exit(WITHIN);
        assert!(status.success(), "{status} {stderr}");
        texts.push(read(&rebased));
    }
    assert_same_motion(&texts[0], &texts[1]);
}

/// Criterion 12: a serial client at any baud rate gets the same reply as over TCP.
#[test]
fn c12_a_serial_client_gets_the_tcp_reply() {
    let dir = scratch("c12");
    let mut pty = Ctl::stand_in(&dir.join("pty.txt"), &["--pty"]);
    let path = pty.pty_path();
    let mut serial = Serial::open(&path, "9600");
    let over_serial = serial.send("$I");

    let mut tcp = Ctl::stand_in(&dir.join("tcp.txt"), &["--tcp", "0"]);
    let mut sender = Sender::connect(tcp.tcp_address());
    let over_tcp = sender.send("$I");

    assert!(over_serial[0].starts_with("[VER:"), "{over_serial:?}");
    assert_eq!(over_serial, over_tcp);
}

/// Criterion 13: with a pty client connected, a second sender is refused with a line that is not a firmware
/// reply, and the first one is not disturbed.
#[test]
fn c13_the_second_sender_is_refused_and_the_first_is_not_disturbed() {
    let dir = scratch("c13");
    let mut ctl = Ctl::stand_in(&dir.join("events.txt"), &["--pty", "--tcp", "0"]);
    let mut tcp = None;
    let mut pty = None;
    for _ in 0..2 {
        let line = ctl.line();
        if let Some(rest) = line.strip_prefix("tcp ") {
            tcp = Some(rest.parse::<SocketAddr>().unwrap());
        } else if let Some(rest) = line.strip_prefix("pty ") {
            pty = Some(PathBuf::from(rest));
        } else {
            panic!("unexpected line {line:?}");
        }
    }
    let mut first = Serial::open(&pty.unwrap(), "115200");
    assert_eq!(first.send("$I").last().map(String::as_str), Some("ok"));

    let mut second = Sender::connect(tcp.unwrap());
    second.raw(b"$I\n");
    let refusal = second.read_line();
    assert!(
        !refusal.is_empty()
            && !refusal.starts_with("[VER")
            && !refusal.starts_with("[OPT")
            && refusal != "ok"
            && !refusal.starts_with('<'),
        "the second sender got a firmware reply: {refusal:?}"
    );

    assert!(first.status().starts_with("<Idle|"));
    assert_eq!(first.send("G0 X1").last().map(String::as_str), Some("ok"));
    assert!(first.status().starts_with("<Idle|MPos:1.000,"));
    drop(second);
    drop(first);
}

/// Criterion 14: the idle gap of a run with a 5 s pause is the same as in a run without it, and it is the
/// default 1 s (plus at most one step interval).
#[test]
fn c14_the_idle_gap_does_not_depend_on_the_sender_pause() {
    let lines = ["G0 X1", "G0 X2"];
    let quick = rebased_run("c14a", &lines, Duration::ZERO, 0);
    let paused = rebased_run("c14b", &lines, Duration::from_secs(5), 0);
    let (gap_quick, gap_paused) = (largest_gap(&quick), largest_gap(&paused));
    assert_eq!(gap_quick, gap_paused, "gap with and without the pause");
    assert!(
        (16_000_000..=16_000_800).contains(&gap_quick),
        "gap {gap_quick} ticks, expected 1 s (16000000)"
    );
}

/// Criterion 15: two runs with different pauses give processed streams that differ by at most 2 ticks per event.
#[test]
fn c15_different_pauses_give_the_same_processed_stream() {
    let lines = ["G0 X1", "G0 X0", "G0 Y1", "G0 Y0"];
    let a = rebased_run("c15a", &lines, Duration::ZERO, 1);
    let b = rebased_run("c15b", &lines, Duration::from_millis(1500), 1);
    let (la, lb) = (lines_of(&a), lines_of(&b));
    assert_eq!(la.len(), lb.len(), "event count");
    assert_ne!(la.len(), 0, "no events");
    for (x, y) in la.iter().zip(&lb) {
        assert_eq!((&x.1, &x.2), (&y.1, &y.2), "kind and fields");
        assert!(x.0.abs_diff(y.0) <= 2, "{x:?} vs {y:?}");
    }
}

/// Criterion 16: a dwell of 2 s keeps its 2 s in the processed stream (compared with the same program without it).
#[test]
fn c16_a_dwell_keeps_its_two_seconds() {
    let plain = rebased_run("c16a", &["G0 X1", "G0 X2"], Duration::ZERO, 0);
    let dwell = rebased_run("c16b", &["G0 X1", "G4 P2", "G0 X2"], Duration::ZERO, 0);
    let extra = largest_gap(&dwell).cast_signed() - largest_gap(&plain).cast_signed();
    assert!(
        (32_000_000 - 16_000..=32_000_000 + 16_000).contains(&extra),
        "the dwell adds {extra} ticks, expected 2 s (32000000)"
    );
}

/// Criterion 17: the tool-change wait is an idle gap: a sender that acknowledges at once and one that waits 3 s
/// give the same processed stream.
#[test]
fn c17_the_tool_change_wait_is_an_idle_gap() {
    let program = "G0 X1\nT1 M6\nG0 X2";
    let lines: Vec<&str> = program.lines().collect();
    let run = |name: &str, wait: Duration| -> String {
        let dir = scratch(name);
        let events = dir.join("events.txt");
        let rebased = dir.join("rebased.txt");
        let rebased_arg = path_arg(&rebased);
        let mut ctl = Ctl::stand_in(
            &events,
            &[
                "--speed",
                "0",
                "--exit-when-idle",
                "--rebased",
                &rebased_arg,
            ],
        );
        let mut sender = Sender::connect(ctl.tcp_address());
        for line in &lines {
            let reply = sender.send(line);
            assert_eq!(reply.last().map(String::as_str), Some("ok"), "{line}");
            if line.contains("M6") {
                while !sender.status().starts_with("<Tool") {}
                std::thread::sleep(wait);
                sender.raw(b"~");
            }
        }
        drop(sender);
        let (status, stderr) = ctl.exit(WITHIN);
        assert!(status.success(), "{status} {stderr}");
        read(&rebased)
    };
    let at_once = run("c17a", Duration::ZERO);
    let waited = run("c17b", Duration::from_secs(3));
    assert_eq!(at_once, waited);
}

// ---------------------------------------------------------------- live (built simulator)

#[test]
#[ignore = "live: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn live_c01_c03_the_spike_program_through_the_built_simulator() {
    let dir = scratch("live-c03");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::live(
        &events,
        &["--tcp", "0", "--setup", "$341=0", "--exit-when-idle"],
    );
    let mut sender = Sender::connect(ctl.tcp_address());
    assert!(sender.send("$I")[0].starts_with("[VER:"));
    sender.program(&spike());
    assert!(sender.status().starts_with("<Idle|MPos:0.000,0.000,5.000|"));
    drop(sender);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
    let text = read(&events);
    assert_full_lines(&text);
    assert_position(&text, [0.0, 0.0, 5.0]);
}

#[test]
#[ignore = "live: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn live_c10_two_runs_of_the_spike_have_the_same_motion() {
    let mut texts = Vec::new();
    for run in ["live-c10a", "live-c10b"] {
        let dir = scratch(run);
        let events = dir.join("events.txt");
        let rebased = dir.join("rebased.txt");
        let mut ctl = Ctl::live(
            &events,
            &[
                "--tcp",
                "0",
                "--setup",
                "$341=0",
                "--rebased",
                &path_arg(&rebased),
            ],
        );
        let mut sender = Sender::connect(ctl.tcp_address());
        sender.program(&spike());
        while !sender.status().starts_with("<Idle") {}
        sender.raw(&[0x06]);
        drop(sender);
        let (status, stderr) = ctl.exit(WITHIN);
        assert!(status.success(), "{status} {stderr}");
        texts.push(read(&rebased));
    }
    assert_same_motion(&texts[0], &texts[1]);
}

// ---------------------------------------------------------------- edge tests (added after reading the diff; `edge_` prefix)

/// Writes an executable python3 script into `dir`.
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/usr/bin/env python3\n{body}")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// A sender that leaves in the middle of a line: the next sender's `$I` must still get its own reply.
#[test]
fn edge_a_partial_line_of_a_sender_that_left_does_not_reach_the_next_sender() {
    let dir = scratch("e-partial");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::stand_in(&events, &["--tcp", "0"]);
    let address = ctl.tcp_address();
    let mut first = Sender::connect(address);
    assert_eq!(first.send("G0 X1"), vec!["ok".to_owned()]);
    first.raw(b"G0 X2");
    drop(first);
    std::thread::sleep(Duration::from_millis(300));
    let mut second = Sender::connect(address);
    let reply = second.send("$I");
    assert!(reply[0].starts_with("[VER:"), "second sender got {reply:?}");
    second.raw(&[0x06]);
    drop(second);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
}

/// A connection that stays silent does not hold the machine: the first one that writes owns it.
#[test]
fn edge_a_silent_connection_does_not_hold_the_machine() {
    let dir = scratch("e-silent");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::stand_in(&events, &["--tcp", "0"]);
    let address = ctl.tcp_address();
    let mut silent = Sender::connect(address);
    let mut active = Sender::connect(address);
    assert!(active.send("$I")[0].starts_with("[VER:"));
    silent.raw(b"$I\n");
    let refusal = silent.read_line();
    assert!(
        refusal.starts_with("[MSG:busy"),
        "silent connection written second got {refusal:?}"
    );
    drop(silent);
    drop(active);
    ctl.signal("-TERM");
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
}

/// A second TCP sender is refused, and its Ctrl-F does not stop the run owned by the first.
#[test]
fn edge_a_second_sender_with_ctrl_f_cannot_stop_the_owner_run() {
    let dir = scratch("e-busy");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::stand_in(&events, &["--tcp", "0"]);
    let address = ctl.tcp_address();
    let mut first = Sender::connect(address);
    assert_eq!(first.send("G0 X1"), vec!["ok".to_owned()]);
    let mut second = Sender::connect(address);
    second.raw(&[0x06]);
    let refusal = second.read_line();
    assert!(
        refusal.starts_with("[MSG:busy"),
        "second sender got {refusal:?}"
    );
    std::thread::sleep(Duration::from_millis(300));
    assert!(ctl.running(), "a refused sender stopped the simulator");
    assert!(first.status().starts_with("<Idle|MPos:1.000,0.000,0.000|"));
    first.raw(&[0x06]);
    drop(first);
    drop(second);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
    assert_position(&read(&events), [1.0, 0.0, 0.0]);
}

/// A simulator that is a directory, or a file that is not executable, is named in one line and exits non-zero.
#[test]
fn edge_a_directory_or_a_non_executable_file_is_not_a_simulator() {
    let dir = scratch("e-notexec");
    let events = dir.join("events.txt");
    let plain = dir.join("not-executable");
    std::fs::write(&plain, "x").unwrap();
    for firmware in [dir.clone(), plain] {
        let mut ctl = Ctl::spawn(
            vec![
                "run".to_owned(),
                "--events".to_owned(),
                path_arg(&events),
                "--firmware".to_owned(),
                path_arg(&firmware),
            ],
            &events,
        );
        let (status, stderr) = ctl.exit(WITHIN);
        assert!(!status.success(), "{firmware:?}: {status}");
        one_line(&stderr);
        assert!(!orphan(&events));
    }
}

/// The firmware process dies in the middle of a job: `machsim-ctl` exits non-zero with one line, no orphan.
#[test]
fn edge_a_firmware_crash_mid_job_exits_non_zero_with_one_line() {
    let dir = scratch("e-crash");
    let events = dir.join("events.txt");
    let crashing = script(
        &dir,
        "crashing-firmware.py",
        r"import socket, sys
port = int(sys.argv[sys.argv.index('-p') + 1])
server = socket.socket()
server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
server.bind(('127.0.0.1', port))
server.listen(1)
conn, _ = server.accept()
count = 0
while True:
    data = conn.recv(4096)
    if not data:
        sys.exit(0)
    count += data.count(b'\n')
    # The built-in machine's `$22=0` (spec anjs part A1) and the line before `tcp` are answered; the sender's is not.
    if count >= 3:
        sys.exit(3)
    conn.sendall(b'ok\r\n')
",
    );
    let mut ctl = Ctl::spawn(
        vec![
            "run".to_owned(),
            "--events".to_owned(),
            path_arg(&events),
            "--firmware".to_owned(),
            path_arg(&crashing),
            "--tcp".to_owned(),
            "0".to_owned(),
        ],
        &events,
    );
    let mut sender = Sender::connect(ctl.tcp_address());
    sender.raw(b"G0 X1\n");
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(!status.success(), "exit {status}");
    one_line(&stderr);
    assert!(stderr.contains("exited early"), "{stderr}");
    assert!(!orphan(&events));
}

/// Bytes that are not G-code on the socket: the run goes on and the next valid line is answered.
#[test]
fn edge_garbage_on_the_socket_does_not_stop_the_run() {
    let dir = scratch("e-garbage");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::stand_in(&events, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp_address());
    assert_eq!(sender.send("\x01\x02 %%%@@ ;;\x7f"), vec!["ok".to_owned()]);
    sender.raw(b"\x00\x7f\x1b[2J\n");
    assert!(sender.read_line().starts_with("ok"));
    assert!(sender.status().starts_with("<Idle|"));
    assert!(sender.send("$I")[0].starts_with("[VER:"));
    assert!(ctl.running());
    sender.raw(&[0x06]);
    drop(sender);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
}

/// A pty client that closes its slave frees the machine: a TCP sender after it is answered, not refused.
#[test]
fn edge_a_pty_client_that_closes_frees_the_machine() {
    let dir = scratch("e-ptyclose");
    let mut ctl = Ctl::stand_in(&dir.join("events.txt"), &["--pty", "--tcp", "0"]);
    let mut address = None;
    let mut slave = None;
    for _ in 0..2 {
        let line = ctl.line();
        if let Some(rest) = line.strip_prefix("tcp ") {
            address = Some(rest.parse::<SocketAddr>().unwrap());
        } else if let Some(rest) = line.strip_prefix("pty ") {
            slave = Some(PathBuf::from(rest));
        } else {
            panic!("unexpected line {line:?}");
        }
    }
    let client = script(
        &dir,
        "pty-client.py",
        r"import os, sys, time, tty
fd = os.open(sys.argv[1], os.O_RDWR | os.O_NOCTTY)
tty.setraw(fd)
os.write(fd, b'$I\n')
data = b''
end = time.time() + 10
while b'ok' not in data and time.time() < end:
    data += os.read(fd, 4096)
sys.exit(0 if b'[VER:' in data else 4)
",
    );
    let status = Command::new("python3")
        .arg("-I")
        .arg(&client)
        .arg(slave.unwrap())
        .status()
        .unwrap();
    assert!(
        status.success(),
        "the pty client got no version reply: {status}"
    );
    std::thread::sleep(Duration::from_millis(500));
    let mut sender = Sender::connect(address.unwrap());
    let reply = sender.send("$I");
    assert!(
        reply[0].starts_with("[VER:"),
        "after the pty closed: {reply:?}"
    );
    sender.raw(&[0x06]);
    drop(sender);
    let (exit, stderr) = ctl.exit(WITHIN);
    assert!(exit.success(), "{exit} {stderr}");
}

/// The sender leaves in the middle of a job with `--exit-when-idle`: the run is stopped cleanly, a partial line is
/// not executed, and the file ends with a full line.
#[test]
fn edge_exit_when_idle_after_a_sender_leaves_mid_line() {
    let dir = scratch("e-midjob");
    let events = dir.join("events.txt");
    let mut ctl = Ctl::stand_in(&events, &["--tcp", "0", "--exit-when-idle"]);
    let mut sender = Sender::connect(ctl.tcp_address());
    sender.program("G0 X1\nG0 Y2\nG0 Z-3");
    sender.raw(b"G0 X");
    drop(sender);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
    let text = read(&events);
    assert_full_lines(&text);
    assert_position(&text, [1.0, 2.0, -3.0]);
}

/// Idle markers at the start of the file, back to back, and at the end: the processed file keeps every step and
/// stays a well-formed, monotonic event list.
#[test]
fn edge_idle_markers_at_start_back_to_back_and_at_end() {
    let dir = scratch("e-markers");
    let events = dir.join("events.txt");
    let rebased = dir.join("rebased.txt");
    let rebased_arg = path_arg(&rebased);
    let mut ctl = Ctl::stand_in(
        &events,
        &[
            "--speed",
            "0",
            "--exit-when-idle",
            "--rebased",
            &rebased_arg,
        ],
    );
    let mut sender = Sender::connect(ctl.tcp_address());
    // Three lines in one write: two dwells of zero length, then a move, so the markers come back to back.
    sender.raw(b"G4 P0\nG4 P0\nG0 X1\n");
    for _ in 0..3 {
        assert_eq!(sender.read_line(), "ok");
    }
    drop(sender);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
    let raw = read(&events);
    assert_full_lines(&raw);
    assert!(
        lines_of(&raw).iter().any(|l| l.1 == "I"),
        "no idle marker in the raw file"
    );
    let processed = read(&rebased);
    let ticks: Vec<u64> = lines_of(&processed).iter().map(|l| l.0).collect();
    assert!(ticks.windows(2).all(|w| w[0] <= w[1]), "ticks go backwards");
    assert_eq!(
        steps(&processed).len(),
        250,
        "steps lost in the processed file"
    );
    assert_position(&processed, [1.0, 0.0, 0.0]);
}
