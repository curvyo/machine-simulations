//! Black-box acceptance tests of spec kthx (`specs/kthx-test-harness-scenario-dump-faults/specification.md`), Part A,
//! criteria 1 to 13, for `machsim-ctl`. They start the binary and talk to it only through its command line, its stdout,
//! its stderr, its exit status, its TCP port, its control socket and the files it writes. Criteria that need the built
//! grblHAL Simulator are `#[ignore]` and named by criterion (`--run-ignored only`). Criterion 14 is in machsim-core.
//! Written from the specification, before the implementation was read.
//! Criterion 4 (rule file of `--machine`) and criterion 5 (rule file bytes) have no seam that shows the rule file from
//! outside the process; they are not covered here and are reported.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value,
    clippy::cast_precision_loss
)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::Value;

#[path = "../../tests/support/reap.rs"]
mod reap;

/// Hang guard for one wait. Nothing in these tests waits on wall-clock time for the simulator's own timing.
const WITHIN: Duration = Duration::from_secs(60);
/// Longer guard for a whole run of the spike program on the built simulator.
const LONG: Duration = Duration::from_secs(600);

macro_rules! argv {
    ($($arg:expr),* $(,)?) => {
        vec![$(String::from($arg)),*]
    };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Firmware {
    StandIn,
    Real,
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

fn scenario(name: &str) -> PathBuf {
    root().join("tests/fixtures/scenarios").join(name)
}

fn text(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

/// An empty directory below the target temporary directory, named for the test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tester-kthx-a-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// True while a process whose command line contains `marker` runs.
fn running(marker: &str) -> bool {
    Command::new("pgrep")
        .args(["-f", marker])
        .output()
        .unwrap()
        .status
        .success()
}

fn firmware_marker(firmware: Firmware) -> String {
    match firmware {
        Firmware::StandIn => text(&stand_in()),
        Firmware::Real => "grblHAL_sim".to_owned(),
    }
}

/// `machsim-ctl run --events <events>` with the stand-in (or the built simulator) and `rest` appended.
fn machine(events: &Path, firmware: Firmware, rest: Vec<String>) -> Vec<String> {
    let mut all = argv!["run", "--events", text(events)];
    if firmware == Firmware::StandIn {
        all.extend(argv!["--firmware", text(&stand_in())]);
    }
    all.extend(rest);
    all
}

/// One `machsim-ctl run` process. Its stdout and stderr are read by threads into channels.
struct Run {
    child: Child,
    lines: Receiver<String>,
    errors: Receiver<String>,
}

/// What a finished `machsim-ctl` printed and how it ended.
struct Exit {
    status: ExitStatus,
    stdout: Vec<String>,
    stderr: Vec<String>,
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

fn drain(receiver: &Receiver<String>) -> Vec<String> {
    let mut all = Vec::new();
    while let Ok(line) = receiver.recv_timeout(Duration::from_secs(5)) {
        all.push(line);
    }
    all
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

    /// The first stdout line: `tcp 127.0.0.1:<port>`.
    fn tcp_address(&self) -> SocketAddr {
        let line = self.line();
        let rest = line
            .strip_prefix("tcp ")
            .unwrap_or_else(|| panic!("not a tcp line: {line:?}"));
        let address: SocketAddr = rest
            .parse()
            .unwrap_or_else(|_| panic!("not an address: {line:?}"));
        assert_eq!(address.ip().to_string(), "127.0.0.1", "{line:?}");
        address
    }

    /// Sends SIGTERM (the run's normal end, which writes the end dump) and waits for the exit.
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

/// Runs `machsim-ctl` to its own exit (for the refusals, which exit before any firmware starts).
fn run_to_exit(arguments: &[String]) -> Exit {
    Run::spawn(arguments).wait()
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

/// A TCP client of the sender side: one line in, the replies out.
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

    fn send(&mut self, bytes: &str) {
        self.writer.write_all(bytes.as_bytes()).unwrap();
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        let count = self.reader.read_line(&mut line).unwrap();
        assert!(count > 0, "the connection closed");
        line.trim_end_matches(['\r', '\n']).to_owned()
    }

    /// Sends one line and returns every line up to and including its `ok` or `error:<n>` reply.
    fn command(&mut self, line: &str) -> Vec<String> {
        self.send(&format!("{line}\n"));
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

fn setting_lines(reply: &[String]) -> Vec<String> {
    reply
        .iter()
        .filter(|line| line.starts_with('$'))
        .cloned()
        .collect()
}

fn read_json(path: &Path) -> Value {
    let text =
        fs::read_to_string(path).unwrap_or_else(|e| panic!("{} missing: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("not JSON: {e}\n{text}"))
}

/// `machsim-ctl dump --control <control>`: exactly one line of JSON on stdout and exit 0.
fn dump_request(control: &Path) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(argv!["dump", "--control", text(control)])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout.lines().count(), 1, "one JSON line: {stdout:?}");
    serde_json::from_str(stdout.trim_end()).unwrap()
}

fn spike_lines() -> Vec<String> {
    fs::read_to_string(root().join("tests/fixtures/grblhal-3axis.nc"))
        .unwrap()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

fn busy_loops(count: usize) -> Vec<Child> {
    (0..count)
        .map(|_| {
            Command::new("sh")
                .args(["-c", "while :; do :; done"])
                .spawn()
                .unwrap()
        })
        .collect()
}

/// Copies a directory tree (the configuration files of a test).
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Runs the spike program on the built simulator as in criterion 8 and returns the dump's bytes.
fn spike_dump(name: &str, extra: Vec<String>) -> (PathBuf, Vec<u8>) {
    let dir = scratch(name);
    let events = dir.join("events.txt");
    let dump = dir.join("dump.json");
    let mut rest = argv![
        "--scenario",
        "tests/fixtures/scenarios/settings.toml",
        "--gcode",
        "tests/fixtures/grblhal-3axis.nc",
        "--speed",
        "0",
        "--dump",
        text(&dump),
        "--tcp",
        "49713"
    ];
    rest.extend(extra);
    let exit = Run::spawn(&machine(&events, Firmware::Real, rest)).wait();
    assert!(exit.status.success(), "{:?} {:?}", exit.status, exit.stderr);
    let bytes = fs::read(&dump).unwrap();
    (dir, bytes)
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 1

#[test]
fn c01_settings_are_answered_before_the_port_is_printed_and_read_back_by_dollar_dollar() {
    let dir = scratch("c01");
    let events = dir.join("events.txt");
    let dump = dir.join("dump.json");
    let control = dir.join("c.sock");
    let run = Run::spawn(&machine(
        &events,
        Firmware::StandIn,
        argv![
            "--scenario",
            text(&scenario("settings.toml")),
            "--dump",
            text(&dump),
            "--control",
            text(&control),
            "--tcp",
            "0"
        ],
    ));
    let address = run.tcp_address();
    assert_eq!(run.line(), format!("control {}", text(&control)));

    let mut client = Client::connect(address);
    let reply = client.command("$$");
    assert_eq!(
        reply.iter().filter(|line| *line == "ok").count(),
        1,
        "the first reply to a client is the `$$` list, no setting reply before it: {reply:?}"
    );
    let settings = setting_lines(&reply);
    for wanted in ["$110=5000.000", "$111=4000.000", "$112=3000.000"] {
        assert!(
            settings.iter().any(|line| line == wanted),
            "{wanted} missing from {settings:?}"
        );
    }
    drop(client);

    let exit = run.stop();
    assert!(exit.status.success(), "{:?} {:?}", exit.status, exit.stderr);
    let json = read_json(&dump);
    assert_eq!(json["reason"], "end");
    assert_eq!(json["firmware"]["settings"]["values"]["110"], "5000.000");
}

// ---------------------------------------------------------------------------------------------------------------
// Criterion 2: one fixture per case, line and column written by hand. Column convention: the start of the offending
// key, value or array element (a string element counts its opening quote).

#[test]
fn c02_each_bad_scenario_is_refused_with_one_location_line_before_any_firmware_starts() {
    // (file, line, column, a word the message names)
    let cases = [
        ("bad-unknown-key.toml", 4, 1, "volume"),
        ("bad-format-version.toml", 1, 18, "format_version"),
        ("bad-setting-no-equals.toml", 3, 26, "$5"),
        ("bad-setting-duplicate.toml", 3, 39, "$110"),
        ("bad-setting-form.toml", 3, 13, "G0 X1"),
        ("bad-job-missing.toml", 3, 7, "no-such-job"),
        ("bad-job-type.toml", 3, 7, "job"),
    ];
    let mut failures = Vec::new();
    for (file, line, column, word) in cases {
        let dir = scratch(&format!("c02-{file}"));
        let events = dir.join("events.txt");
        let exit = run_to_exit(&machine(
            &events,
            Firmware::StandIn,
            argv!["--scenario", text(&scenario(file)), "--tcp", "0"],
        ));
        match location_check(&exit, file, line, column) {
            Ok(message) if message.contains(word) => {}
            Ok(message) => {
                failures.push(format!("{file}: message {message:?} does not name {word}"));
            }
            Err(why) => failures.push(format!("{file}: {why}")),
        }
        if running(&firmware_marker(Firmware::StandIn)) {
            failures.push(format!("{file}: a simulator was started"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

// ---------------------------------------------------------------------------------------------------------------
// Criterion 3

#[test]
fn c03_a_setting_the_firmware_rejects_stops_the_start_with_the_line_setting_and_reply() {
    let dir = scratch("c03");
    let events = dir.join("events.txt");
    let run = Run::spawn(&machine(
        &events,
        Firmware::StandIn,
        argv![
            "--scenario",
            text(&scenario("bad-setting-9999.toml")),
            "--tcp",
            "0"
        ],
    ));
    // Stdout must not have announced a port: the start was stopped.
    let exit = run.wait();
    assert!(!exit.status.success(), "{:?}", exit.status);
    assert!(exit.stdout.is_empty(), "no tcp line: {:?}", exit.stdout);
    assert_eq!(exit.stderr.len(), 1, "one line: {:?}", exit.stderr);
    let line = &exit.stderr[0];
    assert!(line.contains("bad-setting-9999.toml:3:26: "), "{line}");
    assert!(line.contains("$9999=1"), "{line}");
    assert!(line.contains("error:3"), "{line}");
    assert!(
        !running(&firmware_marker(Firmware::StandIn)),
        "no simulator process remains"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Criterion 4 (the `--setup` part; the rule-file part has no seam, see the module doc)

#[test]
fn c04_setup_lines_are_sent_after_the_scenario_settings_and_win() {
    let dir = scratch("c04");
    let events = dir.join("events.txt");
    let run = Run::spawn(&machine(
        &events,
        Firmware::StandIn,
        argv![
            "--scenario",
            text(&scenario("settings.toml")),
            "--setup",
            "$110=4000",
            "--tcp",
            "0"
        ],
    ));
    let address = run.tcp_address();
    let mut client = Client::connect(address);
    let settings = setting_lines(&client.command("$$"));
    assert!(
        settings.iter().any(|l| l == "$110=4000.000"),
        "{settings:?}"
    );
    assert!(
        settings.iter().any(|l| l == "$111=4000.000"),
        "{settings:?}"
    );
    assert!(
        settings.iter().any(|l| l == "$112=3000.000"),
        "{settings:?}"
    );
    drop(client);
    assert!(run.stop().status.success());
}

// ---------------------------------------------------------------------------------------------------------------
// Criterion 6: a job with start_tool = 2 and the anchor front-left. The job is a copy of probe-demo in a scratch
// configuration directory, changed in those two keys.

#[test]
fn c06_a_job_with_start_tool_2_and_front_left_anchor_runs_m61_and_its_g10_line() {
    let dir = scratch("c06");
    let config = dir.join("config");
    copy_tree(&root().join("config"), &config);
    let job_path = config.join("jobs/probe-demo.toml");
    let original = fs::read_to_string(&job_path).unwrap();
    let changed = original
        .replace("start_tool = 1", "start_tool = 2")
        .replace("anchor = \"machine\"", "anchor = \"front-left\"");
    assert_ne!(original, changed, "the job file has both keys");
    fs::write(&job_path, changed).unwrap();

    let scenario_file = dir.join("job.toml");
    fs::write(
        &scenario_file,
        "format_version = 1\njob = \"probe-demo\"\nsettings = [\"$110=5000\", \"$111=4000\", \"$112=3000\"]\n",
    )
    .unwrap();
    let events = dir.join("events.txt");
    let run = Run::spawn(&machine(
        &events,
        Firmware::StandIn,
        argv![
            "--config",
            text(&config),
            "--scenario",
            text(&scenario_file),
            "--tcp",
            "0"
        ],
    ));
    let mut client = Client::connect(run.tcp_address());
    let parser = client.command("$G");
    let report = parser
        .iter()
        .find(|line| line.starts_with("[GC:"))
        .unwrap_or_else(|| panic!("no parser report in {parser:?}"));
    assert!(report.contains(" T2 "), "the tool is T2: {report}");
    let offsets = client.command("$#");
    let g54 = offsets
        .iter()
        .find(|line| line.starts_with("[G54:"))
        .unwrap_or_else(|| panic!("no G54 in {offsets:?}"));
    assert_ne!(
        g54, "[G54:0.000,0.000,0.000]",
        "front-left moves the work zero"
    );
    drop(client);
    assert!(run.stop().status.success());
}

// ---------------------------------------------------------------------------------------------------------------
// Criterion 7

#[test]
fn c07_scenario_dump_and_control_are_refused_with_one_line_naming_flag_and_controller() {
    let dir = scratch("c07");
    let events = dir.join("events.txt");
    let gcode = text(&root().join("tests/fixtures/grblhal-3axis.nc"));
    let flags = |flag: &str| -> Vec<String> {
        match flag {
            "--scenario" => argv!["--scenario", text(&scenario("settings.toml"))],
            "--dump" => argv!["--dump", text(&dir.join("d.json"))],
            _ => argv!["--control", text(&dir.join("c.sock"))],
        }
    };
    let cases = [("fluidnc", "0"), ("linuxcnc", "1"), ("g2core", "0")];
    for (controller, speed) in cases {
        for flag in ["--scenario", "--dump", "--control"] {
            let mut arguments = argv![
                "run",
                "--controller",
                controller,
                "--events",
                text(&events),
                "--speed",
                speed
            ];
            if controller == "g2core" {
                arguments.extend(argv!["--gcode", gcode.clone()]);
            }
            arguments.extend(flags(flag));
            let exit = run_to_exit(&arguments);
            assert!(!exit.status.success(), "{controller} {flag}");
            assert!(
                exit.stdout.is_empty(),
                "{controller} {flag}: {:?}",
                exit.stdout
            );
            assert_eq!(
                exit.stderr.len(),
                1,
                "{controller} {flag}: {:?}",
                exit.stderr
            );
            assert!(
                exit.stderr[0].contains(flag) && exit.stderr[0].contains(controller),
                "{controller} {flag}: {:?}",
                exit.stderr[0]
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Criterion 8 (built simulator): byte for byte against the recorded dump.

#[test]
#[ignore = "live: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c08_the_end_dump_of_the_spike_equals_the_recorded_fixture_byte_for_byte() {
    let (_dir, bytes) = spike_dump("c08", argv!["--controller", "grblhal"]);
    let want = fs::read(root().join("tests/fixtures/dump-3axis.json")).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&bytes),
        String::from_utf8_lossy(&want)
    );
    assert!(bytes == want, "bytes differ");
}

// ---------------------------------------------------------------------------------------------------------------
// Criterion 9 (built simulator): steps, position and time of the dump against the rebased event file, computed here
// from the event lines (`<tick> S <step bits> <direction bits>`; direction bit set = negative; 250 steps per mm).

#[test]
#[ignore = "live: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c09_steps_position_and_time_of_the_dump_equal_the_rebased_event_file() {
    let rebased_path = scratch("c09-rebased").join("rebased.txt");
    let (dir, _bytes) = spike_dump("c09", argv!["--rebased", text(&rebased_path)]);
    let rebased = fs::read_to_string(&rebased_path).unwrap();
    let mut steps = [0i64; 3];
    let mut last_tick = 0u64;
    for line in rebased.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 2 {
            continue;
        }
        let tick: u64 = fields[0].parse().unwrap();
        if fields.len() == 4 && fields[1] == "S" {
            // The dump's `time_ns` is the time of the last step, not of the last event (plan.md Deviations, ADR note
            // 2026-12-14): the tap stamps the spindle, coolant and tool events of a program's end with the clock of the
            // thread that raises them, which differs between runs, so "the last event" would break criterion 11.
            last_tick = tick;
            let bits: u32 = fields[2].parse().unwrap();
            let direction: u32 = fields[3].parse().unwrap();
            for (axis, count) in steps.iter_mut().enumerate() {
                if bits >> axis & 1 == 1 {
                    *count += if direction >> axis & 1 == 1 { -1 } else { 1 };
                }
            }
        }
    }
    let dump = read_json(&dir.join("dump.json"));
    assert_eq!(dump["steps"]["x"], steps[0]);
    assert_eq!(dump["steps"]["y"], steps[1]);
    assert_eq!(dump["steps"]["z"], steps[2]);
    for (key, count) in ["x", "y", "z"].iter().zip(steps) {
        let position = dump["position"][key].as_f64().unwrap();
        assert!(
            (position - count as f64 / 250.0).abs() <= 0.0005,
            "{key}: {position} vs {count} steps"
        );
    }
    // 16 MHz ticks, nanoseconds of the run clock, rounded down; one nanosecond of slack for the rounding.
    let want_ns = last_tick * 1000 / 16;
    let time_ns = dump["time_ns"].as_u64().unwrap();
    assert!(
        time_ns.abs_diff(want_ns) <= 1,
        "time_ns {time_ns} vs last step {want_ns}"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Criterion 10: a request in the middle of a run. The sender's bytes must equal those of a run without the request.

struct Streamed {
    transcript: Vec<String>,
    requested: Option<Value>,
    end: Value,
}

fn stream(
    name: &str,
    firmware: Firmware,
    program: &[String],
    dump_after: Option<usize>,
    speed: &str,
) -> Streamed {
    let dir = scratch(name);
    let events = dir.join("events.txt");
    let dump = dir.join("dump.json");
    let control = dir.join("c.sock");
    let rest = argv![
        "--scenario",
        text(&scenario("settings.toml")),
        "--dump",
        text(&dump),
        "--control",
        text(&control),
        "--tcp",
        "0",
        "--speed",
        speed
    ];
    let run = Run::spawn(&machine(&events, firmware, rest));
    let address = run.tcp_address();
    assert_eq!(run.line(), format!("control {}", text(&control)));
    let mut client = Client::connect(address);
    let mut transcript = Vec::new();
    let mut requested = None;
    for (index, line) in program.iter().enumerate() {
        let reply = client.command(line);
        assert_eq!(
            reply.last().map(String::as_str),
            Some("ok"),
            "{line:?}: {reply:?}"
        );
        if line.ends_with("M6") {
            // The tool change waits for cycle start: the sender answers it with `~`, as in the recorded sender.
            client.send("~");
        }
        transcript.extend(reply);
        if dump_after == Some(index) {
            requested = Some(dump_request(&control));
        }
    }
    drop(client);
    let exit = run.stop();
    assert!(exit.status.success(), "{:?} {:?}", exit.status, exit.stderr);
    Streamed {
        transcript,
        requested,
        end: read_json(&dump),
    }
}

#[test]
fn c10_a_dump_request_mid_run_leaves_the_sender_bytes_unchanged_and_marks_settings_stale_in_run() {
    let program = argv!["G1 X10 F60 (run 5)", "G1 X0 F600"];
    let with = stream("c10-with", Firmware::StandIn, &program, Some(0), "1");
    let without = stream("c10-without", Firmware::StandIn, &program, None, "1");
    let requested = with.requested.expect("the request was sent");
    assert_eq!(requested["reason"], "request");
    assert_eq!(
        with.transcript, without.transcript,
        "the sender's bytes do not change"
    );
    assert!(
        requested["firmware"]["status"]["state"]
            .as_str()
            .unwrap()
            .starts_with("Run"),
        "the state was Run: {}",
        requested["firmware"]["status"]["state"]
    );
    assert_eq!(requested["firmware"]["settings"]["stale"], true);
    assert!(
        requested["firmware"]["settings"]["read_at_ns"]
            .as_u64()
            .is_some()
    );
    assert_eq!(without.end["reason"], "end");
}

#[test]
#[ignore = "live: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c10_real_the_spike_streamed_with_a_request_sends_the_same_bytes_as_without() {
    let program = spike_lines();
    let with = stream("c10-real-with", Firmware::Real, &program, Some(19), "1");
    let without = stream("c10-real-without", Firmware::Real, &program, None, "1");
    let requested = with.requested.expect("the request was sent");
    assert_eq!(requested["reason"], "request");
    // The firmware sends its optional status fields (`H:`, `WCO:`, `Ov:`, `A:`) in turns, counted in reports; the dump's own
    // status request is one more report, so a status line the sender asked for itself later can hold other optional fields
    // (plan.md Deviations, ADR note 2026-12-14). Status lines are compared up to `|FS:`, everything else byte for byte.
    let plain = |transcript: &[String]| -> Vec<String> {
        transcript
            .iter()
            .map(|line| match line.split_once("|FS:") {
                Some((head, _)) if line.starts_with('<') => head.to_owned(),
                _ => line.clone(),
            })
            .collect()
    };
    assert_eq!(plain(&with.transcript), plain(&without.transcript));
    if requested["firmware"]["status"]["state"]
        .as_str()
        .unwrap()
        .starts_with("Run")
    {
        assert_eq!(requested["firmware"]["settings"]["stale"], true);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Criterion 11 (built simulator): two dumps of criterion 8, one under seven busy loops, byte-identical.

#[test]
#[ignore = "live: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c11_two_runs_one_under_seven_busy_loops_write_byte_identical_dumps() {
    let (_quiet_dir, quiet) = spike_dump("c11-quiet", argv!["--controller", "grblhal"]);
    let mut loops = busy_loops(7);
    let (_loaded_dir, loaded) = spike_dump("c11-loaded", argv!["--controller", "grblhal"]);
    for child in &mut loops {
        drop(child.kill());
        drop(child.wait());
    }
    assert!(quiet == loaded, "the two dumps differ");
}

// ---------------------------------------------------------------------------------------------------------------
// Criterion 12 (built simulator): probe without contact.

#[test]
#[ignore = "live: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c12_a_probe_without_contact_writes_one_alarm_5_at_the_same_time_in_two_runs() {
    let mut times = Vec::new();
    for round in ["a", "b"] {
        let dir = scratch(&format!("c12-{round}"));
        let events = dir.join("events.txt");
        let dump = dir.join("dump.json");
        let rest = argv![
            "--gcode",
            text(&root().join("tests/fixtures/probe.nc")),
            "--speed",
            "0",
            "--dump",
            text(&dump)
        ];
        let _exit = Run::spawn(&machine(&events, Firmware::Real, rest)).wait();
        let alarm_lines: Vec<String> = fs::read_to_string(&events)
            .unwrap()
            .lines()
            .filter(|line| line.split_whitespace().nth(1) == Some("A"))
            .map(str::to_owned)
            .collect();
        assert_eq!(alarm_lines.len(), 1, "one A line: {alarm_lines:?}");
        assert_eq!(alarm_lines[0].split_whitespace().nth(2), Some("5"));
        let json = read_json(&dump);
        let alarms = json["alarms"].as_array().unwrap();
        assert_eq!(alarms.len(), 1, "{alarms:?}");
        assert_eq!(alarms[0]["code"], 5);
        assert!(
            json["firmware"]["status"]["state"]
                .as_str()
                .unwrap()
                .starts_with("Alarm"),
            "{}",
            json["firmware"]["status"]["state"]
        );
        times.push(alarms[0]["time_ns"].as_u64().unwrap());
    }
    assert_eq!(times[0], times[1], "the same alarm time in two runs");
}

// ---------------------------------------------------------------------------------------------------------------
// Criterion 13: the control socket.

#[test]
fn c13_the_control_socket_is_mode_0600_refuses_an_existing_path_and_is_removed_at_exit() {
    let dir = scratch("c13");
    let events = dir.join("events.txt");
    let control = dir.join("c.sock");
    let run = Run::spawn(&machine(
        &events,
        Firmware::StandIn,
        argv!["--control", text(&control), "--tcp", "0"],
    ));
    let _tcp = run.tcp_address();
    assert_eq!(run.line(), format!("control {}", text(&control)));
    let meta = fs::metadata(&control).unwrap();
    assert!(meta.file_type().is_socket(), "a socket");
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    assert!(run.stop().status.success());
    assert!(!control.exists(), "the path is gone after the run");

    // An existing path is refused before the firmware starts.
    let existing = dir.join("existing.sock");
    fs::write(&existing, b"not a socket").unwrap();
    let exit = run_to_exit(&machine(
        &dir.join("events2.txt"),
        Firmware::StandIn,
        argv!["--control", text(&existing), "--tcp", "0"],
    ));
    assert!(!exit.status.success(), "{:?}", exit.status);
    assert!(
        exit.stdout
            .iter()
            .all(|line| !line.starts_with("tcp ") && !line.starts_with("control ")),
        "{:?}",
        exit.stdout
    );
    assert_eq!(exit.stderr.len(), 1, "{:?}", exit.stderr);
    assert!(
        exit.stderr[0].contains("existing.sock"),
        "{:?}",
        exit.stderr[0]
    );
    assert!(existing.exists(), "the existing file is not removed");
    assert!(!running(&firmware_marker(Firmware::StandIn)));

    // A dump request without a run.
    let missing = dir.join("missing.sock");
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(argv!["dump", "--control", text(&missing)])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
    assert!(stderr.contains("missing.sock"), "{stderr:?}");
}
