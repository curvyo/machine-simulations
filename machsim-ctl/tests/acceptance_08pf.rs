//! Black-box acceptance tests of spec 08pf (`specs/08pf-fluidnc-controller/specification.md`) for FluidNC as a controller.
//! They start `scripts/build_fluidnc.sh`, `machsim-ctl run --controller fluidnc` and the firmware as processes and talk
//! to them only through their command line, stdout, stderr, exit status, TCP and pty ports, event files and processes.
//! Gate tests (no `#[ignore]`) run against `tests/stand-in/fluidnc_stand_in.py` or the recorded fixtures. The `#[ignore]`
//! tests need the real FluidNC built by `scripts/build_fluidnc.sh`; run them alone with `--run-ignored only`.
//! Criterion numbers in the names refer to the specification. Written before the implementation was read.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_lossless,
    clippy::similar_names,
    clippy::needless_pass_by_value
)]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[path = "../../tests/support/reap.rs"]
mod reap;

const TICKS_PER_SECOND: u64 = 16_000_000;
const STEPS_PER_MM: i64 = 250;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures").join(name)
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/fluidnc_stand_in.py")
}

fn real_program() -> PathBuf {
    root().join("firmware/fluidnc/.pio/build/linux_x86_64/program")
}

fn s(path: &Path) -> String {
    path.display().to_string()
}

fn argv(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

/// An empty directory below the target directory, named for the test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("acc-08pf-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn gunzip(path: &Path) -> String {
    let mut text = String::new();
    flate2::read::GzDecoder::new(fs::File::open(path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// Whether a process with this pid exists and is not a zombie.
fn alive(pid: u32) -> bool {
    match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => {
            let state = stat
                .rsplit(')')
                .next()
                .unwrap_or("")
                .trim_start()
                .chars()
                .next();
            matches!(state, Some(c) if c != 'Z')
        }
        Err(_) => false,
    }
}

/// Waits up to `secs` for all of `pids` to be gone; returns the ones still running.
fn wait_dead(pids: &[u32], secs: u64) -> Vec<u32> {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let left: Vec<u32> = pids.iter().copied().filter(|pid| alive(*pid)).collect();
        if left.is_empty() || Instant::now() >= end {
            return left;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn signal(pid: u32, sig: &str) {
    let status = Command::new("kill")
        .args([sig, &pid.to_string()])
        .status()
        .unwrap();
    assert!(status.success(), "kill {sig} {pid}");
}

/// The running `machsim-ctl run`, with its stdout and stderr pipes.
struct Ctl {
    child: Child,
    out: BufReader<ChildStdout>,
    err: Option<ChildStderr>,
}

impl Ctl {
    fn spawn(args: &[String]) -> Ctl {
        let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
            .arg("run")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let err = child.stderr.take();
        Ctl { child, out, err }
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        line.trim_end_matches(['\r', '\n']).to_owned()
    }

    /// The first stdout line: `tcp 127.0.0.1:<port>`. Returns the port.
    fn tcp_port(&mut self) -> u16 {
        let line = self.line();
        let rest = line
            .strip_prefix("tcp ")
            .unwrap_or_else(|| panic!("first stdout line is not a tcp line: {line:?}"));
        let address: SocketAddr = rest
            .parse()
            .unwrap_or_else(|_| panic!("not an address: {line:?}"));
        assert_eq!(address.ip().to_string(), "127.0.0.1", "{line:?}");
        address.port()
    }

    /// Waits for the process to exit; kills it and fails after `secs`.
    fn exit_within(&mut self, secs: u64) -> ExitStatus {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            if Instant::now() >= end {
                reap::kill_all(&reap::descendants(self.child.id()));
                reap::kill_tree(&mut self.child);
                panic!("machsim-ctl still running after {secs} s");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Stderr of the exited process, without the trailing empty lines.
    fn stderr_lines(&mut self) -> Vec<String> {
        let mut text = String::new();
        if let Some(err) = self.err.as_mut() {
            err.read_to_string(&mut text).unwrap();
        }
        text.lines()
            .filter(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for Ctl {
    fn drop(&mut self) {
        reap::kill_tree(&mut self.child);
    }
}

/// A Grbl 1.1 sender over TCP: one line, one reply up to `ok` or `error:`.
struct Telnet {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

impl Telnet {
    fn connect(port: u16) -> Telnet {
        let end = Instant::now() + Duration::from_secs(10);
        let stream = loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(stream) => break stream,
                Err(error) => {
                    assert!(
                        Instant::now() < end,
                        "no connection on 127.0.0.1:{port}: {error}"
                    );
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        };
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let writer = stream.try_clone().unwrap();
        Telnet {
            reader: BufReader::new(stream),
            writer,
        }
    }

    fn read_line(&mut self) -> String {
        let mut line = String::new();
        let count = self
            .reader
            .read_line(&mut line)
            .expect("no reply within 10 s");
        assert!(count > 0, "connection closed by machsim-ctl");
        line.trim_end_matches(['\r', '\n']).to_owned()
    }

    /// Sends `line` and returns every reply line up to and including the `ok` or `error:` line.
    fn command(&mut self, line: &str) -> Vec<String> {
        self.writer
            .write_all(format!("{line}\n").as_bytes())
            .unwrap();
        let mut reply = Vec::new();
        loop {
            let next = self.read_line();
            let done = next == "ok" || next.starts_with("error:") || next.starts_with("ALARM:");
            reply.push(next);
            if done {
                return reply;
            }
        }
    }

    /// The real-time status request `?` and its `<...>` reply.
    fn status(&mut self) -> String {
        self.writer.write_all(b"?").unwrap();
        loop {
            let next = self.read_line();
            if next.starts_with('<') {
                return next;
            }
        }
    }
}

/// A `?` reply at X1 Y0 Z0 (FluidNC appends its own `|FS:` field; only the position is compared).
fn is_at_1_0_0(status: &str) -> bool {
    status.starts_with("<Idle|MPos:1.000,0.000,0.000|") || status == "<Idle|MPos:1.000,0.000,0.000>"
}

/// Local addresses of the TCP listeners of `pid` (`ss -ltnp`).
fn listen_addresses_of(pid: u32) -> Vec<String> {
    let out = Command::new("ss").args(["-ltnpH"]).output().unwrap();
    let needle = format!("pid={pid},");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| line.contains(&needle))
        .filter_map(|line| line.split_whitespace().nth(3).map(str::to_owned))
        .collect()
}

/// Listeners of any process on `port`, as local addresses.
fn listen_addresses_on(port: u16) -> Vec<String> {
    let out = Command::new("ss").args(["-ltnH"]).output().unwrap();
    let suffix = format!(":{port}");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.split_whitespace().nth(3).map(str::to_owned))
        .filter(|address| address.ends_with(&suffix))
        .collect()
}

/// One line of an event file: `<tick> <kind> <fields...>`.
struct Event<'a> {
    tick: u64,
    kind: &'a str,
    fields: Vec<&'a str>,
}

fn events_of(text: &str) -> Vec<Event<'_>> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut words = line.split_whitespace();
            let tick = words.next().unwrap().parse().unwrap();
            let kind = words.next().unwrap_or("");
            Event {
                tick,
                kind,
                fields: words.collect(),
            }
        })
        .collect()
}

/// Step totals and positions of a run, from its `S` lines (bit 0 X, bit 1 Y, bit 2 Z; a set direction bit is minus).
#[derive(Debug, Default)]
struct Tally {
    unsigned: [i64; 3],
    signed: [i64; 3],
    min: [i64; 3],
    max: [i64; 3],
}

fn tally(text: &str) -> Tally {
    let mut t = Tally::default();
    for event in events_of(text) {
        if event.kind != "S" {
            continue;
        }
        let step: u32 = event.fields[0].parse().unwrap();
        let dir: u32 = event.fields[1].parse().unwrap();
        for axis in 0..3 {
            if step & (1 << axis) != 0 {
                t.unsigned[axis] += 1;
                t.signed[axis] += if dir & (1 << axis) != 0 { -1 } else { 1 };
                t.min[axis] = t.min[axis].min(t.signed[axis]);
                t.max[axis] = t.max[axis].max(t.signed[axis]);
            }
        }
    }
    t
}

fn ticks_are_monotone_from_zero(text: &str) -> bool {
    let ticks: Vec<u64> = events_of(text).iter().map(|e| e.tick).collect();
    ticks.first() == Some(&0) && ticks.windows(2).all(|pair| pair[0] <= pair[1])
}

/// The largest difference between two consecutive step events, in ticks.
fn largest_step_gap(text: &str) -> u64 {
    let ticks: Vec<u64> = events_of(text)
        .iter()
        .filter(|e| e.kind == "S")
        .map(|e| e.tick)
        .collect();
    ticks
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .max()
        .unwrap_or(0)
}

fn args_for(events: &Path, firmware: Option<&Path>, extra: &[&str]) -> Vec<String> {
    let mut args = argv(&["--controller", "fluidnc", "--events", &s(events)]);
    if let Some(firmware) = firmware {
        args.extend(argv(&["--firmware", &s(firmware)]));
    }
    args.extend(argv(extra));
    args
}

/// A run of the 3-axis program without G81 against the stand-in, to the end; returns (events text, exit status).
fn stand_in_program_run(name: &str) -> (String, ExitStatus) {
    let dir = scratch(name);
    let events = dir.join("out.txt");
    let gcode = s(&fixture("fluidnc-3axis.nc"));
    let mut ctl = Ctl::spawn(&args_for(&events, Some(&stand_in()), &["--gcode", &gcode]));
    ctl.tcp_port();
    let status = ctl.exit_within(120);
    (fs::read_to_string(&events).unwrap_or_default(), status)
}

/// Starts a run with `--tcp 0`, sends `lines` with a pause after each reply, stops it with SIGINT and returns the
/// event file. The sender stays connected until the stop.
fn sent_run(name: &str, firmware: Option<&Path>, lines: &[(&str, u64)]) -> String {
    let dir = scratch(name);
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&args_for(&events, firmware, &["--tcp", "0"]));
    let port = ctl.tcp_port();
    let mut client = Telnet::connect(port);
    for (line, pause_ms) in lines {
        let reply = client.command(line);
        assert_eq!(
            reply.last().map(String::as_str),
            Some("ok"),
            "{line:?} got {reply:?}"
        );
        std::thread::sleep(Duration::from_millis(*pause_ms));
    }
    signal(ctl.pid(), "-INT");
    let status = ctl.exit_within(30);
    assert!(status.success(), "SIGINT after a clean run: {status:?}");
    drop(client);
    fs::read_to_string(&events).unwrap()
}

/// The spindle and coolant lines of a run (`M`, `C`) and the tool lines (`T`).
type Fields = Vec<Vec<String>>;

fn non_step_kinds(text: &str) -> (Fields, Fields, Fields) {
    let collect = |kind: &str| -> Fields {
        events_of(text)
            .iter()
            .filter(|e| e.kind == kind)
            .map(|e| e.fields.iter().map(|f| (*f).to_owned()).collect())
            .collect()
    };
    (collect("M"), collect("C"), collect("T"))
}

// ---------------------------------------------------------------------------------------------------------------------
// Criteria 1 and 2: build script and patch files
// ---------------------------------------------------------------------------------------------------------------------

fn bash() -> PathBuf {
    let usr = PathBuf::from("/usr/bin/bash");
    if usr.exists() {
        usr
    } else {
        PathBuf::from("/bin/bash")
    }
}

fn build_script() -> PathBuf {
    root().join("scripts/build_fluidnc.sh")
}

#[test]
#[ignore = "real FluidNC build: criterion 1/2, needs scripts/build_fluidnc.sh (criterion 15: no gate test needs FluidNC)"]
fn c1_second_build_run_changes_nothing_and_takes_under_ten_seconds() {
    let program = real_program();
    let before = fs::metadata(&program).unwrap().modified().unwrap();
    let started = Instant::now();
    let out = Command::new(bash()).arg(build_script()).output().unwrap();
    let took = started.elapsed();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "exit {:?}: {text}", out.status.code());
    assert!(took < Duration::from_secs(10), "second run took {took:?}");
    assert!(
        text.contains("linux_x86_64/program"),
        "program path not printed: {text}"
    );
    let after = fs::metadata(&program).unwrap().modified().unwrap();
    assert_eq!(before, after, "the second run rebuilt the program");
}

#[test]
#[ignore = "real FluidNC build: criterion 1/2, needs scripts/build_fluidnc.sh (criterion 15: no gate test needs FluidNC)"]
fn c1_touching_a_patch_without_changing_it_does_not_rebuild() {
    let patch = root().join("firmware-patches/fluidnc-tap-engine.patch");
    let status = Command::new("touch").arg(&patch).status().unwrap();
    assert!(status.success());
    let before = fs::metadata(real_program()).unwrap().modified().unwrap();
    let started = Instant::now();
    let out = Command::new(bash()).arg(build_script()).output().unwrap();
    let took = started.elapsed();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        took < Duration::from_secs(10),
        "a touch rebuilt FluidNC: {took:?}"
    );
    let after = fs::metadata(real_program()).unwrap().modified().unwrap();
    assert_eq!(before, after, "a touched patch rebuilt the program");
}

#[test]
fn c1_missing_tool_exits_non_zero_with_one_line_naming_it() {
    let empty = scratch("c1-missing-tool");
    let out = Command::new(bash())
        .arg(build_script())
        .env_clear()
        .env("PATH", s(&empty))
        .output()
        .unwrap();
    assert!(!out.status.success(), "build ran without its tools");
    let lines: Vec<String> = String::from_utf8_lossy(&out.stderr)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect();
    assert_eq!(lines.len(), 1, "stderr is not one line: {lines:?}");
}

#[test]
#[ignore = "real FluidNC build: criterion 1/2, needs scripts/build_fluidnc.sh (criterion 15: no gate test needs FluidNC)"]
fn c2_firmware_patches_are_the_five_files_and_each_applies_to_the_checkout() {
    let mut names: Vec<String> = fs::read_dir(root().join("firmware-patches"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("fluidnc-"))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "fluidnc-glibc-b10000000.patch",
            "fluidnc-tap-engine.patch",
            "fluidnc-tap-pins.patch",
            "fluidnc-telnet-loopback.patch",
            "fluidnc-telnet-replies.patch",
        ]
    );
    let checkout = root().join("firmware/fluidnc");
    for name in &names {
        let patch = root().join("firmware-patches").join(name);
        let forward = Command::new("git")
            .current_dir(&checkout)
            .args(["apply", "--check"])
            .arg(&patch)
            .status()
            .unwrap();
        let reverse = Command::new("git")
            .current_dir(&checkout)
            .args(["apply", "--check", "--reverse"])
            .arg(&patch)
            .status()
            .unwrap();
        assert!(
            forward.success() || reverse.success(),
            "{name} applies neither forward nor in reverse to the checkout"
        );
    }
}

#[test]
#[ignore = "real FluidNC checkout: criterion 2 and 1 (a changed patch is applied again)"]
fn c2_a_patch_that_does_not_apply_stops_the_script_naming_the_patch() {
    // A copy of the script with a broken fluidnc-tap-engine.patch and a shared clone of the pinned checkout: no stamp, so
    // the patches are applied again, which is what a changed patch file triggers.
    let base = scratch("c2-broken-patch");
    fs::create_dir_all(base.join("scripts")).unwrap();
    fs::create_dir_all(base.join("firmware-patches")).unwrap();
    fs::copy(build_script(), base.join("scripts/build_fluidnc.sh")).unwrap();
    for entry in fs::read_dir(root().join("firmware-patches")).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name().to_string_lossy().starts_with("fluidnc-") {
            fs::copy(
                entry.path(),
                base.join("firmware-patches").join(entry.file_name()),
            )
            .unwrap();
        }
    }
    let broken = base.join("firmware-patches/fluidnc-tap-engine.patch");
    let mut text = fs::read_to_string(&broken).unwrap();
    text = text
        .replace("\n+", "\n+// broken\n+")
        .replacen("@@", "@@ -999999,1 +999999,1 @@", 1);
    fs::write(&broken, text).unwrap();
    fs::create_dir_all(base.join("firmware")).unwrap();
    let clone = Command::new("git")
        .args(["clone", "-q", "--shared"])
        .arg(root().join("firmware/fluidnc"))
        .arg(base.join("firmware/fluidnc"))
        .status()
        .unwrap();
    assert!(clone.success());
    let out = Command::new(bash())
        .arg(base.join("scripts/build_fluidnc.sh"))
        .output()
        .unwrap();
    assert!(!out.status.success(), "a broken patch was accepted");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("fluidnc-tap-engine.patch"), "{stderr}");
}

#[test]
fn c2_nothing_of_fluidnc_is_committed() {
    let out = Command::new("git")
        .current_dir(root())
        .args(["ls-files", "firmware", "firmware/fluidnc"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&out.stdout).trim().is_empty(),
        "tracked files under firmware/: {}",
        String::from_utf8_lossy(&out.stdout)
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Criteria 3 and 4: telnet port and replies (stand-in; the real firmware is in the ignored tests)
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn c3_stand_in_telnet_port_listens_on_loopback_only() {
    let dir = scratch("c3-loopback");
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&args_for(&events, Some(&stand_in()), &["--tcp", "0"]));
    let port = ctl.tcp_port();
    let firmware = reap::descendants(ctl.pid());
    assert!(
        !firmware.is_empty(),
        "no firmware process under machsim-ctl"
    );
    let _client = Telnet::connect(port);
    for pid in &firmware {
        let addresses = listen_addresses_of(*pid);
        for address in &addresses {
            assert!(
                address.starts_with("127.0.0.1:"),
                "firmware pid {pid} listens on {address}, not on 127.0.0.1"
            );
        }
    }
    for address in listen_addresses_on(port) {
        assert!(
            address.starts_with("127.0.0.1:"),
            "port {port} listens on {address}"
        );
    }
    signal(ctl.pid(), "-TERM");
    ctl.exit_within(30);
}

#[test]
fn c4_stand_in_telnet_answers_identify_status_and_move_with_its_own_replies() {
    let dir = scratch("c4-replies");
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&args_for(&events, Some(&stand_in()), &["--tcp", "0"]));
    let port = ctl.tcp_port();
    let mut client = Telnet::connect(port);
    let identify = client.command("$I");
    assert!(
        identify.iter().any(|l| l.starts_with("[VER:")),
        "$I: {identify:?}"
    );
    assert_eq!(
        identify.last().map(String::as_str),
        Some("ok"),
        "$I: {identify:?}"
    );
    assert!(
        client.status().starts_with("<Idle|MPos:"),
        "? before the move"
    );
    assert_eq!(client.command("G0 X1"), ["ok"], "G0 X1 reply");
    assert!(is_at_1_0_0(&client.status()), "? after G0 X1");
    drop(client);
    signal(ctl.pid(), "-TERM");
    ctl.exit_within(30);
}

#[test]
fn c4_g81_in_a_program_gets_firmware_error_20_unchanged() {
    let dir = scratch("c4-g81");
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&args_for(&events, Some(&stand_in()), &["--tcp", "0"]));
    let port = ctl.tcp_port();
    let mut client = Telnet::connect(port);
    let reply = client.command("G81 X1 Y1 Z-1 R1 F100");
    assert_eq!(
        reply.last().map(String::as_str),
        Some("error:20"),
        "G81: {reply:?}"
    );
    assert_eq!(
        client.command("G0 X1"),
        ["ok"],
        "the sender continues after error:20"
    );
    drop(client);
    signal(ctl.pid(), "-TERM");
    ctl.exit_within(30);
}

// ---------------------------------------------------------------------------------------------------------------------
// Criteria 5, 6, 7, 9: the program, the comparison and determinism
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn c5_stand_in_runs_the_program_to_the_final_position_with_spindle_coolant_and_tool() {
    let (text, status) = stand_in_program_run("c5-program");
    assert!(status.success(), "exit {status:?}");
    let t = tally(&text);
    for axis in 0..3 {
        let expected = [0, 0, 5 * STEPS_PER_MM][axis];
        assert!(
            (t.signed[axis] - expected).abs() <= 1,
            "axis {axis}: signed sum {} vs final {expected}",
            t.signed[axis]
        );
    }
    let (spindle, coolant, tool) = non_step_kinds(&text);
    assert!(
        spindle
            .iter()
            .any(|f| f.first().map(String::as_str) == Some("1")
                && f.get(2)
                    .and_then(|rpm| rpm.parse::<f64>().ok())
                    .is_some_and(|rpm| (rpm - 12_000.0).abs() <= 240.0)),
        "no spindle-on line near S12000: {spindle:?}"
    );
    assert!(coolant.len() >= 2, "flood on and off expected: {coolant:?}");
    assert!(
        tool.iter()
            .any(|f| f.first().map(String::as_str) == Some("1")),
        "no tool 1 event for T1 M6: {tool:?}"
    );
}

#[test]
fn c5_fixture_has_the_recorded_totals_and_the_final_position() {
    let t = tally(&gunzip(&fixture("fluidnc-3axis.events.txt.gz")));
    assert_eq!(t.unsigned, [33_000, 20_500, 7_250]);
    assert_eq!(t.signed, [0, 0, 1_250]);
}

#[test]
fn c6_grblhal_and_fluidnc_agree_on_final_position_and_extremes() {
    let g = tally(&gunzip(&fixture("grblhal-3axis-nog81.events.txt.gz")));
    let f = tally(&gunzip(&fixture("fluidnc-3axis.events.txt.gz")));
    for axis in 0..3 {
        assert!(
            (g.signed[axis] - f.signed[axis]).abs() <= 1,
            "axis {axis}: final grblHAL {} FluidNC {}",
            g.signed[axis],
            f.signed[axis]
        );
        // 0.02 mm at 250 steps per mm is 5 steps.
        assert!(
            (g.min[axis] - f.min[axis]).abs() as f64 / STEPS_PER_MM as f64 <= 0.02,
            "axis {axis}: minimum grblHAL {} FluidNC {}",
            g.min[axis],
            f.min[axis]
        );
        assert!(
            (g.max[axis] - f.max[axis]).abs() as f64 / STEPS_PER_MM as f64 <= 0.02,
            "axis {axis}: maximum grblHAL {} FluidNC {}",
            g.max[axis],
            f.max[axis]
        );
    }
}

#[test]
fn c7_two_stand_in_runs_write_byte_identical_event_files() {
    let (first, status_a) = stand_in_program_run("c7-first");
    let (second, status_b) = stand_in_program_run("c7-second");
    assert!(status_a.success() && status_b.success());
    assert!(!first.is_empty(), "no event file");
    assert_eq!(first, second, "two runs differ");
}

#[test]
fn c9_ticks_start_at_zero_and_never_go_backwards_in_recorded_and_produced_streams() {
    assert!(ticks_are_monotone_from_zero(&gunzip(&fixture(
        "fluidnc-3axis.events.txt.gz"
    ))));
    let (produced, _) = stand_in_program_run("c9-program");
    assert!(ticks_are_monotone_from_zero(&produced), "produced stream");
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 8: idle, dwell and tool change
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn c8_a_five_second_wait_between_lines_changes_nothing_in_the_stream() {
    let waited = sent_run(
        "c8-waited",
        Some(&stand_in()),
        &[("G0 X1", 5_000), ("G0 X2", 0)],
    );
    let at_once = sent_run(
        "c8-at-once",
        Some(&stand_in()),
        &[("G0 X1", 0), ("G0 X2", 0)],
    );
    assert_eq!(waited, at_once, "the wait leaked into the stream");
}

#[test]
fn c8_a_dwell_keeps_its_two_second_gap() {
    let text = sent_run(
        "c8-dwell",
        Some(&stand_in()),
        &[("G0 X1", 0), ("G4 P2", 0), ("G0 X2", 0)],
    );
    let gap = largest_step_gap(&text);
    let two_seconds = 2 * TICKS_PER_SECOND;
    assert!(
        gap >= two_seconds - TICKS_PER_SECOND / 10 && gap <= two_seconds + TICKS_PER_SECOND / 5,
        "dwell gap {gap} ticks, expected about {two_seconds}"
    );
}

#[test]
fn c8_tool_change_stream_is_the_same_for_a_sender_that_waits_three_seconds() {
    let at_once = sent_run(
        "c8-tool-at-once",
        Some(&stand_in()),
        &[("T1 M6", 0), ("G0 X1", 0)],
    );
    let waited = sent_run(
        "c8-tool-waited",
        Some(&stand_in()),
        &[("T1 M6", 3_000), ("G0 X1", 0)],
    );
    assert!(
        events_of(&at_once).iter().any(|e| e.kind == "T"),
        "no tool event"
    );
    assert_eq!(at_once, waited, "the pause changed the tool change stream");
}

// ---------------------------------------------------------------------------------------------------------------------
// Criteria 10 to 13: CLI, pty, refusals, failures, signals
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn c10_run_with_gcode_prints_the_tcp_line_first_and_exits_zero() {
    let dir = scratch("c10");
    let events = dir.join("out.txt");
    let gcode = s(&fixture("fluidnc-3axis.nc"));
    let mut ctl = Ctl::spawn(&args_for(&events, Some(&stand_in()), &["--gcode", &gcode]));
    let _port = ctl.tcp_port();
    let status = ctl.exit_within(120);
    assert!(status.success(), "{status:?}");
    let parsed = tally(&fs::read_to_string(&events).unwrap());
    assert_eq!(parsed.signed, [0, 0, 1_250]);
}

#[test]
fn c11_pty_bridge_answers_identify_and_status_to_a_serial_client() {
    let dir = scratch("c11-pty");
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&args_for(&events, Some(&stand_in()), &["--pty"]));
    let line = ctl.line();
    let path = line
        .strip_prefix("pty ")
        .unwrap_or_else(|| panic!("first stdout line is not a pty line: {line:?}"))
        .to_owned();
    assert!(Path::new(&path).exists(), "{path}");
    let raw = Command::new("stty")
        .args(["-F", &path, "115200", "raw", "-echo"])
        .status()
        .unwrap();
    assert!(raw.success(), "stty on {path}");
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    let mut reader = file.try_clone().unwrap();
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let mut pending = Vec::new();
        let mut byte = [0u8; 1];
        while matches!(reader.read(&mut byte), Ok(1)) {
            if byte[0] == b'\n' {
                let text = String::from_utf8_lossy(&pending)
                    .trim_end_matches('\r')
                    .to_owned();
                pending.clear();
                if tx.send(text).is_err() {
                    return;
                }
            } else {
                pending.push(byte[0]);
            }
        }
    });
    let mut replies = Vec::new();
    file.write_all(b"$I\n").unwrap();
    loop {
        let next = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("no reply to $I on the pty");
        let done = next == "ok";
        replies.push(next);
        if done {
            break;
        }
    }
    assert!(
        replies.iter().any(|l| l.starts_with("[VER:")),
        "{replies:?}"
    );
    file.write_all(b"?").unwrap();
    let status = loop {
        let next = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("no status on the pty");
        if next.starts_with('<') {
            break next;
        }
    };
    assert!(status.starts_with("<Idle|MPos:"), "{status}");
    drop(file);
    signal(ctl.pid(), "-TERM");
    ctl.exit_within(30);
}

#[test]
fn c11_a_second_sender_on_the_pty_is_refused_while_a_tcp_sender_is_connected() {
    let dir = scratch("c11-second");
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&args_for(
        &events,
        Some(&stand_in()),
        &["--tcp", "0", "--pty"],
    ));
    let tcp = ctl.line();
    let address: SocketAddr = tcp.strip_prefix("tcp ").expect("tcp line").parse().unwrap();
    let path = ctl
        .line()
        .strip_prefix("pty ")
        .expect("pty line")
        .to_owned();
    let mut first = TcpStream::connect(address).unwrap();
    first
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    first.write_all(b"G0 X1\n").unwrap();
    let mut first_lines = BufReader::new(first.try_clone().unwrap());
    let mut reply = String::new();
    first_lines.read_line(&mut reply).unwrap();
    assert!(reply.starts_with("ok"), "{reply:?}");

    let raw = Command::new("stty")
        .args(["-F", &path, "115200", "raw", "-echo"])
        .status()
        .unwrap();
    assert!(raw.success());
    let mut second = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    second.write_all(b"G0 X5\n").unwrap();
    let (tx, rx) = mpsc::channel::<String>();
    let reader = second.try_clone().unwrap();
    std::thread::spawn(move || {
        if let Some(Ok(text)) = BufReader::new(reader).lines().next() {
            drop(tx.send(text));
        }
    });
    let refusal = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the second sender got no answer");
    assert!(refusal.starts_with("[MSG:busy"), "{refusal:?}");

    first.write_all(b"?\n").unwrap();
    let mut status = String::new();
    while !status.starts_with('<') {
        status.clear();
        first_lines.read_line(&mut status).unwrap();
    }
    assert!(
        status.starts_with("<Idle|MPos:1.000,"),
        "the second sender moved the machine: {status}"
    );
    drop((first, first_lines, second));
    signal(ctl.pid(), "-TERM");
    ctl.exit_within(30);
}

#[test]
fn c12_speed_other_than_zero_is_refused_in_one_line() {
    let dir = scratch("c12-speed");
    let events = dir.join("out.txt");
    let gcode = s(&fixture("fluidnc-3axis.nc"));
    let mut ctl = Ctl::spawn(&args_for(
        &events,
        Some(&stand_in()),
        &["--gcode", &gcode, "--speed", "1"],
    ));
    let status = ctl.exit_within(30);
    assert!(!status.success(), "--speed 1 was accepted");
    let lines = ctl.stderr_lines();
    assert_eq!(lines.len(), 1, "stderr is not one line: {lines:?}");
}

#[test]
fn c12_speed_zero_is_accepted() {
    let dir = scratch("c12-speed-zero");
    let events = dir.join("out.txt");
    let gcode = s(&fixture("fluidnc-3axis.nc"));
    let mut ctl = Ctl::spawn(&args_for(
        &events,
        Some(&stand_in()),
        &["--gcode", &gcode, "--speed", "0"],
    ));
    ctl.tcp_port();
    let status = ctl.exit_within(120);
    assert!(status.success(), "--speed 0: {status:?}");
}

#[test]
fn c13_missing_build_exits_non_zero_with_one_line_naming_the_program() {
    let dir = scratch("c13-missing");
    let events = dir.join("out.txt");
    let missing = dir.join("no-such-fluidnc-program");
    let mut ctl = Ctl::spawn(&args_for(&events, Some(&missing), &[]));
    let status = ctl.exit_within(30);
    assert!(!status.success(), "started without a firmware program");
    let lines = ctl.stderr_lines();
    assert_eq!(lines.len(), 1, "stderr is not one line: {lines:?}");
    assert!(lines[0].contains("no-such-fluidnc-program"), "{lines:?}");
}

#[test]
fn c13_unknown_controller_lists_the_three_controllers() {
    let dir = scratch("c13-unknown");
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&argv(&[
        "--controller",
        "foo",
        "--events",
        &s(&events),
        "--gcode",
        &s(&fixture("fluidnc-3axis.nc")),
    ]));
    let status = ctl.exit_within(30);
    assert!(!status.success());
    let text = ctl.stderr_lines().join("\n");
    assert!(text.contains("grblhal, linuxcnc, fluidnc"), "{text}");
}

#[test]
fn c13_taken_tcp_port_exits_non_zero_with_one_line() {
    let dir = scratch("c13-taken");
    let events = dir.join("out.txt");
    let holder = TcpListener::bind("127.0.0.1:0").unwrap();
    let taken = holder.local_addr().unwrap().port();
    let mut ctl = Ctl::spawn(&args_for(
        &events,
        Some(&stand_in()),
        &["--tcp", &taken.to_string()],
    ));
    let status = ctl.exit_within(30);
    assert!(!status.success(), "bound a taken port");
    let lines = ctl.stderr_lines();
    assert_eq!(lines.len(), 1, "stderr is not one line: {lines:?}");
    drop(holder);
}

#[test]
fn c13_firmware_that_exits_early_is_reported_in_one_line() {
    let dir = scratch("c13-early");
    let events = dir.join("out.txt");
    let early = dir.join("early.sh");
    fs::write(&early, "#!/bin/sh\nexit 3\n").unwrap();
    fs::set_permissions(&early, fs::Permissions::from_mode(0o755)).unwrap();
    let mut ctl = Ctl::spawn(&args_for(&events, Some(&early), &["--tcp", "0"]));
    let status = ctl.exit_within(30);
    assert!(!status.success(), "ran on without firmware");
    let lines = ctl.stderr_lines();
    assert_eq!(lines.len(), 1, "stderr is not one line: {lines:?}");
}

#[test]
fn c13_firmware_killed_mid_job_is_reported_and_the_event_file_ends_whole() {
    let dir = scratch("c13-mid-job");
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&args_for(&events, Some(&stand_in()), &["--tcp", "0"]));
    let port = ctl.tcp_port();
    let firmware = reap::descendants(ctl.pid());
    let mut client = Telnet::connect(port);
    assert_eq!(client.command("G0 X1"), ["ok"]);
    // A dwell keeps the firmware busy for 30 s; it is then killed under the sender.
    client.writer.write_all(b"G4 P30\n").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    for pid in &firmware {
        signal(*pid, "-KILL");
    }
    let status = ctl.exit_within(20);
    assert!(!status.success(), "continued after the firmware died");
    let lines = ctl.stderr_lines();
    assert_eq!(lines.len(), 1, "stderr is not one line: {lines:?}");
    if let Ok(text) = fs::read_to_string(&events) {
        assert!(
            text.is_empty() || text.ends_with('\n'),
            "event file ends mid-line"
        );
    }
    assert!(wait_dead(&firmware, 5).is_empty(), "firmware left running");
}

#[test]
fn c13_sender_disconnect_frees_the_machine_for_the_next_sender() {
    let dir = scratch("c13-disconnect");
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&args_for(&events, Some(&stand_in()), &["--tcp", "0"]));
    let port = ctl.tcp_port();
    let firmware = reap::descendants(ctl.pid());
    {
        let mut first = Telnet::connect(port);
        assert_eq!(first.command("G0 X1"), ["ok"]);
    }
    std::thread::sleep(Duration::from_millis(300));
    let mut second = Telnet::connect(port);
    let identify = second.command("$I");
    assert_eq!(
        identify.last().map(String::as_str),
        Some("ok"),
        "{identify:?}"
    );
    assert!(is_at_1_0_0(&second.status()));
    drop(second);
    signal(ctl.pid(), "-TERM");
    let status = ctl.exit_within(30);
    assert!(status.success(), "{status:?}");
    assert!(wait_dead(&firmware, 5).is_empty(), "firmware left running");
}

#[test]
fn c13_malformed_tap_output_does_not_panic_and_the_event_file_is_written() {
    let dir = scratch("c13-malformed");
    let events = dir.join("out.txt");
    let wrapper = dir.join("garbage-firmware.sh");
    let body = format!(
        "#!/bin/sh\npython3 '{}' &\npid=$!\necho $pid > '{}'\nsleep 1.5\nprintf 'not a tap line\\n12 S 99 x\\n' >> \"$FLUIDNC_TAP\"\nwait $pid\n",
        s(&stand_in()),
        s(&dir.join("child.pid"))
    );
    fs::write(&wrapper, body).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let mut ctl = Ctl::spawn(&args_for(&events, Some(&wrapper), &["--tcp", "0"]));
    let port = ctl.tcp_port();
    let mut client = Telnet::connect(port);
    assert_eq!(client.command("G0 X1"), ["ok"]);
    std::thread::sleep(Duration::from_secs(2));
    drop(client);
    signal(ctl.pid(), "-INT");
    let _status = ctl.exit_within(30);
    let stderr = ctl.stderr_lines().join("\n");
    assert!(!stderr.contains("panicked"), "panic: {stderr}");
    assert!(events.exists(), "no event file after malformed tap output");
    // The wrapper's child (the stand-in) must not outlive the tool, reparented to init.
    let child: u32 = fs::read_to_string(dir.join("child.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        wait_dead(&[child], 5).is_empty(),
        "the firmware wrapper's child {child} is still running"
    );
}

#[test]
fn c13_sigint_and_sigterm_stop_cleanly_and_leave_no_process() {
    for (sig, name) in [("-INT", "c13-sigint"), ("-TERM", "c13-sigterm")] {
        let dir = scratch(name);
        let events = dir.join("out.txt");
        let mut ctl = Ctl::spawn(&args_for(&events, Some(&stand_in()), &["--tcp", "0"]));
        let port = ctl.tcp_port();
        let firmware = reap::descendants(ctl.pid());
        let _client = Telnet::connect(port);
        signal(ctl.pid(), sig);
        let status = ctl.exit_within(30);
        assert!(status.success(), "{sig} after a clean stop: {status:?}");
        assert!(
            wait_dead(&firmware, 5).is_empty(),
            "{sig}: firmware left running"
        );
        if let Ok(text) = fs::read_to_string(&events) {
            assert!(
                text.is_empty() || text.ends_with('\n'),
                "{sig}: event file ends mid-line"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Criteria 15 to 17: gate and documentation
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn c16_guide_says_what_to_install_and_that_g81_does_not_work() {
    let guide = fs::read_to_string(root().join("docs/guides/fluidnc.md")).unwrap();
    assert!(
        guide.contains("scripts/build_fluidnc.sh"),
        "no build script named"
    );
    assert!(
        guide.contains("Nothing beyond Python"),
        "the guide does not say that nothing else is needed"
    );
    assert!(guide.contains("G81"), "G81 not named as unsupported");
    assert!(guide.contains("error:20"), "error:20 not named");
}

#[test]
fn c17_adr_aafb_has_the_fluidnc_row_and_the_readme_names_the_controller() {
    let adr_dir = root().join("docs/adr");
    let adr = fs::read_dir(&adr_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("aafb"))
        })
        .expect("ADR aafb");
    let text = fs::read_to_string(adr).unwrap();
    assert!(text.contains("FluidNC"), "no FluidNC row in ADR aafb");
    let readme = fs::read_to_string(root().join("README.md")).unwrap();
    assert!(
        readme.contains("--controller fluidnc") || readme.contains("|fluidnc"),
        "README does not name the fluidnc controller"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Ignored: the real FluidNC (criteria 3, 4, 5, 7, 8 and G81 of 16). Run with `--run-ignored only`.
// ---------------------------------------------------------------------------------------------------------------------

fn real_args(events: &Path, extra: &[&str]) -> Vec<String> {
    assert!(
        real_program().exists(),
        "build FluidNC first: scripts/build_fluidnc.sh"
    );
    args_for(events, None, extra)
}

#[test]
#[ignore = "real FluidNC: criterion 3"]
fn c3_real_fluidnc_telnet_port_listens_on_loopback_only() {
    let dir = scratch("c3-real");
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&real_args(&events, &["--tcp", "0"]));
    let port = ctl.tcp_port();
    let firmware = reap::descendants(ctl.pid());
    let _client = Telnet::connect(port);
    for pid in &firmware {
        for address in listen_addresses_of(*pid) {
            assert!(
                address.starts_with("127.0.0.1:"),
                "firmware pid {pid} on {address}"
            );
        }
    }
    signal(ctl.pid(), "-TERM");
    ctl.exit_within(30);
}

#[test]
#[ignore = "real FluidNC: criterion 4"]
fn c4_real_fluidnc_replies_to_identify_status_and_move() {
    let dir = scratch("c4-real");
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&real_args(&events, &["--tcp", "0"]));
    let port = ctl.tcp_port();
    let mut client = Telnet::connect(port);
    let identify = client.command("$I");
    assert_eq!(
        identify.last().map(String::as_str),
        Some("ok"),
        "$I: {identify:?}"
    );
    assert_eq!(client.command("G0 X1"), ["ok"]);
    // `ok` means the line is planned, not that the move is done (as on a machine; the Tap build starts the cycle after
    // its settle time of 40 ms): "after the move" is when `?` stops saying Run.
    let mut status = client.status();
    let end = Instant::now() + Duration::from_secs(5);
    while status.starts_with("<Run") && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
        status = client.status();
    }
    assert!(is_at_1_0_0(&status), "{status}");
    drop(client);
    signal(ctl.pid(), "-TERM");
    ctl.exit_within(30);
}

#[test]
#[ignore = "real FluidNC: criterion 16 (G81)"]
fn c16_real_fluidnc_g81_gets_error_20_unchanged() {
    let dir = scratch("c16-real");
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&real_args(&events, &["--tcp", "0"]));
    let port = ctl.tcp_port();
    let mut client = Telnet::connect(port);
    let reply = client.command("G81 X1 Y1 Z-1 R1 F100");
    assert_eq!(
        reply.last().map(String::as_str),
        Some("error:20"),
        "{reply:?}"
    );
    drop(client);
    signal(ctl.pid(), "-TERM");
    ctl.exit_within(30);
}

#[test]
#[ignore = "real FluidNC: criterion 5"]
fn c5_real_fluidnc_program_reaches_the_final_position() {
    let dir = scratch("c5-real");
    let events = dir.join("out.txt");
    let gcode = s(&fixture("fluidnc-3axis.nc"));
    let mut ctl = Ctl::spawn(&real_args(&events, &["--gcode", &gcode]));
    ctl.tcp_port();
    let status = ctl.exit_within(300);
    assert!(status.success(), "{status:?}");
    let t = tally(&fs::read_to_string(&events).unwrap());
    assert_eq!(t.unsigned, [33_000, 20_500, 7_250]);
    assert_eq!(t.signed, [0, 0, 1_250]);
}

#[test]
#[ignore = "real FluidNC: criterion 7"]
fn c7_real_fluidnc_two_runs_write_identical_event_files() {
    let gcode = s(&fixture("fluidnc-3axis.nc"));
    let mut texts = Vec::new();
    for name in ["c7-real-a", "c7-real-b"] {
        let dir = scratch(name);
        let events = dir.join("out.txt");
        let mut ctl = Ctl::spawn(&real_args(&events, &["--gcode", &gcode, "--speed", "0"]));
        ctl.tcp_port();
        assert!(ctl.exit_within(300).success());
        texts.push(fs::read_to_string(&events).unwrap());
    }
    assert_eq!(texts[0], texts[1]);
}

#[test]
#[ignore = "real FluidNC: criterion 8"]
fn c8_real_fluidnc_wait_between_lines_changes_nothing() {
    // The wait sits after a line that synchronises (`G4 P0` runs the pending move to its end in both runs). With a
    // move still pending, a sender that stalls 5 s makes the machine decelerate to a stop at X1 and a prompt one does
    // not, as on a real machine: that is no host time in the clock, it is a different motion (adrs.md, 2026-12-13).
    let waited = sent_run(
        "c8-real-waited",
        None,
        &[("G0 X1", 0), ("G4 P0", 5_000), ("G0 X2", 0)],
    );
    let at_once = sent_run(
        "c8-real-at-once",
        None,
        &[("G0 X1", 0), ("G4 P0", 0), ("G0 X2", 0)],
    );
    assert_eq!(waited, at_once);
}

#[test]
#[ignore = "real FluidNC: criterion 8, a sender that follows up within milliseconds"]
fn c8_real_fluidnc_follow_up_within_milliseconds_changes_nothing() {
    // Motion lines whose next line arrives a few ms late (a loaded machine): the stream must not depend on it.
    let program = ["G1 X20 F800", "G1 Y8", "G1 X40", "G1 X0 Y0"];
    let late: Vec<(&str, u64)> = program.iter().map(|line| (*line, 5)).collect();
    let prompt: Vec<(&str, u64)> = program.iter().map(|line| (*line, 0)).collect();
    let first = sent_run("c8-real-late", None, &late);
    let second = sent_run("c8-real-prompt", None, &prompt);
    assert_eq!(first, second);
}

#[test]
#[ignore = "real FluidNC: criterion 5, a job that ends in a long move"]
fn c5_real_fluidnc_job_ending_in_a_long_move_is_written_whole() {
    // No syncing line follows `G1 X100 F300` (20 s simulated): the tool must wait for the move, not stop on the first
    // `Idle` that `?` answers between two drained segment buffers.
    let text = sent_run("c5-real-long-move", None, &[("G1 X100 F300", 0)]);
    let t = tally(&text);
    assert_eq!(t.unsigned[0], 100 * 250, "the move was cut off");
    assert_eq!(t.signed[0], 100 * 250);
}

#[test]
#[ignore = "real FluidNC: criterion 8 (dwell)"]
fn c8_real_fluidnc_dwell_keeps_two_seconds() {
    let text = sent_run(
        "c8-real-dwell",
        None,
        &[("G0 X1", 0), ("G4 P2", 0), ("G0 X2", 0)],
    );
    let gap = largest_step_gap(&text);
    assert!(
        gap >= 2 * TICKS_PER_SECOND - TICKS_PER_SECOND / 10,
        "dwell gap {gap} ticks"
    );
}

#[test]
#[ignore = "real FluidNC: criterion 4 (telnet), a peer that resets the connection must not end the firmware (MSG_NOSIGNAL)"]
fn c4_real_fluidnc_keeps_running_when_a_telnet_peer_resets_the_connection() {
    let dir = scratch("c4-reset");
    let events = dir.join("out.txt");
    let mut ctl = Ctl::spawn(&real_args(&events, &["--tcp", "0"]));
    let port = ctl.tcp_port();
    {
        let mut peer = Telnet::connect(port);
        // The reply of `$$` stays unread in our receive buffer, so closing the socket sends a reset (RST) instead of a
        // FIN; the firmware's reply to the dwell then goes to a peer that is gone and `send` would raise SIGPIPE.
        peer.writer.write_all(b"$$\n").unwrap();
        std::thread::sleep(Duration::from_millis(500));
        peer.writer.write_all(b"G4 P1\n").unwrap();
    }
    std::thread::sleep(Duration::from_secs(3));
    assert!(
        ctl.child.try_wait().unwrap().is_none(),
        "machsim-ctl or the firmware ended after the reset"
    );
    let mut client = Telnet::connect(port);
    let identify = client.command("$I");
    assert_eq!(
        identify.last().map(String::as_str),
        Some("ok"),
        "$I: {identify:?}"
    );
    drop(client);
    signal(ctl.pid(), "-TERM");
    assert!(ctl.exit_within(30).success());
}
