//! Black-box acceptance tests of spec 8s5x (`specs/8s5x-gcode-panel/specification.md`) for `machsim-server`: criteria 8 to 13,
//! through a socket client and JSON lines only. Written by the tester from the criteria before the implementation was read.
//! Expected numbers are the spec's; the `L` times come from `machsim-core`'s parse of the fixture.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use machsim_core::stream::ServerMessage;
use machsim_core::stream::encode_server;
use machsim_core::{ClockRate, FirmwareEvent, parse_events};
use serde_json::Value;

use crate::support::{Client, Server, fixture, root, scratch, stand_in};

/// The 20 `L` numbers of criterion 4, in time order.
const LINE_MARKS: [u64; 20] = [
    7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 23, 24, 27, 28, 29, 30, 35,
];

/// The numbers the stand-in writes (it cannot draw G81 or G2, see the deviations of the implementer's report).
const STAND_IN_MARKS: [u64; 16] = [
    7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 27, 28, 30, 35,
];

fn value(message: &ServerMessage) -> Value {
    serde_json::from_str(&encode_server(message)).unwrap()
}

fn kind(v: &Value) -> &str {
    v["t"].as_str().unwrap_or("")
}

/// The `L` events of the fixture: (tick converted to ns, line).
fn l_events(name: &str) -> Vec<(u64, u64)> {
    let text = std::fs::read_to_string(root().join("tests/fixtures").join(name))
        .unwrap_or_else(|_| String::new());
    let text = if text.is_empty() {
        let mut s = String::new();
        std::io::Read::read_to_string(
            &mut flate2::read::GzDecoder::new(std::fs::File::open(fixture(name)).unwrap()),
            &mut s,
        )
        .unwrap();
        s
    } else {
        text
    };
    parse_events(&text, ClockRate::GRBLHAL_SIM)
        .unwrap()
        .into_iter()
        .filter_map(|e| match e {
            FirmwareEvent::Line { at, line } => Some((at.0, u64::from(line))),
            _ => None,
        })
        .collect()
}

fn time_of_line(name: &str, line: u64) -> u64 {
    l_events(name)
        .into_iter()
        .find(|(_, l)| *l == line)
        .unwrap_or_else(|| panic!("no L {line}"))
        .0
}

/// Reads messages until one of kind `t` arrives (inclusive) or the wait runs out.
fn until(client: &mut Client, t: &str, wait: Duration) -> Vec<Value> {
    let end = Instant::now() + wait;
    let mut seen = Vec::new();
    while Instant::now() < end {
        let Some(m) = client.read_within(Duration::from_millis(200)) else {
            continue;
        };
        let v = value(&m);
        let done = kind(&v) == t;
        seen.push(v);
        if done {
            break;
        }
    }
    seen
}

/// Messages until `Ended` arrives or the wait runs out.
fn all_messages_for(client: &mut Client, wait: Duration) -> Vec<Value> {
    let end = Instant::now() + wait;
    let mut seen = Vec::new();
    while Instant::now() < end {
        if let Some(m) = client.read_within(Duration::from_millis(200)) {
            let v = value(&m);
            let ended = kind(&v) == "Ended";
            seen.push(v);
            if ended {
                break;
            }
        }
    }
    seen
}

/// Hello, Program, State, Line 0 of the 3axis-lines recording; returns them.
fn start_of_lines_run(client: &mut Client) -> Vec<Value> {
    let mut out = Vec::new();
    let first = client.read();
    out.push(value(&first));
    // Program, State and Line 0 follow in that order (criterion 8).
    out.extend(until(client, "Line", Duration::from_secs(20)));
    out
}

/// Criterion 8: Hello with format 5 and `program` of 37 lines; one Program with the file; then State and Line 0.
/// `Speed max` and `Play` stream the 20 line numbers in order, each at its `L` time, then Ended.
#[test]
fn criterion_8_recorded_run_streams_program_and_line_marks() {
    let dir = scratch("tester-c08");
    let mut server = Server::recorded(&dir, "3axis-lines.events.txt.gz");
    let mut client = server.connect();
    let start = start_of_lines_run(&mut client);

    let hello = &start[0];
    assert_eq!(kind(hello), "Hello");
    assert_eq!(hello["format_version"], 16);
    assert_eq!(hello["program"]["lines"], 37);
    let controls = hello["controls"].to_string();
    assert!(controls.contains("SeekLine"), "controls: {controls}");

    let program = fixture_program_lines();
    // The Program message may come before State; find it in what was read.
    let program_msg = start
        .iter()
        .find(|v| kind(v) == "Program")
        .expect("a Program message before Line 0");
    assert_eq!(program_msg["first"], 1);
    let lines: Vec<String> = program_msg["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(lines, program);

    let zero = start.last().unwrap();
    assert_eq!(kind(zero), "Line");
    assert_eq!(zero["line"], 0);

    client.send_raw(r#"{"t":"Speed","factor":"max"}"#);
    client.send_raw(r#"{"t":"Play"}"#);
    let run = all_messages_for(&mut client, Duration::from_secs(120));
    assert!(
        run.iter().any(|v| kind(v) == "Ended"),
        "the run did not end"
    );

    let marks: Vec<&Value> = run.iter().filter(|v| kind(v) == "Line").collect();
    let numbers: Vec<u64> = marks.iter().map(|v| v["line"].as_u64().unwrap()).collect();
    assert_eq!(numbers, LINE_MARKS.to_vec());
    let times = l_events("3axis-lines.events.txt.gz");
    for (mark, (t, _)) in marks.iter().zip(&times) {
        assert_eq!(mark["at_ns"].as_u64().unwrap(), *t, "{mark}");
    }
}

fn fixture_program_lines() -> Vec<String> {
    std::fs::read_to_string(root().join("tests/fixtures/grblhal-3axis.nc"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Criterion 9: a 1 200-line program arrives in three Program messages (500, 500, 200) starting at 1, 501, 1001.
#[test]
fn criterion_9_long_program_is_split_in_messages_of_500() {
    let dir = scratch("tester-c09");
    let events = dir.join("long.txt");
    let program: Vec<String> = (1..=1200).map(|i| format!("G1 X{}", i % 97)).collect();
    let mut text = String::new();
    for (i, line) in program.iter().enumerate() {
        writeln!(text, "0 G {} {}", i + 1, line).unwrap();
    }
    // A recorded run needs at least one event: one step after the program block.
    text.push_str("800 S 1 0\n");
    std::fs::write(&events, text).unwrap();

    let mut server = Server::start(&dir, &["--events", events.to_str().unwrap()]);
    let mut client = server.connect();
    let messages = until(&mut client, "State", Duration::from_secs(30));
    let mut all = Vec::new();
    all.extend(messages);
    all.extend(all_messages_for(&mut client, Duration::from_secs(2)));
    let parts: Vec<&Value> = all.iter().filter(|v| kind(v) == "Program").collect();
    assert_eq!(parts.len(), 3, "{} Program messages", parts.len());
    assert_eq!(parts[0]["first"], 1);
    assert_eq!(parts[0]["lines"].as_array().unwrap().len(), 500);
    assert_eq!(parts[1]["first"], 501);
    assert_eq!(parts[1]["lines"].as_array().unwrap().len(), 500);
    assert_eq!(parts[2]["first"], 1001);
    assert_eq!(parts[2]["lines"].as_array().unwrap().len(), 200);
    let joined: Vec<String> = parts
        .iter()
        .flat_map(|p| p["lines"].as_array().unwrap().iter())
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(joined, program);
}

/// Criterion 10: `SeekLine 22` resets to the first `L 22`, positions end at 2, 2, 5 and `Line 22` follows; `SeekLine 8`
/// seeks to line 10; 36 and 0 are `no_motion`; 99 999 999, a missing line and a negative line are `bad_message`.
#[test]
fn criterion_10_seek_line_resets_to_the_first_marker_and_errors_are_typed() {
    let dir = scratch("tester-c10");
    let mut server = Server::recorded(&dir, "3axis-lines.events.txt.gz");
    let mut client = server.connect();
    let _ = start_of_lines_run(&mut client);

    let t22 = time_of_line("3axis-lines.events.txt.gz", 22);
    client.send_raw(r#"{"t":"SeekLine","line":22}"#);
    let got = until(&mut client, "Line", Duration::from_secs(30));
    let reset = got.iter().find(|v| kind(v) == "Reset").expect("Reset");
    assert_eq!(reset["at_ns"].as_u64().unwrap(), t22);
    let positions: Vec<&Value> = got.iter().filter(|v| kind(v) == "Position").collect();
    let last = positions.last().expect("positions after Reset");
    assert_eq!(last["at_ns"].as_u64().unwrap(), t22);
    for (axis, want) in ["x", "y", "z"].iter().zip([2.0, 2.0, 5.0]) {
        let got = last[*axis].as_f64().unwrap();
        assert!(
            (got - want).abs() <= 0.004 + 1e-9,
            "{axis} = {got} at line 22"
        );
    }
    let line22 = got.last().unwrap();
    assert_eq!(kind(line22), "Line");
    assert_eq!(line22["line"], 22);

    client.send_raw(r#"{"t":"SeekLine","line":8}"#);
    let got = until(&mut client, "Line", Duration::from_secs(30));
    let reset = got
        .iter()
        .find(|v| kind(v) == "Reset")
        .expect("Reset for line 8");
    assert_eq!(
        reset["at_ns"].as_u64().unwrap(),
        time_of_line("3axis-lines.events.txt.gz", 10)
    );
    assert_eq!(got.last().unwrap()["line"], 10);

    for bad in [
        r#"{"t":"SeekLine","line":36}"#,
        r#"{"t":"SeekLine","line":0}"#,
    ] {
        client.send_raw(bad);
        let got = until(&mut client, "Error", Duration::from_secs(10));
        let error = got.last().unwrap();
        assert_eq!(kind(error), "Error", "{bad}");
        assert_eq!(error["code"], "no_motion", "{bad}");
    }
    for bad in [
        r#"{"t":"SeekLine","line":99999999}"#,
        r#"{"t":"SeekLine"}"#,
        r#"{"t":"SeekLine","line":-1}"#,
    ] {
        client.send_raw(bad);
        let got = until(&mut client, "Error", Duration::from_secs(10));
        let error = got.last().unwrap();
        assert_eq!(kind(error), "Error", "{bad}");
        assert_eq!(error["code"], "bad_message", "{bad}");
    }

    // The run is not disturbed by the errors: a plain Seek to a time inside line 24 is followed by Line 24.
    let t24 = time_of_line("3axis-lines.events.txt.gz", 24);
    client.send_raw(&format!(r#"{{"t":"Seek","at_ns":{t24}}}"#));
    let got = until(&mut client, "Line", Duration::from_secs(30));
    assert!(got.iter().any(|v| kind(v) == "Reset"));
    assert_eq!(
        got.last().unwrap()["line"],
        24,
        "Line 24 after a Seek into it"
    );
}

/// Criterion 11: Pause while in line 29 sends no Line until Play; Seek to 0 and Play replays the same Line messages.
#[test]
fn criterion_11_pause_stops_line_messages_and_replay_is_identical() {
    let dir = scratch("tester-c11");
    let mut server = Server::recorded(&dir, "3axis-lines.events.txt.gz");
    let mut client = server.connect();
    let _ = start_of_lines_run(&mut client);

    let t29 = time_of_line("3axis-lines.events.txt.gz", 29);
    client.send_raw(&format!(r#"{{"t":"Seek","at_ns":{t29}}}"#));
    let _ = until(&mut client, "Line", Duration::from_secs(30));
    client.send_raw(r#"{"t":"Speed","factor":0.01}"#);
    client.send_raw(r#"{"t":"Play"}"#);
    std::thread::sleep(Duration::from_millis(500));
    client.send_raw(r#"{"t":"Pause"}"#);
    std::thread::sleep(Duration::from_millis(300));
    let _ = all_messages_for(&mut client, Duration::from_millis(300));
    let paused = all_messages_for(&mut client, Duration::from_secs(3));
    assert!(
        !paused.iter().any(|v| kind(v) == "Line"),
        "a Line arrived while paused: {paused:?}"
    );

    // Seek to 0 and Play, twice: the Line messages are the same both times.
    let mut replays = Vec::new();
    for _ in 0..2 {
        client.send_raw(r#"{"t":"Speed","factor":"max"}"#);
        client.send_raw(r#"{"t":"Seek","at_ns":0}"#);
        let _ = all_messages_for(&mut client, Duration::from_millis(500));
        client.send_raw(r#"{"t":"Play"}"#);
        let run = all_messages_for(&mut client, Duration::from_secs(120));
        assert!(run.iter().any(|v| kind(v) == "Ended"));
        replays.push(
            run.into_iter()
                .filter(|v| matches!(kind(v), "Line" | "Reset"))
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(replays[0], replays[1]);
    let numbers: Vec<u64> = replays[0]
        .iter()
        .filter(|v| kind(v) == "Line")
        .map(|v| v["line"].as_u64().unwrap())
        .collect();
    assert_eq!(numbers, LINE_MARKS.to_vec());
}

/// Criterion 12 (a): an event file with `L` lines and no program block: `Hello.program` is null, no `Program`, `SeekLine` listed.
/// (b): one without any `L`: `SeekLine` not listed, and a client that sends it gets `unsupported`.
#[test]
fn criterion_12_runs_without_program_or_markers_keep_the_old_stream() {
    let dir = scratch("tester-c12a");
    let mut decompressed = String::new();
    std::io::Read::read_to_string(
        &mut flate2::read::GzDecoder::new(
            std::fs::File::open(fixture("3axis-lines.events.txt.gz")).unwrap(),
        ),
        &mut decompressed,
    )
    .unwrap();
    let mut without_program = String::new();
    for line in decompressed.lines().filter(|l| !l.starts_with("0 G ")) {
        writeln!(without_program, "{line}").unwrap();
    }
    let file = dir.join("no-program.txt");
    std::fs::write(&file, without_program).unwrap();
    let mut server = Server::start(&dir, &["--events", file.to_str().unwrap()]);
    let mut client = server.connect();
    let hello = value(&client.read());
    assert!(hello["program"].is_null(), "{hello}");
    assert!(hello["controls"].to_string().contains("SeekLine"));
    let rest = all_messages_for(&mut client, Duration::from_secs(3));
    assert!(!rest.iter().any(|v| kind(v) == "Program"));
    drop(server);

    let dir = scratch("tester-c12b");
    let mut server = Server::recorded(&dir, "3axis-fast-a.events.txt.gz");
    let mut client = server.connect();
    let hello = value(&client.read());
    assert!(
        !hello["controls"].to_string().contains("SeekLine"),
        "{hello}"
    );
    client.send_raw(r#"{"t":"SeekLine","line":22}"#);
    let got = until(&mut client, "Error", Duration::from_secs(10));
    assert_eq!(got.last().unwrap()["code"], "unsupported");
}

/// Criterion 13: the live run with the stand-in: `Hello` with program of 37 lines, `Program`, then the `Line` messages as the
/// events arrive (the stand-in's list); `SeekLine` is not in controls and answers `unsupported`.
#[test]
fn criterion_13_live_run_streams_line_messages_and_refuses_seek() {
    let dir = scratch("tester-c13");
    let mut server = Server::live(&dir, "grblhal-3axis.nc", &stand_in());
    let mut client = server.connect();
    let hello = value(&client.read());
    assert_eq!(hello["source"], "live");
    assert_eq!(hello["program"]["lines"], 37);
    assert!(
        !hello["controls"].to_string().contains("SeekLine"),
        "{hello}"
    );
    client.send_raw(r#"{"t":"Start"}"#);
    let all = all_messages_for(&mut client, Duration::from_secs(1));
    let program = all.iter().find(|v| kind(v) == "Program");
    assert!(program.is_some(), "no Program message");
    let end = Instant::now() + Duration::from_secs(180);
    let mut numbers: Vec<u64> = all
        .iter()
        .filter(|v| kind(v) == "Line")
        .map(|v| v["line"].as_u64().unwrap())
        .collect();
    while Instant::now() < end && numbers.last() != Some(&35) {
        if let Some(m) = client.read_within(Duration::from_millis(200)) {
            let v = value(&m);
            if kind(&v) == "Line" {
                numbers.push(v["line"].as_u64().unwrap());
            }
        }
    }
    numbers.retain(|n| *n != 0);
    assert_eq!(numbers, STAND_IN_MARKS.to_vec());

    client.send_raw(r#"{"t":"SeekLine","line":22}"#);
    let got = until(&mut client, "Error", Duration::from_secs(10));
    assert_eq!(got.last().unwrap()["code"], "unsupported");
}
