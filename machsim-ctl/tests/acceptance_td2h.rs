//! Black-box acceptance tests of spec td2h (`specs/td2h-linuxcnc-target/specification.md`) for LinuxCNC as the second
//! firmware target. They start `scripts/build_linuxcnc.sh`, `machsim-ctl run` and LinuxCNC as processes and talk to them
//! only through their command line, stdout, stderr, exit status, TCP port, event files and processes.
//! Gate tests (no `#[ignore]`) run against the stand-in in `tests/stand-in/linuxcnc/` or against recorded fixtures.
//! The `#[ignore]` tests need the real LinuxCNC built by `scripts/build_linuxcnc.sh` into `firmware/`; run them alone
//! (`cargo nextest run --workspace -E 'test(/td2h|linuxcnc/)' --run-ignored only`), they share TCP port 5007.
//! Criterion numbers in the names refer to the specification. Written before the implementation was read.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use machsim_core::ClockRate;
use machsim_core::parse_events;

/// One sample of the HAL sampler (base period 25 000 ns) is 400 ticks of the 16 MHz clock.
const TICKS_PER_SAMPLE: u64 = 400;
const CLOCK_HZ: f64 = 16_000_000.0;
const LIVE_PROCESSES: [&str; 6] = [
    "linuxcnc",
    "linuxcncsvr",
    "halsampler",
    "milltask",
    "rtapi_app",
    "linuxcncrsh",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures").join(name)
}

fn ini() -> PathBuf {
    root().join("firmware-configs/linuxcnc/machsim-3axis/machsim-3axis.ini")
}

fn stand_in_bin() -> PathBuf {
    root().join("tests/stand-in/linuxcnc/bin")
}

fn stand_in_linuxcnc() -> PathBuf {
    stand_in_bin().join("linuxcnc")
}

fn s(path: &Path) -> String {
    path.display().to_string()
}

fn owned(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

/// An empty directory below the target directory, named for the test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("acc-td2h-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn path_with(first: &[&Path]) -> String {
    let mut parts: Vec<String> = first.iter().map(|p| s(p)).collect();
    parts.push(std::env::var("PATH").unwrap_or_default());
    parts.join(":")
}

fn fake_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// The TCP port of `linuxcncrsh` in the config: `DISPLAY = linuxcncrsh -p 5007 -n machsim`.
fn ini_port() -> u16 {
    let text = fs::read_to_string(ini()).unwrap();
    let line = text
        .lines()
        .find(|line| line.trim_start().starts_with("DISPLAY"))
        .unwrap();
    line.split_whitespace()
        .skip_while(|word| *word != "-p")
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

/// Serialises every test that binds the `linuxcncrsh` port (all of them share 127.0.0.1:5007).
struct PortLock(PathBuf);

impl PortLock {
    fn take() -> PortLock {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("acc-td2h-port.lock");
        let end = Instant::now() + Duration::from_mins(15);
        loop {
            if let Ok(mut file) = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                write!(file, "{}", std::process::id()).unwrap();
                return PortLock(path);
            }
            // A lock left by a test process that was killed (timeout) belongs to nobody any more.
            let owner = fs::read_to_string(&path).unwrap_or_default();
            if owner
                .trim()
                .parse::<u32>()
                .is_ok_and(|pid| !Path::new(&format!("/proc/{pid}")).exists())
            {
                drop(fs::remove_file(&path));
            }
            assert!(Instant::now() < end, "port lock held for 15 minutes");
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

impl Drop for PortLock {
    fn drop(&mut self) {
        drop(fs::remove_file(&self.0));
    }
}

fn pgrep(args: &[&str]) -> Vec<String> {
    let out = Command::new("pgrep").args(args).output().unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

/// Processes whose command line contains `text` (the stand-in or scratch files of a test).
fn processes_with(text: &str) -> Vec<String> {
    pgrep(&["-fa", text])
}

/// The LinuxCNC process names of spec td2h criterion 13, when any is running.
fn live_processes() -> Vec<String> {
    LIVE_PROCESSES
        .iter()
        .flat_map(|name| pgrep(&["-x", "-l", name]))
        .collect()
}

/// Waits up to `secs` for `check` to return nothing; returns what is left.
fn wait_gone(check: impl Fn() -> Vec<String>, secs: u64) -> Vec<String> {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let left = check();
        if left.is_empty() || Instant::now() >= end {
            return left;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn port_open(port: u16) -> bool {
    TcpStream::connect(("127.0.0.1", port)).is_ok()
}

fn wait_port(port: u16, secs: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if port_open(port) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

fn non_empty_lines(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

/// An event file path for the refusals, which stop before anything is written.
fn refusal_events() -> String {
    s(&Path::new(env!("CARGO_TARGET_TMPDIR")).join("acc-td2h-refusal.txt"))
}

/// `machsim-ctl run` with the arguments; the environment `PATH` starts with `first`.
fn ctl(first: &[&Path], arguments: Vec<String>) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"));
    command
        .arg("run")
        .args(arguments)
        .env("PATH", path_with(first))
        .stdin(Stdio::null());
    command
}

/// Runs to the end, or kills after `within` and fails.
fn run_within(mut command: Command, within: Duration) -> Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + within;
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if Instant::now() >= end {
            drop(child.kill());
            let out = child.wait_with_output().unwrap();
            panic!(
                "still running after {within:?}; stdout {:?}; stderr {:?}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn gunzip(path: &Path) -> String {
    let out = Command::new("gzip").arg("-dc").arg(path).output().unwrap();
    assert!(out.status.success(), "gzip -dc {}", s(path));
    String::from_utf8(out.stdout).unwrap()
}

/// A spawned `machsim-ctl run` whose stdout is read line by line.
struct Ctl {
    child: Child,
    out: BufReader<std::process::ChildStdout>,
}

impl Ctl {
    fn spawn(mut command: Command) -> Ctl {
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Ctl { child, out }
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        line.trim_end().to_owned()
    }

    fn signal(&self, signal: &str) {
        let status = Command::new("kill")
            .args([signal, &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success(), "kill {signal}");
    }

    /// Waits for the exit and returns the status code and stderr; fails after `within`.
    fn finish(mut self, within: Duration) -> (Option<i32>, String) {
        let end = Instant::now() + within;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                let mut stderr = String::new();
                if let Some(mut pipe) = self.child.stderr.take() {
                    std::io::Read::read_to_string(&mut pipe, &mut stderr).unwrap();
                }
                return (status.code(), stderr);
            }
            assert!(Instant::now() < end, "no exit within {within:?}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Ctl {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            drop(self.child.kill());
            drop(self.child.wait());
        }
    }
}

/// A LinuxCNC started by the test from the built install (`firmware/`), headless, no DISPLAY.
struct Linuxcnc {
    child: Child,
    dir: PathBuf,
}

impl Linuxcnc {
    fn start() -> Linuxcnc {
        // LinuxCNC writes `machsim.var` and its backup next to the ini, so it runs on a copy in a scratch directory.
        let dir = scratch("live-linuxcnc");
        for entry in fs::read_dir(ini().parent().unwrap()).unwrap() {
            let path = entry.unwrap().path();
            fs::copy(&path, dir.join(path.file_name().unwrap())).unwrap();
        }
        let log = fs::File::create(dir.join("linuxcnc.log")).unwrap();
        let script = format!(
            ". '{}' && exec linuxcnc '{}'",
            s(&root().join("firmware/linuxcnc-env.sh")),
            s(&dir.join(ini().file_name().unwrap()))
        );
        let child = Command::new("bash")
            .args(["-c", &script])
            .current_dir(&dir)
            .env_remove("DISPLAY")
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone().unwrap()))
            .stderr(Stdio::from(log))
            .spawn()
            .unwrap();
        Linuxcnc { child, dir }
    }
}

impl Drop for Linuxcnc {
    fn drop(&mut self) {
        drop(
            Command::new("kill")
                .args(["-TERM", &self.child.id().to_string()])
                .status(),
        );
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(self.child.kill());
        drop(self.child.wait());
        // `linuxcncsvr` and the real-time helper outlive the script; every helper has this run's directory in its
        // command line. Nothing may stay behind for the next test (it would hold the port and the CPU).
        for signal in ["-TERM", "-KILL"] {
            drop(
                Command::new("pkill")
                    .args([signal, "-f"])
                    .arg(&self.dir)
                    .status(),
            );
            std::thread::sleep(Duration::from_millis(300));
        }
        drop(
            Command::new("bash")
                .args([
                    "-c",
                    &format!(
                        ". '{}' && rtapi_app exit",
                        s(&root().join("firmware/linuxcnc-env.sh"))
                    ),
                ])
                .status(),
        );
        drop(Command::new("ipcrm").args(["-M", "0x48534130"]).status());
        wait_gone(|| pgrep(&["-x", "-l", "rtapi_app"]), 10);
    }
}

/// A client of `linuxcncrsh`: one line out, one line back.
struct Rsh {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
}

impl Rsh {
    fn connect(port: u16) -> Rsh {
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let reader = BufReader::new(stream.try_clone().unwrap());
        Rsh { stream, reader }
    }

    fn send(&mut self, line: &str) -> String {
        writeln!(self.stream, "{line}").unwrap();
        let mut reply = String::new();
        self.reader.read_line(&mut reply).unwrap();
        // linuxcncrsh answers a `get` with two lines: the command echoed, then the value. Reading only the first
        // would leave the value queued and every later answer one line behind.
        if line.starts_with("get") && reply.trim_end() == line {
            reply.clear();
            self.reader.read_line(&mut reply).unwrap();
        }
        reply.trim_end().to_owned()
    }
}

/// The last word of a reply: `RUNNING`, `IDLE`, `OK`, ... (the echo of the command comes first).
fn last_word(reply: &str) -> &str {
    reply.split_whitespace().last().unwrap_or("")
}

/// Sends the program of spec td2h criterion 3 and waits until it is idle again after it was running.
/// Returns the client and the time from `set run` to idle.
fn run_program(port: u16, program: &Path, within: Duration) -> (Rsh, Duration) {
    let mut client = Rsh::connect(port);
    assert!(
        client
            .send("hello EMC machsim 1.0")
            .starts_with("HELLO ACK")
    );
    client.send("set enable EMCTOO");
    // The spec's command list omits these two; the config's loopback e-stop starts engaged, so a real LinuxCNC
    // refuses `set mode auto` and `set run` without them.
    client.send("set estop off");
    client.send("set machine on");
    client.send("set mode auto");
    client.send(&format!("set open {}", s(program)));
    let started = Instant::now();
    client.send("set run");
    let end = started + within;
    let mut seen_running = false;
    loop {
        let status = client.send("get program_status");
        match last_word(&status) {
            "RUNNING" => seen_running = true,
            "IDLE" if seen_running => return (client, started.elapsed()),
            _ => {}
        }
        assert!(
            Instant::now() < end,
            "program not idle after {within:?}; last reply {status:?}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// What an event file says: step counts per axis, extent and the non-step events (spec w51j format, 16 MHz ticks).
#[derive(Debug, Default)]
struct Tally {
    net: [i64; 3],
    min: [i64; 3],
    max: [i64; 3],
    count: [u64; 3],
    forward: [u64; 3],
    backward: [u64; 3],
    /// Exact `S` lines as written: `<tick> S <step bits> <direction bits>`.
    s_lines: Vec<String>,
    s_ticks: Vec<u64>,
    /// The ticks of the steps of each axis.
    axis_ticks: [Vec<u64>; 3],
    spindle: Vec<String>,
    coolant: Vec<String>,
    tools: Vec<String>,
    idle: usize,
    gaps: Vec<u64>,
    last_tick: u64,
}

fn tally(text: &str) -> Tally {
    let mut t = Tally::default();
    let mut previous: Option<u64> = None;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let tick: u64 = fields[0]
            .parse()
            .unwrap_or_else(|_| panic!("no tick: {line:?}"));
        t.last_tick = t.last_tick.max(tick);
        match fields.get(1).copied() {
            Some("S") => {
                let step: u32 = fields[2].parse().unwrap();
                let dir: u32 = fields[3].parse().unwrap();
                for axis in 0..3 {
                    if step & (1 << axis) != 0 {
                        t.axis_ticks[axis].push(tick);
                        t.count[axis] += 1;
                        if dir & (1 << axis) != 0 {
                            t.net[axis] -= 1;
                            t.backward[axis] += 1;
                        } else {
                            t.net[axis] += 1;
                            t.forward[axis] += 1;
                        }
                    }
                    t.min[axis] = t.min[axis].min(t.net[axis]);
                    t.max[axis] = t.max[axis].max(t.net[axis]);
                }
                t.s_lines.push(format!("{tick} S {step} {dir}"));
                t.s_ticks.push(tick);
                if let Some(p) = previous {
                    t.gaps.push(tick.saturating_sub(p));
                }
                previous = Some(tick);
            }
            Some("M") => t.spindle.push(fields[2..].join(" ")),
            Some("C") => t.coolant.push(fields[2..].join(" ")),
            Some("T") => t.tools.push(fields[2..].join(" ")),
            Some("I") => t.idle += 1,
            _ => panic!("unknown event line {line:?}"),
        }
    }
    t
}

fn assert_within_steps(actual: [i64; 3], expected: [i64; 3], tolerance: i64, what: &str) {
    for axis in 0..3 {
        assert!(
            (actual[axis] - expected[axis]).abs() <= tolerance,
            "{what}: axis {axis} is {} steps, expected {} (tolerance {tolerance})",
            actual[axis],
            expected[axis]
        );
    }
}

/// The three axes of the spec's `machsim-3axis` config at the grblHAL spike's end position: X 0, Y 0, Z 5.000 mm.
const FINAL_STEPS: [i64; 3] = [0, 0, 1250];

/// Stand-in command for `machsim-ctl run --controller linuxcnc` with the stand-in `linuxcnc` and the given program.
fn stand_in_args(gcode: &Path, events: &Path) -> Vec<String> {
    ctl_args(&stand_in_linuxcnc(), gcode, events)
}

/// `--controller linuxcnc` with the LinuxCNC at `firmware`, the program and the event file.
fn ctl_args(firmware: &Path, gcode: &Path, events: &Path) -> Vec<String> {
    let mut args = owned(&["--controller", "linuxcnc", "--firmware"]);
    args.push(s(firmware));
    args.extend(owned(&["--gcode"]));
    args.push(s(gcode));
    args.extend(owned(&["--events"]));
    args.push(s(events));
    args
}

/// A `linuxcnc` stand-in in `dir` that serves `linuxcncrsh` like the repository stand-in; `mode` is `exit-on-run`
/// (exits when the program starts) or `forever` (the program never ends).
fn fake_linuxcnc(dir: &Path, mode: &str) -> PathBuf {
    let body = r#"#!/usr/bin/env python3
import re
import socket
import sys

MODE = "__MODE__"
ini = open(sys.argv[1]).read()
port = int(re.search(r"^DISPLAY\s*=\s*linuxcncrsh\s+-p\s+(\d+)", ini, re.M).group(1))
server = socket.socket()
server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
server.bind(("127.0.0.1", port))
server.listen(5)
while True:
    conn, _ = server.accept()
    for raw in conn.makefile("rb"):
        cmd = raw.decode().strip()
        if cmd == "set run" and MODE == "exit-on-run":
            sys.exit(1)
        if cmd.startswith("hello"):
            reply = "HELLO ACK EMCNETSVR 1.1"
        elif cmd == "get program_status":
            reply = cmd + "\r\nPROGRAM_STATUS RUNNING"
        else:
            reply = cmd
        conn.sendall((reply + "\r\n").encode())
"#;
    fake_script(dir, "linuxcnc", &body.replace("__MODE__", mode))
}

/// A `halsampler` in `dir` that prints the file `rows` at once and then waits for a signal (as the real one does).
fn fake_halsampler(dir: &Path, rows: &Path) -> PathBuf {
    let body = r#"#!/usr/bin/env python3
import signal
import sys

sys.stdout.write(open("__ROWS__").read())
sys.stdout.flush()
signal.pause()
"#;
    fake_script(dir, "halsampler", &body.replace("__ROWS__", &s(rows)))
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 1: the build script (gate part; the live run is below).

#[test]
fn c1_build_script_without_the_tools_exits_nonzero_naming_one_program() {
    let dir = scratch("c1-no-tools");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    // Every program of /usr/bin except the build tools the script checks for.
    for entry in fs::read_dir("/usr/bin").unwrap() {
        let name = entry.unwrap().file_name();
        let text = name.to_string_lossy().to_string();
        if [
            "git", "curl", "tar", "bzip2", "gcc", "g++", "make", "cc", "c++",
        ]
        .contains(&text.as_str())
        {
            continue;
        }
        std::os::unix::fs::symlink(Path::new("/usr/bin").join(&name), bin.join(&name)).unwrap();
    }
    let out = Command::new("/usr/bin/bash")
        .arg(root().join("scripts/build_linuxcnc.sh"))
        .env_clear()
        .env("PATH", &bin)
        .output()
        .unwrap();
    assert!(!out.status.success(), "exit 0 without the tools");
    let lines = non_empty_lines(&out.stderr);
    assert_eq!(lines.len(), 1, "one line expected, got {lines:?}");
    assert!(
        lines[0].contains("git"),
        "the line names the program: {lines:?}"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 4, 5, 6, 7, 9 on the recorded fixtures (no LinuxCNC needed).

#[test]
fn c4_recorded_linuxcnc_events_parse_and_hold_spindle_coolant_and_tool_change() {
    let text = gunzip(&fixture("linuxcnc-3axis.events.txt.gz"));
    let parsed = parse_events(&text, ClockRate::GRBLHAL_SIM);
    assert!(
        parsed.is_ok(),
        "parser of w51j rejects the file: {:?}",
        parsed.err()
    );
    let t = tally(&text);
    for (axis, count) in t.count.iter().enumerate() {
        assert!(*count > 0, "no steps on axis {axis}");
    }
    assert!(
        t.spindle.iter().any(|line| line == "1 0 12000"),
        "spindle on at S12000: {:?}",
        t.spindle
    );
    assert!(
        t.coolant.iter().any(|line| line == "1 0"),
        "flood on: {:?}",
        t.coolant
    );
    assert!(
        t.coolant.iter().any(|line| line == "0 0"),
        "flood off: {:?}",
        t.coolant
    );
    assert!(
        t.tools.iter().any(|line| line == "1"),
        "tool change to T1: {:?}",
        t.tools
    );
    let transcript = fs::read_to_string(fixture("linuxcnc-3axis.transcript.txt")).unwrap();
    assert!(
        transcript.contains("sampler overruns 0"),
        "the recorded run had overruns"
    );
}

#[test]
fn c5_recorded_step_sums_equal_the_final_position_within_one_step() {
    let t = tally(&gunzip(&fixture("linuxcnc-3axis.events.txt.gz")));
    assert_within_steps(
        t.net,
        FINAL_STEPS,
        1,
        "step sum against the final position of the run",
    );
    // The recorded last read of linuxcncrsh was ABS_ACT_POS 0 0 5 (5.000 mm = 1250 steps).
    let transcript = fs::read_to_string(fixture("linuxcnc-3axis.transcript.txt")).unwrap();
    assert!(
        transcript.contains("ABS_ACT_POS 0.000000 0.000000 5.000000"),
        "last read is not 0 0 5"
    );
}

#[test]
fn c6_recorded_linuxcnc_and_grblhal_end_at_the_same_place_within_20_micrometres() {
    let linuxcnc = tally(&gunzip(&fixture("linuxcnc-3axis.events.txt.gz")));
    let grblhal = tally(&gunzip(&fixture("3axis-fast-a.events.txt.gz")));
    assert_within_steps(linuxcnc.net, grblhal.net, 1, "final tool position");
    assert_within_steps(linuxcnc.min, grblhal.min, 5, "per-axis minimum (0.02 mm)");
    assert_within_steps(linuxcnc.max, grblhal.max, 5, "per-axis maximum (0.02 mm)");
    assert_within_steps(grblhal.net, FINAL_STEPS, 1, "grblHAL final position");
}

#[test]
fn c7_recorded_step_times_are_sample_index_times_the_base_period() {
    // The min program was sampled into halsampler rows: tag, step0 dir0 step1 dir1 step2 dir2, then spindle, flood, mist,
    // speed, tool, in-position. A step is a rising edge of stepN; its event is at sample index times 400 ticks.
    let rows = gunzip(&fixture("linuxcnc-min.halsampler.txt.gz"));
    let mut previous = [0u32; 3];
    let mut expected: Vec<String> = Vec::new();
    for row in rows.lines().filter(|row| !row.trim().is_empty()) {
        let f: Vec<u32> = row
            .split_whitespace()
            .take(7)
            .map(|v| v.parse().unwrap_or(0))
            .collect();
        let mut step = 0;
        let mut dir = 0;
        for axis in 0..3 {
            let now = f[1 + 2 * axis];
            if now == 1 && previous[axis] == 0 {
                step |= 1 << axis;
                if f[2 + 2 * axis] == 1 {
                    dir |= 1 << axis;
                }
            }
            previous[axis] = now;
        }
        if step != 0 {
            expected.push(format!(
                "{} S {step} {dir}",
                u64::from(f[0]) * TICKS_PER_SAMPLE
            ));
        }
    }
    let events = fs::read_to_string(fixture("linuxcnc-min.events.txt")).unwrap();
    let actual: Vec<String> = events
        .lines()
        .filter(|line| line.split_whitespace().nth(1) == Some("S"))
        .map(str::to_owned)
        .collect();
    assert!(
        !actual.is_empty(),
        "no step events in the recorded converter output"
    );
    assert_eq!(actual.first(), expected.first(), "first step time");
    assert_eq!(actual.last(), expected.last(), "last step time");
    assert_eq!(
        actual, expected,
        "every step event sits on its sample index times the base period"
    );
    for tick in tally(&events).s_ticks {
        assert_eq!(
            tick % TICKS_PER_SAMPLE,
            0,
            "tick {tick} is not on the 25 000 ns grid"
        );
    }
}

#[test]
fn c9_stand_in_converter_output_is_the_recorded_event_file_byte_for_byte() {
    let _lock = PortLock::take();
    let dir = scratch("c9-byte");
    let events = dir.join("events.txt");
    let stand_in = stand_in_bin();
    let out = run_within(
        ctl(
            &[&stand_in],
            stand_in_args(&fixture("linuxcnc-min.nc"), &events),
        ),
        Duration::from_secs(120),
    );
    assert!(
        out.status.success(),
        "exit {:?}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let written = fs::read(&events).unwrap();
    let recorded = fs::read(fixture("linuxcnc-min.events.txt")).unwrap();
    assert!(
        written == recorded,
        "converter output differs from the recorded file"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 11, 12 (pty), argument errors: refused before anything starts.

#[test]
fn c11_speed_other_than_one_is_refused_with_one_line() {
    for speed in ["0", "2"] {
        let out = run_within(
            ctl(
                &[],
                owned(&[
                    "--controller",
                    "linuxcnc",
                    "--events",
                    &refusal_events(),
                    "--speed",
                    speed,
                    "--gcode",
                    &s(&fixture("linuxcnc-min.nc")),
                ]),
            ),
            Duration::from_secs(30),
        );
        assert!(!out.status.success(), "--speed {speed} accepted");
        let lines = non_empty_lines(&out.stderr);
        assert_eq!(lines.len(), 1, "--speed {speed}: {lines:?}");
        assert!(lines[0].contains("real time"), "--speed {speed}: {lines:?}");
    }
}

#[test]
fn c12_pty_with_linuxcnc_is_refused_with_one_line() {
    let out = run_within(
        ctl(
            &[],
            owned(&[
                "--controller",
                "linuxcnc",
                "--events",
                &refusal_events(),
                "--pty",
            ]),
        ),
        Duration::from_secs(30),
    );
    assert!(!out.status.success(), "--pty accepted with linuxcnc");
    let lines = non_empty_lines(&out.stderr);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].to_lowercase().contains("serial"), "{lines:?}");
}

#[test]
fn c13_unknown_controller_is_refused_with_one_line() {
    let out = run_within(
        ctl(
            &[],
            owned(&[
                "--controller",
                "marlin",
                "--events",
                &refusal_events(),
                "--gcode",
                &s(&fixture("linuxcnc-min.nc")),
            ]),
        ),
        Duration::from_secs(30),
    );
    assert!(!out.status.success(), "--controller marlin accepted");
    assert_eq!(non_empty_lines(&out.stderr).len(), 1, "{:?}", out.stderr);
}

#[test]
fn c13_missing_install_exits_nonzero_naming_the_build_script() {
    let out = run_within(
        ctl(
            &[],
            owned(&[
                "--controller",
                "linuxcnc",
                "--firmware",
                "/nonexistent/linuxcnc",
                "--events",
                &refusal_events(),
                "--gcode",
                &s(&fixture("linuxcnc-min.nc")),
            ]),
        ),
        Duration::from_secs(60),
    );
    assert!(!out.status.success(), "exit 0 without LinuxCNC");
    let lines = non_empty_lines(&out.stderr);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("scripts/build_linuxcnc.sh"), "{lines:?}");
}

#[test]
fn c17_the_guide_says_how_to_build_and_run_and_what_does_not_work() {
    let guide = fs::read_to_string(root().join("docs/guides/linuxcnc.md")).unwrap();
    assert!(
        guide.contains("scripts/build_linuxcnc.sh"),
        "build step missing"
    );
    assert!(guide.contains("--controller linuxcnc"), "run step missing");
    assert!(guide.contains("127.0.0.1"), "loopback-only note missing");
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 10, 13 with the stand-in: the launcher's own behaviour, with a recorded or fake halsampler.

#[test]
fn c13_port_in_use_exits_nonzero_with_one_line_and_leaves_nothing() {
    let _lock = PortLock::take();
    let held = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = held.local_addr().unwrap().port();
    let dir = scratch("c13-port");
    let events = dir.join("events.txt");
    let mut arguments = stand_in_args(&fixture("linuxcnc-min.nc"), &events);
    arguments.extend(owned(&["--tcp", &port.to_string()]));
    let out = run_within(ctl(&[&stand_in_bin()], arguments), Duration::from_secs(150));
    assert!(!out.status.success(), "exit 0 with the port taken");
    assert_eq!(
        non_empty_lines(&out.stderr).len(),
        1,
        "{:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        wait_gone(|| processes_with(&s(&stand_in_bin())), 10).is_empty(),
        "leftover processes"
    );
    drop(held);
}

#[test]
fn c13_linuxcnc_exiting_mid_job_exits_nonzero_with_one_line_and_leaves_nothing() {
    let _lock = PortLock::take();
    let dir = scratch("c13-exit-mid");
    fake_linuxcnc(&dir, "exit-on-run");
    let rows = dir.join("rows.txt");
    fs::write(&rows, gunzip(&fixture("linuxcnc-min.halsampler.txt.gz"))).unwrap();
    fake_halsampler(&dir, &rows);
    let events = dir.join("events.txt");
    let out = run_within(
        ctl(
            &[&dir, &stand_in_bin()],
            ctl_args(&dir.join("linuxcnc"), &fixture("linuxcnc-min.nc"), &events),
        ),
        Duration::from_secs(120),
    );
    assert!(!out.status.success(), "exit 0 when LinuxCNC exited mid-job");
    assert_eq!(
        non_empty_lines(&out.stderr).len(),
        1,
        "{:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        wait_gone(|| processes_with(&s(&dir)), 10).is_empty(),
        "leftover processes"
    );
}

#[test]
fn c13_sigint_and_sigterm_leave_no_process() {
    for signal in ["-INT", "-TERM"] {
        let _lock = PortLock::take();
        let dir = scratch(&format!("c13-signal-{}", &signal[1..]));
        fake_linuxcnc(&dir, "forever");
        let events = dir.join("events.txt");
        let command = ctl(
            &[&dir, &stand_in_bin()],
            ctl_args(&dir.join("linuxcnc"), &fixture("linuxcnc-min.nc"), &events),
        );
        let mut ctl_process = Ctl::spawn(command);
        let first = ctl_process.line();
        assert!(first.starts_with("tcp 127.0.0.1:"), "first line {first:?}");
        let printed: u16 = first.rsplit(':').next().unwrap().parse().unwrap();
        std::thread::sleep(Duration::from_secs(2));
        ctl_process.signal(signal);
        let (_, _) = ctl_process.finish(Duration::from_secs(60));
        assert!(
            wait_gone(|| processes_with(&s(&dir)), 10).is_empty(),
            "{signal}: leftover linuxcnc or sampler"
        );
        assert!(
            wait_gone(|| processes_with(&s(&stand_in_bin())), 10).is_empty(),
            "{signal}: leftover stand-in"
        );
        assert!(!port_open(printed), "{signal}: port {printed} still open");
    }
}

#[test]
fn c13_halsampler_malformed_output_fails_the_run() {
    let _lock = PortLock::take();
    let dir = scratch("c13-malformed");
    let rows = dir.join("rows.txt");
    fs::write(
        &rows,
        "0 1 0 0 0 0 0 0 0 0 0 0.000000 0 1\nthis is not a sample row\n2 x y\n",
    )
    .unwrap();
    fake_halsampler(&dir, &rows);
    let events = dir.join("events.txt");
    let out = run_within(
        ctl(
            &[&dir, &stand_in_bin()],
            stand_in_args(&fixture("linuxcnc-min.nc"), &events),
        ),
        Duration::from_secs(150),
    );
    assert!(
        !out.status.success(),
        "malformed halsampler output accepted"
    );
    assert!(
        !non_empty_lines(&out.stderr).is_empty(),
        "no cause on stderr"
    );
    assert!(
        wait_gone(|| processes_with(&s(&dir)), 10).is_empty(),
        "leftover processes"
    );
}

#[test]
fn c13_halsampler_empty_output_fails_the_run() {
    let _lock = PortLock::take();
    let dir = scratch("c13-empty");
    let rows = dir.join("rows.txt");
    fs::write(&rows, "").unwrap();
    fake_halsampler(&dir, &rows);
    let events = dir.join("events.txt");
    let out = run_within(
        ctl(
            &[&dir, &stand_in_bin()],
            stand_in_args(&fixture("linuxcnc-min.nc"), &events),
        ),
        Duration::from_secs(150),
    );
    assert!(
        !out.status.success(),
        "a job with steps and no sampler rows was accepted"
    );
    assert!(
        !non_empty_lines(&out.stderr).is_empty(),
        "no cause on stderr"
    );
}

#[test]
fn c4_halsampler_overrun_line_fails_the_run_and_names_the_overrun() {
    let _lock = PortLock::take();
    let dir = scratch("c4-overrun");
    let text = gunzip(&fixture("linuxcnc-min.halsampler.txt.gz"));
    let mut lines: Vec<&str> = text.lines().collect();
    lines.insert(500, "overrun");
    let rows = dir.join("rows.txt");
    fs::write(&rows, lines.join("\n") + "\n").unwrap();
    fake_halsampler(&dir, &rows);
    let events = dir.join("events.txt");
    let out = run_within(
        ctl(
            &[&dir, &stand_in_bin()],
            stand_in_args(&fixture("linuxcnc-min.nc"), &events),
        ),
        Duration::from_secs(150),
    );
    assert!(!out.status.success(), "sampler overrun accepted");
    let stderr = String::from_utf8_lossy(&out.stderr).to_lowercase();
    assert!(
        stderr.contains("overrun") || stderr.contains("lost"),
        "the message does not name the overrun: {stderr:?}"
    );
}

#[test]
fn c10_stand_in_run_prints_the_tcp_line_first_and_exits_zero() {
    let _lock = PortLock::take();
    let dir = scratch("c10-stand-in");
    let events = dir.join("events.txt");
    let mut ctl_process = Ctl::spawn(ctl(
        &[&stand_in_bin()],
        stand_in_args(&fixture("linuxcnc-min.nc"), &events),
    ));
    let first = ctl_process.line();
    assert!(
        first.starts_with("tcp 127.0.0.1:"),
        "first stdout line {first:?}"
    );
    let (code, stderr) = ctl_process.finish(Duration::from_secs(150));
    assert_eq!(code, Some(0), "stderr {stderr:?}");
    assert!(events.exists(), "no event file");
}

// ---------------------------------------------------------------------------------------------------------------------
// Live tests: the real LinuxCNC in firmware/. Run alone with `--run-ignored only`.

#[test]
#[ignore = "needs the LinuxCNC install in firmware/ (scripts/build_linuxcnc.sh), run alone; criterion 1"]
fn live_c1_build_script_reports_version_and_second_run_is_quick() {
    let _lock = PortLock::take();
    let stamp = root().join("firmware/linuxcnc-src/.machsim-built");
    let first = Command::new("bash")
        .arg(root().join("scripts/build_linuxcnc.sh"))
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let text = String::from_utf8_lossy(&first.stdout).to_string();
    assert!(
        text.contains("v2.9.9") && text.contains("633d470"),
        "version and pin: {text}"
    );
    let before = fs::metadata(&stamp).unwrap().modified().unwrap();
    let start = Instant::now();
    let second = Command::new("bash")
        .arg(root().join("scripts/build_linuxcnc.sh"))
        .output()
        .unwrap();
    assert!(second.status.success());
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "second run took {:?}",
        start.elapsed()
    );
    assert_eq!(
        fs::metadata(&stamp).unwrap().modified().unwrap(),
        before,
        "second run changed the build"
    );
}

#[test]
#[ignore = "needs the LinuxCNC install in firmware/, run alone; criterion 2"]
fn live_c2_starts_headless_and_lists_three_steppers() {
    let _lock = PortLock::take();
    let _linuxcnc = Linuxcnc::start();
    assert!(
        wait_port(ini_port(), 30),
        "linuxcncrsh port not open within 30 s"
    );
    let out = Command::new("bash")
        .args([
            "-c",
            &format!(
                ". '{}' && halcmd show pin stepgen",
                s(&root().join("firmware/linuxcnc-env.sh"))
            ),
        ])
        .env_remove("DISPLAY")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    for axis in 0..3 {
        assert!(
            text.contains(&format!("stepgen.{axis}")),
            "no stepgen.{axis}: {text}"
        );
    }
}

#[test]
#[ignore = "needs the LinuxCNC install in firmware/, run alone; criterion 3"]
fn live_c3_fixture_program_runs_to_its_end_and_position_is_readable() {
    let _lock = PortLock::take();
    let _linuxcnc = Linuxcnc::start();
    assert!(wait_port(ini_port(), 30));
    let (mut client, _) = run_program(
        ini_port(),
        &fixture("grblhal-3axis.nc"),
        Duration::from_secs(180),
    );
    let reply = client.send("get abs_act_pos");
    let values: Vec<f64> = reply
        .split_whitespace()
        .skip_while(|word| *word != "ABS_ACT_POS")
        .skip(1)
        .take(3)
        .map(|v| v.parse().unwrap())
        .collect();
    assert_eq!(values.len(), 3, "position reply {reply:?}");
    for (value, want) in values.iter().zip([0.0, 0.0, 5.0]) {
        assert!((value - want).abs() <= 0.004, "position {values:?}");
    }
    assert_eq!(last_word(&client.send("get error")), "OK");
}

#[test]
#[ignore = "needs the LinuxCNC install in firmware/, run alone; criteria 4, 5, 10"]
fn live_c10_controller_run_writes_events_that_sum_to_the_final_position() {
    let _lock = PortLock::take();
    let dir = scratch("live-c10");
    let events = dir.join("out.txt");
    let mut command = ctl(
        &[],
        owned(&[
            "--controller",
            "linuxcnc",
            "--gcode",
            &s(&fixture("grblhal-3axis.nc")),
            "--events",
            &s(&events),
        ]),
    );
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut ctl_process = Ctl::spawn(command);
    let first = ctl_process.line();
    assert!(
        first.starts_with("tcp 127.0.0.1:"),
        "first stdout line {first:?}"
    );
    let (code, stderr) = ctl_process.finish(Duration::from_secs(600));
    assert_eq!(code, Some(0), "stderr {stderr:?}");
    let text = fs::read_to_string(&events).unwrap();
    assert!(parse_events(&text, ClockRate::GRBLHAL_SIM).is_ok());
    let t = tally(&text);
    assert_within_steps(t.net, FINAL_STEPS, 1, "events against the final position");
    assert!(t.spindle.iter().any(|line| line == "1 0 12000"));
    assert!(t.tools.iter().any(|line| line == "1"));
}

#[test]
#[ignore = "needs the LinuxCNC install in firmware/, run alone; criterion 8 (wall against simulated time)"]
fn live_c8_program_wall_time_is_within_ten_percent_of_simulated_time() {
    let _lock = PortLock::take();
    let sim = tally(&gunzip(&fixture("linuxcnc-3axis.events.txt.gz"))).last_tick as f64 / CLOCK_HZ;
    let _linuxcnc = Linuxcnc::start();
    assert!(wait_port(ini_port(), 30));
    let (_client, wall) = run_program(
        ini_port(),
        &fixture("grblhal-3axis.nc"),
        Duration::from_secs(180),
    );
    let wall = wall.as_secs_f64();
    assert!(
        (wall - sim).abs() <= 0.10 * sim,
        "wall {wall:.2} s against simulated {sim:.2} s"
    );
}

#[test]
#[ignore = "needs the LinuxCNC install in firmware/, run alone; criterion 7 (two runs of the same program)"]
fn live_c7_two_runs_have_the_same_steps_and_nearly_the_same_intervals() {
    let _lock = PortLock::take();
    let dir = scratch("live-c7");
    let mut tallies = Vec::new();
    for run in ["a", "b"] {
        let events = dir.join(format!("{run}.txt"));
        let out = run_within(
            ctl(
                &[],
                owned(&[
                    "--controller",
                    "linuxcnc",
                    "--gcode",
                    &s(&fixture("grblhal-3axis.nc")),
                    "--events",
                    &s(&events),
                ]),
            ),
            Duration::from_secs(600),
        );
        assert!(
            out.status.success(),
            "run {run}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        tallies.push(tally(&fs::read_to_string(&events).unwrap()));
    }
    let (a, b) = (&tallies[0], &tallies[1]);
    assert_eq!(a.count, b.count, "step counts per axis");
    assert_eq!(a.forward, b.forward, "forward steps per axis");
    assert_eq!(a.backward, b.backward, "backward steps per axis");
    // Not asserted (the spec does not ask for it): the number of intervals. LinuxCNC runs non-real-time here and its
    // servo-thread jitter moves steps of different axes in and out of the same base period, so the count of step
    // groups differs by a few (14 in 72 000 in the spike's two runs) while every axis has the same steps.
    // Intervals inside motion (under 0.1 s) are compared axis by axis: which axes share a step group differs
    // between runs (see above), so the gaps of the merged stream do not line up, those of one axis do.
    let mut pairs: Vec<(u64, u64)> = Vec::new();
    for axis in 0..3 {
        let gaps = |t: &Tally| -> Vec<u64> {
            t.axis_ticks[axis].windows(2).map(|w| w[1] - w[0]).collect()
        };
        pairs.extend(
            gaps(a)
                .into_iter()
                .zip(gaps(b))
                .filter(|(x, y)| *x < 1_600_000 && *y < 1_600_000),
        );
    }
    let far = pairs
        .iter()
        .filter(|(x, y)| x.abs_diff(*y) > 2 * TICKS_PER_SAMPLE)
        .count();
    assert!(
        far as f64 <= 0.001 * pairs.len() as f64,
        "{far} of {} intervals differ by more than 2 base periods",
        pairs.len()
    );
}

#[test]
#[ignore = "needs the LinuxCNC install in firmware/, run alone; criterion 12 (speaks linuxcncrsh, loopback only)"]
fn live_c12_printed_port_speaks_linuxcncrsh_on_loopback_only() {
    let _lock = PortLock::take();
    let dir = scratch("live-c12");
    let events = dir.join("out.txt");
    let mut ctl_process = Ctl::spawn(ctl(
        &[],
        owned(&[
            "--controller",
            "linuxcnc",
            "--gcode",
            &s(&fixture("grblhal-3axis.nc")),
            "--events",
            &s(&events),
        ]),
    ));
    let first = ctl_process.line();
    let port: u16 = first.rsplit(':').next().unwrap().parse().unwrap();
    assert!(first.starts_with("tcp 127.0.0.1:"), "{first:?}");
    let mut client = Rsh::connect(port);
    assert!(
        client
            .send("hello EMC machsim 1.0")
            .starts_with("HELLO ACK")
    );
    let ss = Command::new("ss").args(["-ltnH"]).output().unwrap();
    let text = String::from_utf8_lossy(&ss.stdout).to_string();
    let local: Vec<&str> = text
        .lines()
        .filter_map(|line| line.split_whitespace().nth(3))
        .filter(|addr| addr.ends_with(&format!(":{port}")))
        .collect();
    assert!(!local.is_empty(), "port {port} not listening: {text}");
    assert!(
        local
            .iter()
            .all(|addr| *addr == format!("127.0.0.1:{port}")),
        "not loopback only: {local:?}"
    );
    ctl_process.signal("-TERM");
    drop(ctl_process.finish(Duration::from_secs(120)));
}

#[test]
#[ignore = "needs the LinuxCNC install in firmware/, run alone; criterion 13 (SIGTERM and SIGINT leave nothing)"]
fn live_c13_sigterm_and_sigint_leave_no_linuxcnc_process() {
    for signal in ["-TERM", "-INT"] {
        let _lock = PortLock::take();
        let dir = scratch(&format!("live-c13-{}", &signal[1..]));
        let events = dir.join("out.txt");
        let mut ctl_process = Ctl::spawn(ctl(
            &[],
            owned(&[
                "--controller",
                "linuxcnc",
                "--gcode",
                &s(&fixture("grblhal-3axis.nc")),
                "--events",
                &s(&events),
            ]),
        ));
        assert!(ctl_process.line().starts_with("tcp 127.0.0.1:"));
        std::thread::sleep(Duration::from_secs(5));
        ctl_process.signal(signal);
        drop(ctl_process.finish(Duration::from_secs(60)));
        let left = wait_gone(live_processes, 15);
        assert!(left.is_empty(), "{signal}: left over {left:?}");
    }
}

#[test]
#[ignore = "needs the LinuxCNC install in firmware/, run alone; criterion 15 (MDI sender with 5 s pauses, idle rebasing)"]
fn live_c15_two_mdi_runs_with_pauses_have_the_same_steps() {
    let _lock = PortLock::take();
    let dir = scratch("live-c15");
    let mut tallies = Vec::new();
    for run in ["a", "b"] {
        let events = dir.join(format!("{run}.txt"));
        let mut ctl_process = Ctl::spawn(ctl(
            &[],
            owned(&["--controller", "linuxcnc", "--events", &s(&events)]),
        ));
        let port: u16 = ctl_process
            .line()
            .rsplit(':')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let mut client = Rsh::connect(port);
        assert!(
            client
                .send("hello EMC machsim 1.0")
                .starts_with("HELLO ACK")
        );
        client.send("set enable EMCTOO");
        // As in `run_program`: the e-stop is engaged at start, so MDI needs these two lines (the spec omits them).
        client.send("set estop off");
        client.send("set machine on");
        client.send("set mode mdi");
        client.send("set mdi G1 X1 F600");
        std::thread::sleep(Duration::from_secs(5));
        client.send("set mdi G1 X0 F600");
        std::thread::sleep(Duration::from_secs(5));
        ctl_process.signal("-INT");
        drop(ctl_process.finish(Duration::from_secs(120)));
        tallies.push(tally(&fs::read_to_string(&events).unwrap()));
    }
    let (a, b) = (&tallies[0], &tallies[1]);
    assert_eq!(a.count, b.count, "step counts per axis");
    assert_eq!(a.forward, b.forward);
    assert_eq!(a.backward, b.backward);
    assert!(a.count[0] > 0, "no steps from the MDI moves");
}
