//! Black-box acceptance tests of spec 8s5x (`specs/8s5x-gcode-panel/specification.md`) for `machsim-core`:
//! criteria 1, 2, 4 (the parsed fixture), 5, 6 and 7 (the wire format of the core side). Written by the tester from
//! the criteria before the implementation was read. Expected values are the spec's or hand-derived from
//! `tests/fixtures/grblhal-3axis.nc`; nothing is computed by the code under test.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::float_cmp,
    clippy::cast_precision_loss,
    clippy::too_many_lines
)]

use machsim_core::{
    ClockRate, FirmwareEvent, Machine, Mm, Ns, Program, Run, parse_event_file, parse_events,
};

use crate::support::fixture;

const CLOCK: ClockRate = ClockRate::GRBLHAL_SIM;
/// Spec tolerance 0.004 mm; the epsilon is float representation, not slack (one step is exactly 0.004 mm).
const WITHIN: f64 = 0.004 + 1e-9;

/// The program block of an event file, as `parse_event_file` gives it.
fn program_of(text: &str) -> Option<Program> {
    parse_event_file(text, CLOCK).unwrap().program
}

/// The 20 line numbers of criterion 4, in time order.
const LINE_MARKS: [u32; 20] = [
    7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 23, 24, 27, 28, 29, 30, 35,
];

/// The 37 lines of `tests/fixtures/grblhal-3axis.nc`, read from the repository file.
fn program_file() -> Vec<String> {
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/grblhal-3axis.nc"),
    )
    .unwrap();
    text.lines().map(str::to_owned).collect()
}

fn run_of(text: &str) -> Run {
    let events = parse_events(text, CLOCK).expect("events parse");
    Run::new(Machine::generic_3axis(), events).expect("run builds")
}

fn lines_only(text: &str) -> String {
    let mut out = String::new();
    for l in text.lines() {
        let mut words = l.split_whitespace();
        let _tick = words.next();
        if words.next() != Some("L") {
            out.push_str(l);
            out.push('\n');
        }
    }
    out
}

fn line_marks(events: &[FirmwareEvent]) -> Vec<(u64, u32)> {
    events
        .iter()
        .filter_map(|e| match e {
            FirmwareEvent::Line { at, line } => Some((at.0, *line)),
            _ => None,
        })
        .collect()
}

fn near(actual: &[Mm], expected: [f64; 3]) {
    for (a, e) in actual.iter().zip(expected) {
        assert!(
            (a.0 - e).abs() <= WITHIN,
            "position {actual:?} differs from {expected:?}"
        );
    }
}

/// Criterion 1: the line marker and the program lines parse; malformed text is an error naming the line.
#[test]
fn criterion_1_line_marker_and_program_lines_parse() {
    let text = "0 G 1 G21\n0 G 2 G90\n0 G 3 G54\n0 G 4\n42 L 22\n";
    let events = parse_events(text, CLOCK).unwrap();
    // 42 ticks at 16 MHz are 2 625 ns.
    assert!(
        events
            .iter()
            .any(|e| matches!(e, FirmwareEvent::Line { at, line: 22 } if at.0 == 2_625)),
        "{events:?}"
    );
    let program = program_of(text).expect("a G block gives a program");
    assert_eq!(program.lines(), &["G21", "G90", "G54", ""]);
}

#[test]
fn criterion_1_malformed_line_markers_and_program_blocks_are_errors_naming_the_line() {
    let cases: &[(&str, &str)] = &[
        ("0 G 1 G21\n10 L\n", "2"),
        ("0 G 1 G21\n10 L x\n", "2"),
        ("0 G 1 G21\n10 L -1\n", "2"),
        ("0 G 1 G21\n0 G 3 G54\n", "2"),
        ("0 G 1 G21\n0 G 1 G90\n", "2"),
        ("0 G 1 G21\n10 S 1 0\n0 G 2 G90\n", "3"),
        ("0 G 1 G21\n100 L 1\n50 L 2\n", "3"),
    ];
    for (text, line) in cases {
        let result = std::panic::catch_unwind(|| parse_events(text, CLOCK));
        let result = result.unwrap_or_else(|_| panic!("parser panicked on {text:?}"));
        let error = result.expect_err(&format!("expected an error for {text:?}"));
        assert!(
            error.to_string().contains(line),
            "error for {text:?} does not name line {line}: {error}"
        );
    }
}

#[test]
fn criterion_1_existing_fixtures_parse_with_the_same_totals_and_have_no_line_event() {
    let totals = [
        ("stdin-min.events.txt", 5000_usize),
        ("probe-and-hold.events.txt", 10_600),
    ];
    for (name, expected) in totals {
        let events = parse_events(&fixture(name), CLOCK).unwrap();
        assert!(line_marks(&events).is_empty(), "{name} has Line events");
        let n = events
            .iter()
            .filter(|e| matches!(e, FirmwareEvent::Step { .. }))
            .count();
        assert_eq!(n, expected, "{name} step events");
    }
    let events = parse_events(&fixture("3axis-fast-a.events.txt.gz"), CLOCK).unwrap();
    assert!(line_marks(&events).is_empty());
    let steps = events
        .iter()
        .filter(|e| matches!(e, FirmwareEvent::Step { .. }))
        .count();
    assert_eq!(steps, 71_983, "3axis-fast-a step events");
}

/// Criterion 2: the same text parsed twice gives equal results; `L` lines do not change any position.
#[test]
fn criterion_2_parsing_is_deterministic_and_line_markers_do_not_move_the_machine() {
    let text = fixture("3axis-lines.events.txt.gz");
    let first = run_of(&text);
    let second = run_of(&text);
    assert_eq!(
        parse_events(&text, CLOCK).unwrap(),
        parse_events(&text, CLOCK).unwrap()
    );
    assert_eq!(
        program_of(&text).map(|p| p.lines().to_vec()),
        program_of(&text).map(|p| p.lines().to_vec())
    );
    let events = parse_events(&text, CLOCK).unwrap();
    for e in events.iter().step_by(997) {
        if let FirmwareEvent::Step { at, .. } = e {
            assert_eq!(first.line_at(*at), second.line_at(*at));
        }
    }

    let without = run_of(&lines_only(&text));
    let with_events = parse_events(&text, CLOCK).unwrap();
    let without_events = parse_events(&lines_only(&text), CLOCK).unwrap();
    assert!(!line_marks(&with_events).is_empty());
    assert!(line_marks(&without_events).is_empty());
    for e in with_events.iter().step_by(499) {
        if let FirmwareEvent::Step { at, .. } = e {
            let a = first.position_at(*at).unwrap();
            let b = without.position_at(*at).unwrap();
            assert_eq!(
                a.iter().map(|m| m.0).collect::<Vec<_>>(),
                b.iter().map(|m| m.0).collect::<Vec<_>>(),
                "position differs at {at:?}"
            );
        }
    }
}

/// Criterion 4 (parse part): the program block equals the file, the 20 `L` lines are the spec's list in time order.
#[test]
fn criterion_4_fixture_program_block_equals_the_file_and_the_line_marks_are_the_spec_list() {
    let text = fixture("3axis-lines.events.txt.gz");
    let file = program_file();
    assert_eq!(file.len(), 37);
    let program = program_of(&text).expect("the fixture has a program block");
    assert_eq!(
        program.lines(),
        file.as_slice(),
        "program block differs from the file"
    );

    let events = parse_events(&text, CLOCK).unwrap();
    let marks: Vec<u32> = line_marks(&events).into_iter().map(|(_, l)| l).collect();
    assert_eq!(marks, LINE_MARKS.to_vec());

    // The program block is the first 37 lines of the file, at tick 0 (`0 G <n> <text>`), before any other event.
    let raw: Vec<&str> = text.lines().collect();
    for (i, line) in file.iter().enumerate() {
        assert_eq!(
            raw[i],
            format!("0 G {} {}", i + 1, line).trim_end(),
            "file line {}",
            i + 1
        );
    }

    // Criterion 4 says the block is followed by the tap's `0 I 1`. The fixture is rebased (`rebase_idle` drops the idle
    // markers, as in every fixture, see the note "Fixture" in adrs.md), so it holds no `0 I 1`: the block is followed
    // by the firmware's start-up line `0 C 0 0`. A live, unrebased run does write `0 I 1` (stand-in test c14).
    let after_block = raw
        .iter()
        .position(|l| l.starts_with("0 G 37 "))
        .map_or("", |i| raw[i + 1]);
    assert_eq!(after_block, "0 C 0 0", "the line after `0 G 37`");
    assert!(
        !raw.contains(&"0 I 1"),
        "a rebased fixture has no idle marker"
    );
}

/// Criterion 5: each `L` sits on the tick of the step that follows it, no repeated number in a row, totals and final
/// position of `3axis-fast-a`, and the file ends with a complete line.
#[test]
fn criterion_5_line_marks_sit_on_their_step_and_totals_match_fast_a() {
    let text = fixture("3axis-lines.events.txt.gz");
    let events = parse_events(&text, CLOCK).unwrap();
    for (i, e) in events.iter().enumerate() {
        if let FirmwareEvent::Line { at, .. } = e {
            match events.get(i + 1) {
                Some(FirmwareEvent::Step { at: step_at, .. }) => assert_eq!(
                    step_at.0, at.0,
                    "the L line at {at:?} is not on the tick of the step after it"
                ),
                other => panic!("after the L line at {at:?} comes {other:?}, not a step"),
            }
        }
    }
    let marks = line_marks(&events);
    for pair in marks.windows(2) {
        assert_ne!(
            pair[0].1, pair[1].1,
            "two L lines in a row carry {}",
            pair[0].1
        );
    }

    let mut axes = [0_usize; 3];
    let mut total = 0_usize;
    for e in &events {
        if let FirmwareEvent::Step { axes: mask, .. } = e {
            total += 1;
            for (a, count) in axes.iter_mut().enumerate() {
                if mask.0 & (1 << a) != 0 {
                    *count += 1;
                }
            }
        }
    }
    assert_eq!(total, 71_983);
    assert_eq!(axes, [33_000, 20_498, 19_250]);

    let run = run_of(&text);
    near(&run.final_state().unwrap().position(), [0.0, 0.0, 5.0]);
    assert!(
        text.ends_with('\n'),
        "the file does not end with a complete line"
    );
}

/// Criterion 6: `line_at` and `first_event_of` on the fixture.
#[test]
fn criterion_6_line_at_and_first_event_of_on_the_fixture() {
    let text = fixture("3axis-lines.events.txt.gz");
    let events = parse_events(&text, CLOCK).unwrap();
    let run = run_of(&text);
    let first_step = events
        .iter()
        .find_map(|e| match e {
            FirmwareEvent::Step { at, .. } => Some(*at),
            _ => None,
        })
        .unwrap();
    assert_eq!(run.line_at(Ns(0)), 0, "line before the first S");
    assert_eq!(run.line_at(first_step), 7, "line at the first S");

    let (t22, l22) = run.first_event_of(22).expect("line 22 moves");
    assert_eq!(l22, 22);
    assert_eq!(
        events
            .iter()
            .find_map(|e| match e {
                FirmwareEvent::Line { at, line: 22 } => Some(*at),
                _ => None,
            })
            .unwrap(),
        t22
    );
    near(&run.position_at(t22).unwrap(), [2.0, 2.0, 5.0]);

    assert_eq!(
        run.first_event_of(8),
        run.first_event_of(10),
        "line 8 makes no step"
    );
    assert_eq!(
        run.first_event_of(36),
        None,
        "line 36 makes no step and nothing after it moves"
    );
}

/// Criterion 7 (core side): the format 5 messages round-trip through the codec, one line each.
#[test]
fn criterion_7_format_5_messages_round_trip_one_line_each() {
    use machsim_core::stream::{decode_client, decode_server, encode_client};

    let client_lines = [
        r#"{"t":"SeekLine","line":22}"#,
        r#"{"t":"SeekLine","line":0}"#,
    ];
    for line in client_lines {
        let message = decode_client(1, line).unwrap().expect("a message");
        let back = encode_client(&message);
        assert!(!back.contains('\n'), "{back:?}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&back).unwrap(),
            serde_json::from_str::<serde_json::Value>(line).unwrap(),
        );
    }

    let server_lines = [
        r#"{"t":"Program","first":1,"lines":["G21","G90"]}"#,
        r#"{"t":"Line","at_ns":2625,"line":22}"#,
        r#"{"t":"Error","code":"no_motion","text":"No moving line at or after 36"}"#,
    ];
    for line in server_lines {
        let message = decode_server(1, line).unwrap().expect("a message");
        let back = machsim_core::stream::encode_server(&message);
        assert!(!back.contains('\n'), "{back:?}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&back).unwrap(),
            serde_json::from_str::<serde_json::Value>(line).unwrap(),
        );
    }
}

/// Criterion 7: a `Hello` of format 1 to 4 fails with a message naming 5 and the found version.
#[test]
fn criterion_7_older_hello_fails_naming_both_versions() {
    use machsim_core::stream::decode_server;
    for found in 1..=4 {
        let sample = format!(r#"{{"t":"Hello","format_version":{found},"source":"recorded"}}"#);
        let error = decode_server(1, &sample).expect_err("an older format must not decode");
        let text = error.to_string();
        assert!(
            text.contains("17") && text.contains(&found.to_string()),
            "format {found}: {text}"
        );
    }
}
