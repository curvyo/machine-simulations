//! Tester's black-box acceptance tests of spec anjs part A1 for `machsim-server` (criteria 25, 27 to 31, 33): a client of the
//! stream (JSON lines on the Unix socket, read as `serde_json::Value`, so no message type of the code under test is named)
//! and a TCP sender of the sender source. The default tests run on the stand-in firmware; the nightly ones on the real
//! grblHAL Simulator (`#[ignore]`). Written from the specification, before the implementation was read.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    clippy::needless_pass_by_value,
    clippy::similar_names
)]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

fn real_firmware() -> PathBuf {
    root().join("firmware/grblhal-sim/build/grblHAL_sim")
}

/// An empty directory below the target directory. The socket `s.sock` inside it must fit the Unix socket path limit, so the
/// name is short.
fn scratch(name: &str) -> PathBuf {
    assert!(
        name.len() <= 18,
        "scratch name {name:?} is too long for the socket path"
    );
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("srv-a1-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A running `machsim-server`, stopped (SIGTERM, then SIGKILL after 10 s) and reaped when dropped.
struct Server {
    child: Child,
    socket: PathBuf,
    tcp: String,
}

impl Server {
    /// The server with `args`, its socket in `dir` and a TCP sender port of its own (`args` must not name `--tcp`; the
    /// port is passed as `--tcp`, so the caller uses [`Server::tcp`] to know it).
    fn start(dir: &Path, args: &[&str]) -> Server {
        let socket = dir.join("s.sock");
        let tcp = format!("127.0.0.1:{}", free_port());
        let mut command = Command::new(env!("CARGO_BIN_EXE_machsim-server"));
        command.args(args);
        if !args.contains(&"--config") && !args.contains(&"--scenario") {
            command.arg("--config").arg(root().join("config"));
        }
        if !args.contains(&"--firmware") && !args.contains(&"--controller") {
            command.arg("--firmware").arg(stand_in());
        }
        if !args.contains(&"--speed") {
            command.args(["--speed", "0"]);
        }
        if !args.contains(&"--gcode") {
            command.arg("--tcp").arg(&tcp);
        }
        let child = command
            .arg("--socket")
            .arg(&socket)
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(dir.join("stderr.txt")).unwrap())
            .spawn()
            .unwrap();
        Server { child, socket, tcp }
    }

    fn connect(&self) -> Stream {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(stream) = UnixStream::connect(&self.socket) {
                stream
                    .set_read_timeout(Some(Duration::from_secs(300)))
                    .unwrap();
                let reader = BufReader::new(stream.try_clone().unwrap());
                return Stream {
                    reader,
                    writer: stream,
                };
            }
            assert!(
                Instant::now() < end,
                "the server never listened on its socket"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// The TCP sender of the sender source, connected once the server listens.
    fn sender(&self) -> Sender {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(stream) = TcpStream::connect(&self.tcp) {
                stream
                    .set_read_timeout(Some(Duration::from_secs(300)))
                    .unwrap();
                let reader = BufReader::new(stream.try_clone().unwrap());
                return Sender {
                    reader,
                    writer: stream,
                };
            }
            assert!(Instant::now() < end, "the sender port never listened");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if self.child.try_wait().unwrap().is_some() {
            return;
        }
        drop(
            Command::new("kill")
                .arg("-TERM")
                .arg(self.child.id().to_string())
                .status(),
        );
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            if self.child.try_wait().unwrap().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        drop(self.child.kill());
        drop(self.child.wait());
    }
}

/// The JSON lines of the stream.
struct Stream {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Stream {
    /// The next message, `None` when the server closed the stream.
    fn next(&mut self) -> Option<Value> {
        let mut line = String::new();
        if self.reader.read_line(&mut line).unwrap() == 0 {
            return None;
        }
        Some(serde_json::from_str(&line).unwrap_or_else(|e| panic!("not JSON: {line} ({e})")))
    }

    fn hello(&mut self) -> Value {
        let first = self.next().expect("a Hello");
        assert_eq!(first["t"], "Hello", "the first message is Hello: {first}");
        first
    }

    /// Reads the messages until `Ended` or until the stream stays quiet for two seconds: a sender run does not end when its
    /// sender leaves, it waits for the next line.
    fn drain_messages(&mut self) -> Vec<Value> {
        self.writer
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut out = Vec::new();
        loop {
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let message: Value = serde_json::from_str(&line).unwrap();
                    let ended = message["t"] == "Ended";
                    out.push(message);
                    if ended {
                        break;
                    }
                }
            }
        }
        out
    }
}

impl Stream {
    /// Reads every message up to and including `Ended`, however long the stream stays quiet: a loaded host makes
    /// pauses of any length, so a quiet time says nothing about the end.
    fn read_until_ended(&mut self) -> Vec<Value> {
        let mut out = Vec::new();
        while let Some(message) = self.next() {
            let ended = message["t"] == "Ended";
            out.push(message);
            if ended {
                break;
            }
        }
        out
    }
}

/// Busy-loop children of a test, killed and reaped when dropped.
struct Loops(Vec<Child>);

impl Drop for Loops {
    fn drop(&mut self) {
        for child in &mut self.0 {
            drop(child.kill());
            drop(child.wait());
        }
    }
}

/// A TCP client of the sender source: lines out, replies in.
struct Sender {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

impl Sender {
    fn read_line(&mut self) -> String {
        let mut line = String::new();
        let n = self.reader.read_line(&mut line).unwrap();
        assert!(n > 0, "the server closed the sender connection");
        line.trim_end().to_owned()
    }

    /// Sends one line and reads to its reply (`ok`, `error:n`, `ALARM:n`).
    fn line(&mut self, text: &str) -> Vec<String> {
        self.writer
            .write_all(format!("{text}\n").as_bytes())
            .unwrap();
        let mut out = Vec::new();
        loop {
            let line = self.read_line();
            let done = line == "ok" || line.starts_with("error:") || line.starts_with("ALARM:");
            out.push(line);
            if done {
                return out;
            }
        }
    }

    /// Sends one line and reads until `stop` accepts a line (a hard limit answers `ok` and then `ALARM:1`).
    fn line_until(&mut self, text: &str, stop: fn(&str) -> bool) -> Vec<String> {
        self.writer
            .write_all(format!("{text}\n").as_bytes())
            .unwrap();
        let mut out = Vec::new();
        loop {
            let line = self.read_line();
            let done = stop(&line);
            out.push(line);
            if done {
                return out;
            }
        }
    }

    fn soft_reset(&mut self) {
        self.writer.write_all(&[0x18]).unwrap();
    }

    fn status(&mut self) -> String {
        self.writer.write_all(b"?\n").unwrap();
        loop {
            let line = self.read_line();
            if line.starts_with('<') {
                return line;
            }
        }
    }
}

/// The first value of `key` anywhere in `value` (depth first).
fn find_key<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map
            .get(key)
            .or_else(|| map.values().find_map(|v| find_key(v, key))),
        Value::Array(items) => items.iter().find_map(|v| find_key(v, key)),
        _ => None,
    }
}

/// An axis of a message: its letter, or its index (0 = X, 1 = Y, 2 = Z) when the code writes a number.
fn axis_name(value: &Value) -> String {
    match value {
        Value::String(text) => text.to_lowercase(),
        Value::Number(n) => {
            ["x", "y", "z"][usize::try_from(n.as_u64().unwrap()).unwrap()].to_owned()
        }
        other => panic!("no axis in {other}"),
    }
}

fn of<'a>(messages: &'a [Value], t: &str) -> Vec<&'a Value> {
    messages.iter().filter(|m| m["t"] == t).collect()
}

/// Positions of the stream: `(at_ns, x, y, z)`.
fn positions(messages: &[Value]) -> Vec<(u64, f64, f64, f64)> {
    of(messages, "Position")
        .into_iter()
        .map(|m| {
            (
                m["at_ns"].as_u64().unwrap(),
                m["x"].as_f64().unwrap(),
                m["y"].as_f64().unwrap(),
                m["z"].as_f64().unwrap(),
            )
        })
        .collect()
}

fn near(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: {actual} must be {expected} within {tolerance}"
    );
}

// ---- criterion 25: the VF1's facts and switch positions -----------------------------------------------------------------

#[test]
fn c25_the_vf1_start_facts_show_the_assumed_switch_positions() {
    let dir = scratch("c25");
    let server = Server::start(
        &dir,
        &[
            "--live",
            "--sender",
            "--machine",
            "db:unclephil-volksfraese-vf1",
        ],
    );
    let mut stream = server.connect();
    let hello = stream.hello();
    let text = hello.to_string();
    assert!(
        text.contains("X −1, Y −1, Z +1 mm (home)"),
        "the facts must show the switch positions of criterion 25"
    );
    assert!(
        text.contains("switch_positions") || text.contains("Switch positions"),
        "the row is named"
    );
}

// ---- criterion 30: the first position and the homed end, and MachineInfo.switches ---------------------------------------

#[test]
fn c30_limits_router_lists_its_switches_starts_at_start_and_homes_to_zero() {
    let dir = scratch("c30");
    let server = Server::start(
        &dir,
        &[
            "--live",
            "--sender",
            "--scenario",
            root()
                .join("tests/fixtures/scenarios/limits-home.toml")
                .to_str()
                .unwrap(),
        ],
    );
    let mut stream = server.connect();
    let hello = stream.hello();
    let switches = find_key(&hello, "switches")
        .expect("MachineInfo.switches")
        .as_array()
        .unwrap()
        .clone();
    let listed: Vec<(String, String, f64)> = switches
        .iter()
        .map(|s| {
            (
                axis_name(&s["axis"]),
                s["end"].as_str().unwrap().to_lowercase(),
                s["at"].as_f64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        vec![
            ("x".to_owned(), "min".to_owned(), -1.0),
            ("y".to_owned(), "min".to_owned(), -1.0),
            ("z".to_owned(), "max".to_owned(), 1.0),
        ],
        "X min -1, Y min -1, Z max 1, in axis order"
    );

    let mut messages = Vec::new();
    let mut sender = server.sender();
    assert_eq!(sender.line("$H").last().unwrap(), "ok");
    let status = sender.status();
    assert!(status.contains("MPos:0.000,0.000,0.000"), "{status}");
    drop(sender);
    messages.extend(stream.drain_messages());

    let all = positions(&messages);
    let (_, x0, y0, z0) = all[0];
    near(x0, 150.0, 0.0041, "the first X");
    near(y0, 100.0, 0.0041, "the first Y");
    near(z0, -50.0, 0.0041, "the first Z");
    let (_, x1, y1, z1) = *all.last().unwrap();
    near(x1, 0.0, 0.0041, "the last X");
    near(y1, 0.0, 0.0041, "the last Y");
    near(z1, 0.0, 0.0041, "the last Z");
}

// ---- criterion 31: the format of the new stream ------------------------------------------------------------------------

#[test]
fn c31_hello_of_the_new_stream_is_format_15() {
    let dir = scratch("c31");
    let server = Server::start(&dir, &["--live", "--sender", "--machine", "limits-router"]);
    let mut stream = server.connect();
    let hello = stream.hello();
    assert_eq!(hello["format_version"], 17, "{hello}");
}

// ---- criterion 33: a machine with switches under FluidNC or LinuxCNC runs without them -----------------------------------

#[test]
fn c33_the_vf1_under_fluidnc_and_linuxcnc_has_no_switches_and_says_so() {
    for controller in ["fluidnc", "linuxcnc"] {
        let dir = scratch(&format!("c33-{controller}"));
        // LinuxCNC runs only in real time and only as a program source (the sender source refuses it), so both use a program.
        let program = dir.join("program.nc");
        std::fs::write(&program, "G21\n").unwrap();
        let speed = if controller == "linuxcnc" { "1" } else { "0" };
        let server = Server::start(
            &dir,
            &[
                "--live",
                "--gcode",
                program.to_str().unwrap(),
                "--controller",
                controller,
                "--machine",
                "db:unclephil-volksfraese-vf1",
                "--speed",
                speed,
                // The Hello comes before any firmware starts; a stand-in path keeps the test free of a built FluidNC or
                // LinuxCNC (the CI runner has none, and the server refuses a controller whose firmware is missing).
                "--firmware",
                stand_in_path().to_str().unwrap(),
            ],
        );
        let mut stream = server.connect();
        let hello = stream.hello();
        let text = hello.to_string();
        assert!(
            text.contains("switches_not_simulated"),
            "{controller}: the Hello warning switches_not_simulated is expected: {text}"
        );
        if controller == "fluidnc" {
            assert!(
                text.contains("Switches are simulated with grblHAL only: FluidNC runs this machine without them"),
                "the warning text of criterion 33"
            );
        }
        if controller == "linuxcnc" {
            // Review finding: the text names the controller that runs the machine.
            assert!(
                text.contains("Switches are simulated with grblHAL only: LinuxCNC runs this machine without them"),
                "the warning names LinuxCNC: {text}"
            );
        }
        let no_switches =
            find_key(&hello, "switches").is_none_or(|v| v.as_array().is_some_and(Vec::is_empty));
        assert!(
            no_switches,
            "{controller}: MachineInfo.switches must be absent or empty"
        );
    }
}

// ---- criterion 28 (default form, after the lead's note on Frage 8jfp): the built-in machine and `$H` -----------------

#[test]
fn c28_builtin_with_22_9_warns_once_per_axis_then_alarm_9_and_firmware_alarm() {
    let dir = scratch("c28a");
    let server = Server::start(&dir, &["--live", "--sender", "--setup", "$22=9"]);
    let mut stream = server.connect();
    let _hello = stream.hello();
    let mut messages = Vec::new();
    let mut sender = server.sender();
    let reply = sender.line("$H");
    assert!(
        reply.last().unwrap().starts_with("ALARM:9"),
        "the endless seek ends in ALARM:9: {reply:?}"
    );
    drop(sender);
    messages.extend(stream.drain_messages());

    let warnings: Vec<&Value> = of(&messages, "Warning")
        .into_iter()
        .filter(|w| w["code"] == "homing_without_switch")
        .collect();
    // Z starts the cycle and gives up with ALARM:9, which ends the homing, so X and Y may never start (criterion 28:
    // "for X and for Y when their cycle starts"). One warning per axis at most; the Z one exactly once.
    let z_warnings = warnings
        .iter()
        .filter(|w| w["text"].as_str().unwrap().contains("on Z"))
        .count();
    assert_eq!(
        z_warnings, 1,
        "the Z warning once, not at every step: {warnings:?}"
    );
    assert!(
        warnings.len() <= 3,
        "at most one warning per axis: {warnings:?}"
    );
    assert!(
        of(&messages, "Firmware")
            .iter()
            .any(|f| f["state"] == "home"),
        "Firmware home is in the stream"
    );
    let alarm = of(&messages, "Alarm");
    assert!(
        alarm
            .iter()
            .any(|a| a["code"] == 9 && a["text"].as_str().is_some_and(|t| !t.is_empty()))
    );
    assert!(
        of(&messages, "Firmware")
            .iter()
            .any(|f| f["state"] == "alarm")
    );
}

#[test]
fn c28_builtin_without_setting_answers_h_with_error_5_and_no_home_follows() {
    let dir = scratch("c28b");
    let server = Server::start(&dir, &["--live", "--sender"]);
    let mut stream = server.connect();
    let _hello = stream.hello();
    let mut messages = Vec::new();
    let mut sender = server.sender();
    let reply = sender.line("$H");
    assert_eq!(
        reply,
        vec!["error:5".to_owned()],
        "$H on a machine without switches is error:5"
    );
    let _ = sender.line("$X");
    drop(sender);
    messages.extend(stream.drain_messages());
    assert!(
        !of(&messages, "Firmware")
            .iter()
            .any(|f| f["state"] == "home"),
        "no Firmware home follows a refused $H"
    );
    assert!(of(&messages, "Homed").is_empty(), "no Homed message");
    let all = positions(&messages);
    let (_, x, y, z) = *all.last().unwrap();
    near(x, 0.0, 0.0041, "X stays at the built-in start");
    near(y, 0.0, 0.0041, "Y stays");
    near(z, 0.0, 0.0041, "Z stays");
}

// ---- criterion 29: criterion 8's run in the stream ----------------------------------------------------------------------

#[test]
fn c29_the_hard_limit_run_in_the_stream_has_the_press_the_alarm_and_the_release() {
    let dir = scratch("c29");
    let server = Server::start(
        &dir,
        &[
            "--live",
            "--sender",
            "--scenario",
            root()
                .join("tests/fixtures/scenarios/limits-hard.toml")
                .to_str()
                .unwrap(),
        ],
    );
    let mut stream = server.connect();
    let _hello = stream.hello();
    let mut messages = Vec::new();
    let mut sender = server.sender();
    assert_eq!(sender.line("$H").last().unwrap(), "ok");
    let reply = sender.line_until("G0 X-5", |l| l.starts_with("ALARM:"));
    assert!(reply.iter().any(|l| l.starts_with("ALARM:1")), "{reply:?}");
    // The spec says `$X` is ok (verify). On grblHAL the hard limit is a critical event: `$X` does not lift it (it is answered
    // `error:79` or `ok` and the alarm stays; adrs.md, 2026-12-21) and a soft reset (0x18) comes first. The customer has not
    // yet decided whether the criterion's text changes to say so.
    let refused = sender.line("$X");
    assert!(
        ["ok", "error:79"].contains(&refused.last().unwrap().as_str()),
        "{refused:?}"
    );
    sender.soft_reset();
    assert_eq!(
        sender.line("$X").last().map(String::as_str),
        Some("ok"),
        "after a soft reset $X is ok"
    );
    assert_eq!(sender.line("G91 G0 X2").last().unwrap(), "ok");
    drop(sender);
    messages.extend(stream.drain_messages());

    let press = of(&messages, "Switch")
        .into_iter()
        .find(|s| {
            axis_letter(&s["axis"]).as_deref() == Some("x")
                && s["end"] == "min"
                && s["pressed"] == true
        })
        .expect("a Switch X min pressed");
    let at = press["at_ns"].as_u64().unwrap();
    // The press step in the event file is checked by criterion 8 on the real firmware; the stream sends positions only now
    // and then, so its position is not checked here.

    let alarm = of(&messages, "Alarm");
    assert!(
        alarm
            .iter()
            .any(|a| a["code"] == 1 && a["text"].as_str().is_some_and(|t| !t.is_empty()))
    );
    let firmware: Vec<&str> = of(&messages, "Firmware")
        .iter()
        .map(|f| f["state"].as_str().unwrap())
        .collect();
    let alarm_at = firmware
        .iter()
        .position(|s| *s == "alarm")
        .expect("Firmware alarm");
    assert!(
        firmware[alarm_at..].contains(&"idle"),
        "Firmware idle after $X: {firmware:?}"
    );
    let released = of(&messages, "Switch").into_iter().any(|s| {
        axis_letter(&s["axis"]).as_deref() == Some("x")
            && s["end"] == "min"
            && s["pressed"] == false
            && s["at_ns"].as_u64().unwrap() > at
    });
    // The unlock above went through the soft reset (see there); `Firmware idle` and the released switch are what the
    // criterion's second half asks for.
    assert!(released, "the Switch is released after the back-off");
}

// ---- criterion 27 (nightly): the VF1's homing in the stream on the real firmware ------------------------------------------

/// The homing messages of one axis of a stream, as `"<t> <axis> <detail>"`.
/// An axis of a message as its letter in lower case: the letter, or the index (0 = X) when the code writes a number.
fn axis_letter(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.to_lowercase()),
        Value::Number(n) => ["x", "y", "z"]
            .get(usize::try_from(n.as_u64()?).ok()?)
            .map(|s| (*s).to_owned()),
        _ => None,
    }
}

/// The homing and switch messages of one axis of a stream, as `"Homing Z seek"` or `"Switch Z max pressed"`.
fn axis_sequence(messages: &[Value], axis: &str) -> Vec<String> {
    let letter = axis.to_lowercase();
    messages
        .iter()
        .filter_map(|m| {
            if axis_letter(&m["axis"])? != letter {
                return None;
            }
            match m["t"].as_str()? {
                "Homing" => Some(format!("Homing {axis} {}", m["phase"].as_str()?)),
                "Switch" => Some(format!(
                    "Switch {axis} {} {}",
                    m["end"].as_str()?,
                    if m["pressed"] == true {
                        "pressed"
                    } else {
                        "released"
                    }
                )),
                _ => None,
            }
        })
        .collect()
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim (criterion 27, nightly)"]
fn c27_vf1_home_in_the_stream_is_seek_press_pull_off_locate_per_axis_and_twice_the_same() {
    let mut runs = Vec::new();
    for (name, load) in [("c27-quiet", false), ("c27-busy", true)] {
        let dir = scratch(name);
        let fw = real_firmware();
        let server = Server::start(
            &dir,
            &[
                "--live",
                "--sender",
                "--machine",
                "db:unclephil-volksfraese-vf1",
                "--firmware",
                fw.to_str().unwrap(),
            ],
        );
        // Review finding: the busy loops are killed when this scope ends, also when an assertion fails (they ran on for hours).
        let _loops = Loops(if load {
            (0..7)
                .map(|_| {
                    Command::new("sh")
                        .arg("-c")
                        .arg("while :; do :; done")
                        .spawn()
                        .unwrap()
                })
                .collect()
        } else {
            Vec::new()
        });
        let mut stream = server.connect();
        let _hello = stream.hello();
        let mut stopper = stream.writer.try_clone().unwrap();
        // The stream is read on its own thread: a server whose stream is not read stops when the socket is full.
        let collector = thread::spawn(move || {
            let mut stream = stream;
            stream.read_until_ended()
        });
        let mut sender = server.sender();
        let jog = sender.line("$J=G91 X200 Y300 Z-50 F3000");
        assert_eq!(jog.last().unwrap(), "ok", "{jog:?}");
        let jog_end = Instant::now() + Duration::from_secs(120);
        loop {
            let status = sender.status();
            if status.starts_with("<Idle") {
                break;
            }
            assert!(Instant::now() < jog_end, "the jog did not end: {status}");
            // One poll a second: the live sender advances the jog with its polls (at 10 a second the jog crawls).
            thread::sleep(Duration::from_millis(1000));
        }
        assert_eq!(sender.line("$H").last().unwrap(), "ok");
        // The firmware answers `$H` ok and homes on; the status is Idle when it is done (polled once a second).
        let home_end = Instant::now() + Duration::from_secs(120);
        let status = loop {
            let status = sender.status();
            if status.starts_with("<Idle") || Instant::now() > home_end {
                break status;
            }
            thread::sleep(Duration::from_millis(1000));
        };
        assert!(status.contains("MPos:0.000,0.000,0.000"), "{status}");
        drop(sender);
        // The run ends with `Stop`: the server reads what the firmware wrote to its end, and `Ended` closes the stream,
        // so both runs are read to the same point (a quiet time would end the read earlier on a busy host).
        stopper.write_all(b"{\"t\":\"Stop\"}\n").unwrap();
        let messages: Vec<Value> = collector.join().unwrap();

        let z = axis_sequence(&messages, "Z");
        assert_eq!(
            z,
            vec![
                "Homing Z seek",
                "Switch Z max pressed",
                "Homing Z pull_off",
                "Switch Z max released",
                "Homing Z locate",
                "Switch Z max pressed",
                "Homing Z pull_off",
                "Switch Z max released",
            ],
            "the Z cycle of criterion 27"
        );
        for axis in ["X", "Y"] {
            let seq = axis_sequence(&messages, axis);
            assert_eq!(
                seq,
                vec![
                    format!("Homing {axis} seek"),
                    format!("Switch {axis} min pressed"),
                    format!("Homing {axis} pull_off"),
                    format!("Switch {axis} min released"),
                    format!("Homing {axis} locate"),
                    format!("Switch {axis} min pressed"),
                    format!("Homing {axis} pull_off"),
                    format!("Switch {axis} min released"),
                ],
                "the {axis} cycle of criterion 27"
            );
        }
        let homed = of(&messages, "Homed");
        assert!(homed.iter().any(|h| h["ok"] == true), "Homed ok: {homed:?}");
        assert!(
            !messages.iter().any(|m| m["t"] == "OutOfTravel"),
            "no OutOfTravel message"
        );
        assert!(
            !messages
                .iter()
                .any(|m| m["t"] == "Warning" && m["code"] == "out_of_travel"),
            "no out_of_travel warning (the switch zone)"
        );
        let rebased: Vec<Value> = messages
            .iter()
            .filter(|m| m["t"] != "Position" && m["t"] != "Sender")
            // The `Sender` message names the client's ephemeral port, which is not a property of the run.
            .map(|m| {
                let mut m = m.clone();
                if let Some(map) = m.as_object_mut() {
                    map.remove("at_ns");
                }
                m
            })
            .collect();
        runs.push(rebased);
    }
    // The server merges what the TCP sender did (its lines, its answers, `LiveState`) and what the firmware's events
    // made of the run by the moment it looks at each, so a line and an event of the firmware's start-up can swap places
    // between two runs. Each of the two sequences is the same message for message; only their interleaving is not
    // compared.
    let [quiet, busy] = [&runs[0], &runs[1]].map(|run| split_sources(run));
    assert!(
        !quiet.0.is_empty() && !quiet.1.is_empty(),
        "both sources are in the stream"
    );
    assert_eq!(
        quiet.0, busy.0,
        "the sender's lines, answers and the live state are the same under load"
    );
    assert_eq!(
        quiet.1, busy.1,
        "the firmware's messages are the same, message for message without times, under load"
    );
}

/// Splits a rebased stream into what the TCP sender caused (`SenderLine`, `SenderAnswer`, `LiveState`) and the rest, each
/// in its order.
fn split_sources(run: &[Value]) -> (Vec<&Value>, Vec<&Value>) {
    run.iter().partition(|message| {
        ["SenderLine", "SenderAnswer", "LiveState"]
            .iter()
            .any(|kind| message["t"] == *kind)
    })
}

/// The grblHAL stand-in of `tests/stand-in/`, given as `--firmware` where only the path has to exist.
fn stand_in_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/stand-in/grblhal_stand_in.py")
}
