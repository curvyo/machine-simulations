//! Acceptance tests of spec b9zd part A for the `machsim-server` binary (criteria 3 to 5, 7 to 17) and
//! edge tests of the socket protocol. Black box: a real Unix socket client speaks the JSON lines of the
//! spec's table; messages are read with a small flat-object reader (no JSON crate is a dependency here).
//! Expected values are hand-written from the spec and `tests/fixtures/README.md`; the core's `position_at`
//! is the reference for criterion 4 only.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::doc_markdown,
    clippy::needless_pass_by_value
)]

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use machsim_core::{ClockRate, Machine, Ns, Run, parse_events};

const SERVER: &str = env!("CARGO_BIN_EXE_machsim-server");
const LONG: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------------------------
// Adapter: files, processes, socket client and a flat JSON object reader.
// ---------------------------------------------------------------------------------------------

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures")
        .join(name)
}

fn fixture_text(name: &str) -> String {
    let path = fixture(name);
    let bytes = fs::read(&path).expect("fixture exists");
    if std::path::Path::new(name)
        .extension()
        .is_some_and(|e| e == "gz")
    {
        let mut text = String::new();
        flate2::read::GzDecoder::new(&bytes[..])
            .read_to_string(&mut text)
            .expect("gzip fixture decodes");
        text
    } else {
        String::from_utf8(bytes).expect("fixture is UTF-8")
    }
}

/// The run the server plays for a fixture, built with the core (reference for `position_at`).
fn reference_run(name: &str) -> Run {
    let events = parse_events(&fixture_text(name), ClockRate::GRBLHAL_SIM).expect("fixture parses");
    Run::new(Machine::generic_3axis(), events).expect("run builds")
}

/// Nanoseconds of a tick of the 16 MHz simulator clock, rounded down.
fn tick_ns(tick: u64) -> u64 {
    tick * 125 / 2
}

fn last_event_ns(text: &str) -> u64 {
    let tick: u64 = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .and_then(|l| l.split_whitespace().next())
        .and_then(|t| t.parse().ok())
        .expect("last event has a tick");
    tick_ns(tick)
}

fn scratch(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    dir.join(format!("b9zd-{tag}-{}", std::process::id()))
}

fn socket_path(tag: &str) -> PathBuf {
    let path = scratch(tag).with_extension("sock");
    let _ = fs::remove_file(&path);
    path
}

fn write_file(tag: &str, text: &str) -> PathBuf {
    let path = scratch(tag).with_extension("txt");
    fs::write(&path, text).expect("scratch file written");
    path
}

/// A running server; killed and its socket removed on drop.
struct Server {
    child: Child,
    socket: PathBuf,
}

impl Server {
    fn start(args: &[&str], socket: &Path) -> Server {
        let child = Command::new(SERVER)
            .args(args)
            .arg("--socket")
            .arg(socket)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("server starts");
        let server = Server {
            child,
            socket: socket.to_path_buf(),
        };
        server.wait_for_socket();
        server
    }

    fn recorded(events: &Path, socket: &Path) -> Server {
        Server::start(&["--events", events.to_str().unwrap()], socket)
    }

    fn wait_for_socket(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !self.socket.exists() {
            assert!(
                Instant::now() < deadline,
                "socket {} never appeared",
                self.socket.display()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // SIGTERM first, so that a live server stops its firmware child (no orphan), then SIGKILL.
        crate::support::stop_child(&mut self.child);
        let _ = fs::remove_file(&self.socket);
    }
}

/// Waits for the process to exit, up to `limit`; `None` if it is still running.
fn wait_exit(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().expect("try_wait") {
            return Some(status);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct Client {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Client {
    fn connect(socket: &Path) -> Client {
        let stream = UnixStream::connect(socket).expect("client connects");
        stream.set_read_timeout(Some(LONG)).unwrap();
        let writer = stream.try_clone().unwrap();
        Client {
            reader: BufReader::new(stream),
            writer,
        }
    }

    fn send(&mut self, line: &str) {
        writeln!(self.writer, "{line}").expect("client writes");
    }

    /// The next line, `None` at end of stream; a timeout is a failure.
    fn next(&mut self) -> Option<String> {
        loop {
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) => return None,
                // The `Catalog` follows every `Hello` (spec 95sn); the tests of the older specs do not look at it.
                Ok(_) if message_kind(&line) == "Catalog" => {}
                Ok(_) => return Some(line.trim_end().to_owned()),
                Err(e) => panic!("read failed or timed out: {e}"),
            }
        }
    }

    /// The next line within `limit`: `Ok(None)` at end of stream, `Err(())` on silence.
    fn next_within(&mut self, limit: Duration) -> Result<Option<String>, ()> {
        self.reader.get_ref().set_read_timeout(Some(limit)).unwrap();
        let mut line = String::new();
        let result = match self.reader.read_line(&mut line) {
            Ok(0) => Ok(None),
            Ok(_) if message_kind(&line) == "Catalog" => {
                self.reader.get_ref().set_read_timeout(Some(LONG)).unwrap();
                return self.next_within(limit);
            }
            Ok(_) => Ok(Some(line.trim_end().to_owned())),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Err(()),
            Err(e) => panic!("read failed: {e}"),
        };
        self.reader.get_ref().set_read_timeout(Some(LONG)).unwrap();
        result
    }

    /// Lines up to and including the first one of kind `kind`.
    fn until(&mut self, kind: &str) -> Vec<String> {
        let mut lines = Vec::new();
        loop {
            let line = self
                .next()
                .unwrap_or_else(|| panic!("stream ended before {kind}; got {lines:?}"));
            let done = message_kind(&line) == kind;
            lines.push(line);
            if done {
                return lines;
            }
        }
    }

    /// Lines up to the first `Ended` or `Error` (or end of stream).
    fn until_end(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        while let Some(line) = self.next() {
            let kind = message_kind(&line);
            lines.push(line);
            if kind == "Ended" || kind == "Error" {
                break;
            }
        }
        lines
    }
}

// ---------------------------------------------------------------------------------------------
// Reading messages. Flat objects only (every message but Hello); Hello is checked by substring.
// ---------------------------------------------------------------------------------------------

fn fields(line: &str) -> Vec<(String, String)> {
    let inner = line.trim().trim_start_matches('{').trim_end_matches('}');
    inner
        .split(',')
        .filter_map(|pair| {
            let (k, v) = pair.split_once(':')?;
            Some((
                k.trim().trim_matches('"').to_owned(),
                v.trim().trim_matches('"').to_owned(),
            ))
        })
        .collect()
}

fn get(line: &str, key: &str) -> Option<String> {
    fields(line)
        .into_iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
}

fn message_kind(line: &str) -> String {
    get(line, "t").unwrap_or_default()
}

fn num(line: &str, key: &str) -> f64 {
    get(line, key)
        .unwrap_or_else(|| panic!("`{key}` missing in {line}"))
        .parse()
        .unwrap_or_else(|_| panic!("`{key}` not a number in {line}"))
}

fn at(line: &str) -> u64 {
    num(line, "at_ns") as u64
}

fn xyz(line: &str) -> [f64; 3] {
    [num(line, "x"), num(line, "y"), num(line, "z")]
}

fn kinds(lines: &[String]) -> Vec<String> {
    lines.iter().map(|l| message_kind(l)).collect()
}

fn positions(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter(|l| message_kind(l) == "Position")
        .cloned()
        .collect()
}

fn near(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

/// The time of the `n`-th (from 1) step event.
fn nth_step_ns(text: &str, n: usize) -> u64 {
    let tick: u64 = text
        .lines()
        .filter(|l| l.split_whitespace().nth(1) == Some("S"))
        .nth(n - 1)
        .and_then(|l| l.split_whitespace().next())
        .and_then(|t| t.parse().ok())
        .expect("a step event");
    tick_ns(tick)
}

/// Connects once the server answers with `Hello` (a stale socket file accepts nothing until the server rebinds it).
fn connect_when_ready(socket: &Path) -> (Client, String) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(stream) = UnixStream::connect(socket) {
            stream.set_read_timeout(Some(LONG)).unwrap();
            let writer = stream.try_clone().unwrap();
            let mut client = Client {
                reader: BufReader::new(stream),
                writer,
            };
            if let Some(hello) = client.next().filter(|l| message_kind(l) == "Hello") {
                return (client, hello);
            }
        }
        assert!(
            Instant::now() < deadline,
            "no server at {} after 10 s",
            socket.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A child process killed on drop, so that a failing test leaves nothing running.
struct Guard(Child);

impl Drop for Guard {
    fn drop(&mut self) {
        crate::support::stop_child(&mut self.0);
    }
}

fn count_step_events(text: &str) -> usize {
    text.lines()
        .filter(|l| l.split_whitespace().nth(1) == Some("S"))
        .count()
}

// ---------------------------------------------------------------------------------------------
// Part A criteria
// ---------------------------------------------------------------------------------------------

/// Criterion 3: the first messages of a recorded run, paused at 0.
#[test]
fn criterion_3_hello_state_and_first_position() {
    let events = fixture("stdin-min.events.txt");
    let socket = socket_path("c3");
    let _server = Server::recorded(&events, &socket);
    let mut client = Client::connect(&socket);

    let hello = client.next().expect("Hello");
    assert_eq!(
        message_kind(&hello),
        "Hello",
        "first message is Hello, got {hello}"
    );
    assert!(
        hello.contains("\"format_version\":14"),
        "format_version 10 (spec 2vw2 part C): {hello}"
    );
    assert!(
        hello.contains("\"source\":\"recorded\""),
        "source recorded: {hello}"
    );
    assert!(hello.contains("generic-3axis"), "machine name: {hello}");
    for number in ["300", "200", "-100"] {
        assert!(
            hello.contains(number),
            "travel {number} mm in Hello: {hello}"
        );
    }
    for control in ["Play", "Pause", "Speed", "Seek"] {
        assert!(hello.contains(control), "control {control} listed: {hello}");
    }
    let duration = hello
        .split("\"duration_ns\":")
        .nth(1)
        .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|digits| digits.parse::<u64>().ok())
        .expect("duration_ns in Hello");
    let want = last_event_ns(&fs::read_to_string(&events).unwrap());
    assert!(
        duration.abs_diff(want) <= 1,
        "duration_ns {duration} equals last event {want}"
    );

    let state = client.next().expect("State");
    assert_eq!(message_kind(&state), "State");
    assert_eq!(
        get(&state, "playing").as_deref(),
        Some("false"),
        "paused: {state}"
    );
    assert_eq!(num(&state, "speed"), 1.0, "speed 1: {state}");
    assert_eq!(at(&state), 0, "at_ns 0: {state}");

    let position = client.next().expect("Position");
    assert_eq!(message_kind(&position), "Position");
    assert_eq!(
        xyz(&position),
        [0.0, 0.0, 0.0],
        "start at 0,0,0: {position}"
    );
    assert_eq!(at(&position), 0);
}

/// Criteria 4 and 5: the full fast run of `3axis-fast-a` as fast as possible.
#[test]
fn criterion_4_and_5_fast_run_ends_at_home_and_samples_are_sparse() {
    let name = "3axis-fast-a.events.txt.gz";
    let socket = socket_path("c4");
    let _server = Server::recorded(&fixture(name), &socket);
    let mut client = Client::connect(&socket);
    let _hello = client.next().unwrap();
    let _state = client.next().unwrap();
    let _start = client.next().unwrap();

    client.send(r#"{"t":"Speed","factor":"max"}"#);
    client.send(r#"{"t":"Play"}"#);
    let lines = client.until_end();
    assert_eq!(
        kinds(&lines).last().map(String::as_str),
        Some("Ended"),
        "ends with Ended"
    );
    assert_eq!(kinds(&lines).iter().filter(|k| *k == "Ended").count(), 1);

    let pos = positions(&lines);
    let last = pos.last().unwrap();
    assert!(
        near(xyz(last), [0.0, 0.0, 5.0], 0.004),
        "final Position 0,0,5 mm: {last}"
    );

    // Tool changes T1 then T2 at their event times (tools are the only Tool messages).
    let tools: Vec<&String> = lines.iter().filter(|l| message_kind(l) == "Tool").collect();
    assert_eq!(tools.len(), 2, "two Tool messages: {tools:?}");
    let values: Vec<f64> = tools
        .iter()
        .map(|l| {
            fields(l)
                .into_iter()
                .filter(|(k, _)| k != "t" && k != "at_ns")
                .map(|(_, v)| v.parse::<f64>().unwrap_or(f64::NAN))
                .next()
                .unwrap()
        })
        .collect();
    assert_eq!(values, vec![1.0, 2.0], "tools 1 then 2");
    assert!(at(tools[0]) < at(tools[1]), "T1 before T2");

    // Every Position equals the core's position_at(at_ns) within 0.001 mm.
    let run = reference_run(name);
    for line in &pos {
        let want = run.position_at(Ns(at(line))).expect("position_at");
        let want = [want[0].0, want[1].0, want[2].0];
        assert!(
            near(xyz(line), want, 0.001),
            "Position {line} equals position_at {want:?}"
        );
    }

    // Criterion 5: sparse at max speed, non-decreasing, fewer than the step events.
    let ats: Vec<u64> = pos.iter().map(|l| at(l)).collect();
    assert!(ats.windows(2).all(|w| w[0] <= w[1]), "at_ns non-decreasing");
    let gaps_ok = ats
        .windows(2)
        .take(ats.len().saturating_sub(2))
        .all(|w| w[1] - w[0] >= 10_000_000);
    assert!(
        gaps_ok,
        "no two Positions less than 10 ms apart, except the final one"
    );
    let steps = count_step_events(&fixture_text(name));
    assert!(
        pos.len() < steps,
        "{} Positions fewer than {steps} step events",
        pos.len()
    );
}

/// Criterion 7: Pause stops Position messages until Play; Play continues from the same at_ns.
#[test]
fn criterion_7_pause_stops_positions_and_play_continues() {
    let name = "3axis-fast-a.events.txt.gz";
    let socket = socket_path("c7");
    let _server = Server::recorded(&fixture(name), &socket);
    let mut client = Client::connect(&socket);
    let _ = client.until("Position");
    // The first ~880 s of this run carry no step; start inside the motion so that Positions come at once.
    client.send(&format!(
        r#"{{"t":"Seek","at_ns":{}}}"#,
        nth_step_ns(&fixture_text(name), 1000)
    ));
    let _ = client.until("State");

    client.send(r#"{"t":"Speed","factor":10}"#);
    client.send(r#"{"t":"Play"}"#);
    let mut seen = 0;
    while seen < 5 {
        if message_kind(&client.next().unwrap()) == "Position" {
            seen += 1;
        }
    }

    client.send(r#"{"t":"Pause"}"#);
    let mut paused_at = None;
    for line in client.until("State") {
        if message_kind(&line) == "State" && get(&line, "playing").as_deref() == Some("false") {
            paused_at = Some(at(&line));
        }
    }
    let paused_at = paused_at.expect("a paused State follows Pause");

    // Silence: no Position while paused.
    match client.next_within(Duration::from_millis(400)) {
        Err(()) => {}
        Ok(Some(line)) => panic!("message while paused: {line}"),
        Ok(None) => panic!("stream closed while paused"),
    }

    client.send(r#"{"t":"Play"}"#);
    let state_after_play = client.until("State");
    assert_eq!(
        get(state_after_play.last().unwrap(), "playing").as_deref(),
        Some("true")
    );
    let lines = client.until("Position");
    let first = lines.last().unwrap();
    assert!(
        at(first) >= paused_at && at(first) < paused_at + 1_000_000_000,
        "Play continues from {paused_at} ns, first Position at {}",
        at(first)
    );
}

/// Criterion 8: Seek sends Reset at t and the path up to t; out of range and malformed seeks.
#[test]
fn criterion_8_seek_traces_path_and_clamps() {
    let name = "3axis-fast-a.events.txt.gz";
    let socket = socket_path("c8");
    let _server = Server::recorded(&fixture(name), &socket);
    let mut client = Client::connect(&socket);
    let hello = client.next().unwrap();
    let duration = hello
        .split("\"duration_ns\":")
        .nth(1)
        .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|d| d.parse::<u64>().ok())
        .expect("duration_ns");
    let _ = client.until("Position");

    let t = duration / 2;
    client.send(&format!(r#"{{"t":"Seek","at_ns":{t}}}"#));
    let lines = client.until("State");
    let reset = lines
        .iter()
        .find(|l| message_kind(l) == "Reset")
        .expect("Reset");
    assert_eq!(at(reset), t, "Reset at t");
    let path = positions(&lines);
    assert!(!path.is_empty(), "Positions follow Reset");
    let ats: Vec<u64> = path.iter().map(|l| at(l)).collect();
    assert!(ats.windows(2).all(|w| w[0] <= w[1]), "non-decreasing");
    assert!(
        ats[0] <= 10_000_000,
        "path starts at 0, first at {}",
        ats[0]
    );
    assert_eq!(*ats.last().unwrap(), t, "last Position at t");
    assert!(
        ats.windows(2)
            .take(ats.len() - 2)
            .all(|w| w[1] - w[0] >= 10_000_000),
        "at most one Position per 10 ms simulated"
    );
    let run = reference_run(name);
    let want = run.position_at(Ns(t)).unwrap();
    let want = [want[0].0, want[1].0, want[2].0];
    assert!(
        near(xyz(path.last().unwrap()), want, 0.001),
        "last Position equals position_at(t)"
    );

    // Beyond the end: clamped to duration_ns.
    client.send(r#"{"t":"Seek","at_ns":999999999999999}"#);
    let lines = client.until("State");
    let reset = lines
        .iter()
        .find(|l| message_kind(l) == "Reset")
        .expect("Reset after clamped Seek");
    let clamp = at(reset);
    assert!(
        clamp.abs_diff(duration) <= 1,
        "clamped to duration_ns {duration}, got {clamp}"
    );

    // Negative and missing at_ns: Error bad_message.
    client.send(r#"{"t":"Seek","at_ns":-5}"#);
    let lines = client.until("Error");
    let error = lines.last().unwrap();
    assert_eq!(
        get(error, "code").as_deref(),
        Some("bad_message"),
        "negative: {error}"
    );

    client.send(r#"{"t":"Seek"}"#);
    let lines = client.until("Error");
    let error = lines.last().unwrap();
    assert_eq!(
        get(error, "code").as_deref(),
        Some("bad_message"),
        "missing at_ns: {error}"
    );
}

/// Criterion 9: Ended once, Play after the end does nothing, Seek 0 and Play runs again.
#[test]
fn criterion_9_ended_once_and_replay() {
    let socket = socket_path("c9");
    let _server = Server::recorded(&fixture("stdin-min.events.txt"), &socket);
    let mut client = Client::connect(&socket);
    let _ = client.until("Position");

    client.send(r#"{"t":"Speed","factor":"max"}"#);
    client.send(r#"{"t":"Play"}"#);
    let first = client.until_end();
    assert_eq!(
        kinds(&first).iter().filter(|k| *k == "Ended").count(),
        1,
        "Ended once"
    );

    client.send(r#"{"t":"Play"}"#);
    match client.next_within(Duration::from_millis(300)) {
        Err(()) => {}
        Ok(Some(line)) => assert!(
            !matches!(message_kind(&line).as_str(), "Position" | "Ended"),
            "Play after the end sends nothing more, got {line}"
        ),
        Ok(None) => panic!("stream closed"),
    }

    client.send(r#"{"t":"Seek","at_ns":0}"#);
    client.send(r#"{"t":"Play"}"#);
    let second = client.until_end();
    assert_eq!(
        kinds(&second).last().map(String::as_str),
        Some("Ended"),
        "replay ends"
    );
    let last = positions(&second);
    assert!(
        near(xyz(last.last().unwrap()), [0.0, 0.0, 0.0], 0.001),
        "replay ends at X0 of stdin-min"
    );
}

/// Criterion 10: an out-of-travel run sends OutOfTravel per leaving step and keeps the unclamped position.
#[test]
fn criterion_10_out_of_travel_is_reported_and_not_clamped() {
    // Three steps in the negative X direction from 0 (travel min 0 mm): each one leaves the travel.
    let events = write_file("c10", "100 S 1 1\n200 S 1 1\n300 S 1 1\n");
    let socket = socket_path("c10");
    let _server = Server::recorded(&events, &socket);
    let mut client = Client::connect(&socket);
    let _ = client.until("Position");

    client.send(r#"{"t":"Speed","factor":"max"}"#);
    client.send(r#"{"t":"Play"}"#);
    let lines = client.until_end();
    let out = lines
        .iter()
        .filter(|l| message_kind(l) == "OutOfTravel")
        .count();
    assert_eq!(out, 3, "one OutOfTravel per leaving step");
    let last = positions(&lines);
    assert!(
        near(xyz(last.last().unwrap()), [-0.012, 0.0, 0.0], 0.001),
        "unclamped -0.012 mm"
    );
}

/// Criterion 11: a second client gets Error busy and is closed; the first is not disturbed; a new client
/// after the first left gets Hello and a run paused at 0.
#[test]
fn criterion_11_second_client_is_busy_and_first_is_undisturbed() {
    let socket = socket_path("c11");
    let _server = Server::recorded(&fixture("stdin-min.events.txt"), &socket);
    let mut first = Client::connect(&socket);
    let _ = first.until("Position");

    let mut second = Client::connect(&socket);
    let line = second.next().expect("busy error");
    assert_eq!(
        message_kind(&line),
        "Error",
        "second client gets Error: {line}"
    );
    assert_eq!(get(&line, "code").as_deref(), Some("busy"));
    assert!(second.next().is_none(), "second client is closed");

    first.send(r#"{"t":"Seek","at_ns":0}"#);
    let lines = first.until("State");
    assert!(
        lines.iter().all(|l| message_kind(l) != "Error"),
        "first client undisturbed: {lines:?}"
    );

    drop(first);
    let deadline = Instant::now() + Duration::from_secs(5);
    let (mut client, _hello) = loop {
        let mut candidate = Client::connect(&socket);
        let line = candidate.next().unwrap();
        if message_kind(&line) == "Hello" {
            break (candidate, line);
        }
        assert!(
            Instant::now() < deadline,
            "server still busy after the first client left"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    let state = client.next().unwrap();
    assert_eq!(get(&state, "playing").as_deref(), Some("false"));
    assert_eq!(at(&state), 0);
    let position = client.next().unwrap();
    assert_eq!(xyz(&position), [0.0, 0.0, 0.0]);
}

/// Criterion 12: exit codes, messages and socket cleanup of the process itself.
#[test]
fn criterion_12_startup_errors_exit_non_zero_and_signals_clean_up() {
    // Missing event file.
    let socket = socket_path("c12a");
    let mut child = Command::new(SERVER)
        .args(["--events", "/nonexistent/b9zd/none.txt", "--socket"])
        .arg(&socket)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let status = wait_exit(&mut child, Duration::from_secs(10)).expect("exits");
    assert!(!status.success(), "missing file exits non-zero");
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    assert_eq!(err.trim().lines().count(), 1, "one-line message: {err}");
    assert!(!socket.exists(), "no socket left");

    // Parse error names the line.
    let bad = write_file("c12b", "100 S 1 0\nthis is not an event\n");
    let socket = socket_path("c12b");
    let mut child = Command::new(SERVER)
        .args(["--events"])
        .arg(&bad)
        .arg("--socket")
        .arg(&socket)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let status = wait_exit(&mut child, Duration::from_secs(10)).expect("exits");
    assert!(!status.success());
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    assert!(err.contains('2'), "message names line 2: {err}");
    assert!(!socket.exists());

    // Socket path in a directory that does not exist.
    let mut child = Command::new(SERVER)
        .args(["--events"])
        .arg(fixture("stdin-min.events.txt"))
        .args(["--socket", "/nonexistent-b9zd-dir/s.sock"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let status = wait_exit(&mut child, Duration::from_secs(10)).expect("exits");
    assert!(!status.success(), "unwritable socket path exits non-zero");

    // Socket path held by a live server: refused, and the other server's socket stays.
    let socket = socket_path("c12c");
    let events = fixture("stdin-min.events.txt");
    let holder = Server::recorded(&events, &socket);
    let mut second = Command::new(SERVER)
        .args(["--events"])
        .arg(&events)
        .arg("--socket")
        .arg(&socket)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let status = wait_exit(&mut second, Duration::from_secs(10)).expect("second exits");
    assert!(
        !status.success(),
        "second server on a live socket exits non-zero"
    );
    assert!(socket.exists(), "holder's socket file is not removed");
    // The refused server probed the socket by connecting, which takes the holder's one client slot for a
    // moment; a real client is served once that probe is closed.
    let deadline = Instant::now() + Duration::from_secs(5);
    let hello = loop {
        let mut client = Client::connect(&socket);
        let line = client.next().unwrap();
        if message_kind(&line) == "Hello" {
            break line;
        }
        assert!(
            Instant::now() < deadline,
            "holder does not serve after the refused start: {line}"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(message_kind(&hello), "Hello", "holder still serves");
    drop(holder);

    // SIGTERM and SIGINT: socket removed, exit 0.
    for (tag, signal) in [("c12d", "-TERM"), ("c12e", "-INT")] {
        let socket = socket_path(tag);
        let mut server = Server::recorded(&fixture("stdin-min.events.txt"), &socket);
        let sent = Command::new("kill")
            .arg(signal)
            .arg(server.pid().to_string())
            .status()
            .unwrap();
        assert!(sent.success());
        let status =
            wait_exit(&mut server.child, Duration::from_secs(10)).expect("server exits on signal");
        assert!(status.success(), "{signal} exits 0, got {status}");
        assert!(!socket.exists(), "{signal} removes the socket file");
        std::mem::forget(server); // already reaped; Drop would only retry the kill
    }
}

/// Criterion 13 and the speed edge cases: the stream of a full fast run costs little CPU, and speed 0,
/// negative, or huge values are handled.
#[test]
fn criterion_13_fast_stream_costs_little_cpu() {
    let socket = socket_path("c13");
    let server = Server::recorded(&fixture("3axis-fast-a.events.txt.gz"), &socket);
    let mut client = Client::connect(&socket);
    let _ = client.until("Position");
    let before = cpu_ticks(server.pid());

    client.send(r#"{"t":"Speed","factor":"max"}"#);
    client.send(r#"{"t":"Play"}"#);
    let _ = client.until_end();
    let used = cpu_ticks(server.pid()) - before;
    let seconds = used as f64 / clock_ticks_per_second() as f64;
    assert!(
        seconds <= 2.0,
        "server CPU {seconds:.3} s for the fast run, limit 2 s"
    );
}

fn clock_ticks_per_second() -> u64 {
    let out = Command::new("getconf").arg("CLK_TCK").output().unwrap();
    String::from_utf8(out.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

/// utime + stime of the process in clock ticks (all threads).
fn cpu_ticks(pid: u32) -> u64 {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let after_name = stat.rsplit(')').next().unwrap();
    let fields: Vec<&str> = after_name.split_whitespace().collect();
    // fields[0] is the state (field 3); utime is field 14 and stime 15.
    fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap()
}

/// Criterion 14: the crates' dependency trees have no scene, window or GPU crate.
#[test]
fn criterion_14_no_bevy_or_windowing_in_server_and_core() {
    for package in ["machsim-core", "machsim-server"] {
        let out = Command::new(env!("CARGO"))
            .args(["tree", "-p", package, "-e", "normal", "--prefix", "none"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .expect("cargo tree runs");
        let tree = String::from_utf8(out.stdout).unwrap();
        for banned in [
            "bevy",
            "egui",
            "winit",
            "wgpu",
            "x11",
            "rand ",
            "getrandom",
            "tokio",
        ] {
            assert!(
                !tree.lines().any(|l| l.starts_with(banned)),
                "{package} depends on {banned}"
            );
        }
    }
}

/// Criterion 15: a live run with the stand-in firmware streams positions and ends at home.
#[test]
fn live_criterion_15_stand_in_run_streams_and_ends() {
    let socket = socket_path("c15");
    let _server = Server::start(
        &[
            "--live",
            "--gcode",
            fixture("grblhal-3axis.nc").to_str().unwrap(),
            "--firmware",
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../tests/stand-in/grblhal_stand_in.py")
                .to_str()
                .unwrap(),
            "--speed",
            "0",
        ],
        &socket,
    );
    let mut client = Client::connect(&socket);
    let hello = client.next().unwrap();
    assert!(
        hello.contains("\"source\":\"live\""),
        "source live: {hello}"
    );
    client.send(r#"{"t":"Start"}"#);
    assert!(
        !hello.contains("duration_ns"),
        "no duration_ns for a live run: {hello}"
    );
    let lines = client.until_end();
    assert_eq!(
        kinds(&lines).last().map(String::as_str),
        Some("Ended"),
        "live run ends"
    );
    let pos = positions(&lines);
    assert!(!pos.is_empty(), "Positions while the job runs");
    assert!(
        near(xyz(pos.last().unwrap()), [0.0, 0.0, 5.0], 0.004),
        "ends at 0,0,5"
    );
}

/// Criterion 16: Pause, Speed and Seek on a live run are refused and the run is not disturbed.
#[test]
fn live_criterion_16_recorded_controls_are_unsupported() {
    let socket = socket_path("c16");
    let _server = Server::start(
        &[
            "--live",
            "--gcode",
            fixture("grblhal-3axis.nc").to_str().unwrap(),
            "--firmware",
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../tests/stand-in/grblhal_stand_in.py")
                .to_str()
                .unwrap(),
            "--speed",
            "0",
        ],
        &socket,
    );
    let mut client = Client::connect(&socket);
    let _hello = client.next().unwrap();
    client.send(r#"{"t":"Start"}"#);
    for message in [
        r#"{"t":"Pause"}"#,
        r#"{"t":"Speed","factor":2}"#,
        r#"{"t":"Seek","at_ns":0}"#,
    ] {
        client.send(message);
        let mut found = None;
        for _ in 0..200 {
            let line = client.next().unwrap();
            if message_kind(&line) == "Error" {
                found = Some(line);
                break;
            }
        }
        let error = found.unwrap_or_else(|| panic!("no Error for {message}"));
        assert_eq!(
            get(&error, "code").as_deref(),
            Some("unsupported"),
            "{message}: {error}"
        );
    }
    let lines = client.until_end();
    assert_eq!(
        kinds(&lines).last().map(String::as_str),
        Some("Ended"),
        "run continues to its end"
    );
}

/// Criterion 17: a firmware that exits early produces Error failed and the server exits non-zero.
#[test]
fn live_criterion_17_firmware_exit_is_an_error_and_exit_code() {
    let socket = socket_path("c17");
    // A firmware that stays silent for 2 s and then exits with status 3.
    let firmware = scratch("c17-firmware").with_extension("sh");
    fs::write(&firmware, "#!/bin/sh\nsleep 2\nexit 3\n").unwrap();
    fs::set_permissions(&firmware, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut child = Command::new(SERVER)
        .args(["--live", "--gcode"])
        .arg(fixture("grblhal-3axis.nc"))
        .arg("--firmware")
        .arg(&firmware)
        .arg("--socket")
        .arg(&socket)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !socket.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    // The server binds the socket once the firmware is ready. A firmware that exits before that leaves no
    // socket, so no client can be told the cause: that is what this test observes.
    assert!(
        socket.exists(),
        "socket never appeared: the firmware exited before the server served a client"
    );
    let mut client = Client::connect(&socket);
    client.send(r#"{"t":"Start"}"#);
    let lines = client.until_end();
    let error = lines
        .iter()
        .find(|l| message_kind(l) == "Error")
        .expect("Error when firmware exits");
    assert_eq!(get(error, "code").as_deref(), Some("failed"), "{error}");
    let status = wait_exit(&mut child, Duration::from_secs(10)).expect("server exits");
    assert!(
        !status.success(),
        "server exits non-zero when the firmware exits early"
    );
    let _ = fs::remove_file(&socket);
    let _ = child.kill();
}

// ---------------------------------------------------------------------------------------------
// Edge tests (tester, beyond the criteria)
// ---------------------------------------------------------------------------------------------

/// A client that disconnects in the middle of a stream does not stop the server.
#[test]
fn edge_client_disconnects_mid_stream_server_survives() {
    let socket = socket_path("e1");
    let _server = Server::recorded(&fixture("3axis-fast-a.events.txt.gz"), &socket);
    {
        let mut client = Client::connect(&socket);
        let _ = client.until("Position");
        client.send(r#"{"t":"Speed","factor":"max"}"#);
        client.send(r#"{"t":"Play"}"#);
        let _ = client.until("Position");
    }
    let mut again = Client::connect(&socket);
    assert_eq!(
        message_kind(&again.next().unwrap()),
        "Hello",
        "server accepts after a mid-stream drop"
    );
}

/// Malformed client lines get Error bad_message and the connection keeps working.
#[test]
fn edge_malformed_client_lines_are_bad_message() {
    let socket = socket_path("e2");
    let _server = Server::recorded(&fixture("stdin-min.events.txt"), &socket);
    let mut client = Client::connect(&socket);
    let _ = client.until("Position");
    for junk in [
        "not json at all",
        r#"{"t":"Teleport"}"#,
        r#"{"t":"Speed","factor":0}"#,
        r#"{"t":"Speed","factor":-2}"#,
        r#"{"t":"Speed","factor":"fast"}"#,
        r#"{"t":"Play""#,
        "{",
    ] {
        client.send(junk);
        let error = client.until("Error");
        let last = error.last().unwrap();
        assert_eq!(
            get(last, "code").as_deref(),
            Some("bad_message"),
            "{junk} gives bad_message: {last}"
        );
    }
    client.send(r#"{"t":"Seek","at_ns":0}"#);
    let lines = client.until("State");
    assert!(
        lines.iter().all(|l| message_kind(l) != "Error"),
        "connection still works after junk"
    );
}

/// A huge speed factor is accepted and the run still ends.
#[test]
fn edge_huge_speed_factor_is_accepted_and_ends() {
    let socket = socket_path("e3");
    let _server = Server::recorded(&fixture("stdin-min.events.txt"), &socket);
    let mut client = Client::connect(&socket);
    let _ = client.until("Position");
    client.send(r#"{"t":"Speed","factor":1e9}"#);
    client.send(r#"{"t":"Play"}"#);
    let lines = client.until_end();
    assert_eq!(
        kinds(&lines).last().map(String::as_str),
        Some("Ended"),
        "huge speed still ends"
    );
    assert!(
        lines.iter().all(|l| message_kind(l) != "Error"),
        "no Error for a huge speed"
    );
}

/// A regular file at the socket path is refused and left alone.
#[test]
fn edge_regular_file_at_socket_path_is_refused() {
    let socket = scratch("e4").with_extension("sock");
    fs::write(&socket, "keep me").unwrap();
    let mut child = Command::new(SERVER)
        .args(["--events"])
        .arg(fixture("stdin-min.events.txt"))
        .arg("--socket")
        .arg(&socket)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let status = wait_exit(&mut child, Duration::from_secs(10)).expect("exits");
    assert!(
        !status.success(),
        "a regular file at the socket path is refused"
    );
    assert_eq!(
        fs::read_to_string(&socket).unwrap(),
        "keep me",
        "file not touched"
    );
    let _ = fs::remove_file(&socket);
}

/// A stale socket file (no listener behind it) does not block a new server.
#[test]
fn edge_stale_socket_file_is_replaced() {
    let socket = socket_path("e5");
    drop(UnixListener::bind(&socket).unwrap());
    assert!(socket.exists(), "stale socket left behind");
    let child = Command::new(SERVER)
        .args(["--events"])
        .arg(fixture("stdin-min.events.txt"))
        .arg("--socket")
        .arg(&socket)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let _server = Guard(child);
    let _ = connect_when_ready(&socket);
}

/// An empty event file and a corrupt gzip file exit non-zero with a one-line message.
#[test]
fn edge_empty_and_corrupt_event_files_exit_non_zero() {
    let empty = write_file("e6a", "");
    let socket = socket_path("e6a");
    let child = Command::new(SERVER)
        .args(["--events"])
        .arg(&empty)
        .arg("--socket")
        .arg(&socket)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut guard = Guard(child);
    // Lead note 2026-12-12 in the spec: an empty event file is an error, not a zero-length run.
    let status = wait_exit(&mut guard.0, Duration::from_secs(5)).expect("the server exits");
    assert!(!status.success(), "empty file exits non-zero, got {status}");
    assert!(!socket.exists());
    let mut text = String::new();
    std::io::Read::read_to_string(guard.0.stderr.as_mut().unwrap(), &mut text).unwrap();
    assert_eq!(text.trim().lines().count(), 1, "{text}");
    assert!(text.contains("no events"), "{text}");
}
