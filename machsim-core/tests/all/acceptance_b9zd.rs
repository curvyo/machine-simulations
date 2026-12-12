//! Acceptance tests of spec b9zd part A for `machsim-core` (criteria 1, 2, 6, 9; the wire parts of 8 and 10).
//! Black box: the stream is driven through its JSON lines (`encode_*`, `decode_*`), the playback with a fake
//! wall clock passed in as `Ns`. Expected values are hand-written from the spec.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::doc_markdown
)]

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

use machsim_core::playback::Playback;
use machsim_core::stream::{
    ClientMessage, ServerMessage, decode_client, decode_server, encode_client, encode_server,
};
use machsim_core::{ClockRate, Machine, Ns, Run, parse_events};

// ---------------------------------------------------------------------------------------------
// Adapter.
// ---------------------------------------------------------------------------------------------

const ONE_60TH: u64 = 16_666_667; // 1/60 s in ns, rounded

fn fixture_text(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures")
        .join(name);
    let bytes = std::fs::read(path).expect("fixture exists");
    if std::path::Path::new(name)
        .extension()
        .is_some_and(|e| e == "gz")
    {
        let mut text = String::new();
        flate2::read::GzDecoder::new(&bytes[..])
            .read_to_string(&mut text)
            .unwrap();
        text
    } else {
        String::from_utf8(bytes).unwrap()
    }
}

fn recorded(name: &str) -> Playback {
    recorded_text(&fixture_text(name))
}

fn recorded_text(text: &str) -> Playback {
    let events = parse_events(text, ClockRate::GRBLHAL_SIM).expect("events parse");
    let run = Run::new(Machine::generic_3axis(), events).expect("run builds");
    Playback::recorded(&run).expect("playback builds")
}

fn client(json: &str) -> ClientMessage {
    decode_client(1, json)
        .expect("client line decodes")
        .expect("not blank")
}

fn wire(messages: &[ServerMessage]) -> Vec<String> {
    messages.iter().map(encode_server).collect()
}

fn value(line: &str) -> serde_json::Value {
    serde_json::from_str(line).expect("encoded line is JSON")
}

fn kind(line: &str) -> String {
    value(line)["t"].as_str().unwrap_or_default().to_owned()
}

fn positions(lines: &[String]) -> Vec<(u64, [f64; 3])> {
    lines
        .iter()
        .filter(|l| kind(l) == "Position")
        .map(|l| {
            let v = value(l);
            (
                v["at_ns"].as_u64().unwrap(),
                [
                    v["x"].as_f64().unwrap(),
                    v["y"].as_f64().unwrap(),
                    v["z"].as_f64().unwrap(),
                ],
            )
        })
        .collect()
}

/// One fixed-step run of the playback: `ticks` wall ticks of `wall` each, collecting the wire lines.
fn tick_for(playback: &mut Playback, ticks: usize, wall: u64) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..ticks {
        out.extend(wire(&playback.advance(Ns(wall))));
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Criterion 1: every message type round-trips and is one line.
// ---------------------------------------------------------------------------------------------

#[test]
fn criterion_1_every_server_message_round_trips_as_one_line() {
    // Message types from real runs (Hello, Position, State, Spindle, Coolant, Tool, Reset, Ended) and the
    // hand-written Error and OutOfTravel shapes of the spec table.
    let mut lines: Vec<String> = Vec::new();
    let mut stdin = recorded("stdin-min.events.txt");
    lines.push(encode_server(&stdin.hello()));
    lines.extend(wire(&stdin.begin()));
    lines.extend(wire(
        &stdin.handle(&client(r#"{"t":"Speed","factor":"max"}"#)),
    ));
    lines.extend(wire(&stdin.handle(&client(r#"{"t":"Play"}"#))));
    lines.extend(tick_for(&mut stdin, 200, 100_000_000));
    lines.extend(wire(&stdin.handle(&client(r#"{"t":"Seek","at_ns":0}"#))));
    let mut tooled = recorded("3axis-fast-a.events.txt.gz");
    lines.extend(wire(
        &tooled.handle(&client(r#"{"t":"Speed","factor":"max"}"#)),
    ));
    lines.extend(wire(&tooled.handle(&client(r#"{"t":"Play"}"#))));
    lines.extend(tick_for(&mut tooled, 3000, 100_000_000));
    // Steps that leave the travel (min 0 mm on X) produce OutOfTravel.
    let mut travel = recorded_text("100 S 1 1\n200 S 1 1\n300 S 1 1\n");
    lines.extend(wire(
        &travel.handle(&client(r#"{"t":"Speed","factor":"max"}"#)),
    ));
    lines.extend(wire(&travel.handle(&client(r#"{"t":"Play"}"#))));
    lines.extend(tick_for(&mut travel, 5, 100_000_000));
    lines.push(r#"{"t":"Error","code":"busy","text":"another client is connected"}"#.to_owned());

    let mut seen = BTreeSet::new();
    for line in &lines {
        assert!(!line.contains('\n'), "one line: {line}");
        let first = decode_server(1, line).unwrap_or_else(|e| panic!("decodes {line}: {e}"));
        let first = first.expect("not blank");
        let encoded = encode_server(&first);
        assert!(
            !encoded.contains('\n'),
            "encoded message is one line: {encoded}"
        );
        let second = decode_server(1, &encoded).unwrap().unwrap();
        assert_eq!(
            encode_server(&second),
            encoded,
            "encode of decode is stable"
        );
        assert_eq!(
            value(&encoded),
            value(line),
            "same message after a round trip: {line}"
        );
        seen.insert(kind(line));
    }
    for want in [
        "Hello",
        "Position",
        "Reset",
        "Spindle",
        "Coolant",
        "Tool",
        "OutOfTravel",
        "State",
        "Ended",
        "Error",
    ] {
        assert!(
            seen.contains(want),
            "message type {want} is covered; seen {seen:?}"
        );
    }
}

#[test]
fn criterion_1_every_client_message_round_trips() {
    for line in [
        r#"{"t":"Play"}"#,
        r#"{"t":"Pause"}"#,
        r#"{"t":"Speed","factor":0.1}"#,
        r#"{"t":"Speed","factor":"max"}"#,
        r#"{"t":"Seek","at_ns":123456789}"#,
    ] {
        let message = client(line);
        let encoded = encode_client(&message);
        assert!(!encoded.contains('\n'));
        assert_eq!(
            value(&encoded),
            value(line),
            "client message {line} round-trips"
        );
        assert_eq!(encode_client(&client(&encoded)), encoded);
    }
}

// ---------------------------------------------------------------------------------------------
// Criterion 2: bad lines are errors that name the line or the version, blank lines are ignored.
// ---------------------------------------------------------------------------------------------

#[test]
fn criterion_2_bad_lines_are_errors_that_name_the_cause() {
    let not_json = decode_server(3, "this is not json").expect_err("not JSON is an error");
    assert!(
        not_json.to_string().contains('3'),
        "names line 3: {not_json}"
    );

    let unknown = decode_server(4, r#"{"t":"Teleport","at_ns":1}"#).expect_err("unknown t");
    assert!(unknown.to_string().contains('4'), "names line 4: {unknown}");

    let missing =
        decode_server(5, r#"{"t":"Position","at_ns":1,"x":1.0,"y":2.0}"#).expect_err("missing z");
    assert!(missing.to_string().contains('5'), "names line 5: {missing}");

    let mut hello = value(&encode_server(&recorded("stdin-min.events.txt").hello()));
    // Format 2 since spec m585; a version 1 Hello is the other format now.
    hello["format_version"] = serde_json::json!(1);
    let other =
        decode_server(1, &hello.to_string()).expect_err("format_version 1 is not supported");
    let text = other.to_string();
    assert!(
        text.contains('2') && text.contains('1'),
        "names found and supported version: {text}"
    );

    assert!(
        decode_server(6, "").unwrap().is_none(),
        "blank line ignored"
    );
    assert!(
        decode_server(6, "   ").unwrap().is_none(),
        "blank line with spaces ignored"
    );
    assert!(
        decode_server(7, &"{".repeat(50_000)).is_err(),
        "huge garbage is an error, not a panic"
    );
    assert!(
        decode_client(8, "\u{0}\u{1}").is_err(),
        "control bytes are an error"
    );
}

// ---------------------------------------------------------------------------------------------
// Criterion 6: a 1/60 s wall tick advances simulated time by speed/60 s, and motion yields positions.
// ---------------------------------------------------------------------------------------------

#[test]
fn criterion_6_wall_ticks_advance_time_by_speed_and_motion_stays_smooth() {
    let name = "3axis-fast-a.events.txt.gz";
    let text = fixture_text(name);
    let start = {
        let tick: u64 = text
            .lines()
            .filter(|l| l.split_whitespace().nth(1) == Some("S"))
            .nth(999)
            .and_then(|l| l.split_whitespace().next())
            .and_then(|t| t.parse().ok())
            .expect("a step event");
        tick * 125 / 2
    };
    for speed in ["1", "0.1", "10"] {
        let mut playback = recorded(name);
        playback.begin();
        playback.handle(&client(&format!(r#"{{"t":"Speed","factor":{speed}}}"#)));
        playback.handle(&client(&format!(r#"{{"t":"Seek","at_ns":{start}}}"#)));
        playback.handle(&client(r#"{"t":"Play"}"#));
        let factor: f64 = speed.parse().unwrap();

        let mut ticks_with_position = 0;
        let mut previous = playback.now().0;
        for tick in 1..=60u64 {
            let lines = wire(&playback.advance(Ns(ONE_60TH)));
            let now = playback.now().0;
            let advanced = now - previous;
            let want_step = (factor * ONE_60TH as f64) as u64;
            assert!(
                advanced.abs_diff(want_step) <= 2,
                "speed {speed}: tick {tick} advanced {advanced} ns, want {want_step}"
            );
            previous = now;
            if !positions(&lines).is_empty() {
                ticks_with_position += 1;
            }
        }
        assert!(
            ticks_with_position >= 30,
            "speed {speed}: {ticks_with_position} of 60 ticks had a Position (need 30 or more per wall second)"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Criterion 9: Ended once; Play after the end does nothing; Seek 0 and Play repeat identical bytes.
// ---------------------------------------------------------------------------------------------

#[test]
fn criterion_9_end_once_and_replay_with_identical_bytes() {
    let name = "stdin-min.events.txt";
    let mut playback = recorded(name);
    playback.begin();
    playback.handle(&client(r#"{"t":"Speed","factor":10}"#));

    let play = wire(&playback.handle(&client(r#"{"t":"Play"}"#)));
    let mut first_run = play.clone();
    let mut ticks = 0;
    while playback.is_playing() {
        first_run.extend(tick_for(&mut playback, 1, ONE_60TH));
        ticks += 1;
        assert!(ticks < 100_000, "the run ends");
    }
    let ended = first_run.iter().filter(|l| kind(l) == "Ended").count();
    assert_eq!(ended, 1, "Ended exactly once");

    let after_end = wire(&playback.handle(&client(r#"{"t":"Play"}"#)));
    assert!(
        after_end
            .iter()
            .all(|l| kind(l) != "Position" && kind(l) != "Ended"),
        "Play after the end: {after_end:?}"
    );
    let idle = tick_for(&mut playback, 300, ONE_60TH);
    assert!(
        idle.iter().all(|l| kind(l) != "Position"),
        "nothing moves after the end"
    );

    wire(&playback.handle(&client(r#"{"t":"Seek","at_ns":0}"#)));
    let replay_start = wire(&playback.handle(&client(r#"{"t":"Play"}"#)));
    let mut second_run = replay_start.clone();
    let mut ticks = 0;
    while playback.is_playing() {
        second_run.extend(tick_for(&mut playback, 1, ONE_60TH));
        ticks += 1;
        assert!(ticks < 100_000, "the replay ends");
    }
    assert_eq!(
        first_run, second_run,
        "same fixture, commands, speed and fake clock: identical bytes"
    );
}

// ---------------------------------------------------------------------------------------------
// Criterion 8 (core side): a Seek beyond the end clamps to duration_ns.
// ---------------------------------------------------------------------------------------------

#[test]
fn criterion_8_seek_beyond_end_clamps_to_duration() {
    let mut playback = recorded("stdin-min.events.txt");
    let hello = value(&encode_server(&playback.hello()));
    let duration = hello["duration_ns"].as_u64().expect("duration_ns");
    playback.begin();
    let reset = wire(&playback.handle(&client(r#"{"t":"Seek","at_ns":999999999999999}"#)));
    let first = reset.iter().find(|l| kind(l) == "Reset").expect("Reset");
    assert_eq!(
        value(first)["at_ns"].as_u64(),
        Some(duration),
        "clamped to duration_ns"
    );
    assert_eq!(playback.now().0, duration, "playback clock at the end");
}
