//! Acceptance tests of spec w51j, criteria 1-14 (Part A), written from the specification.
//! Expected values are hand-written from the spec and `tests/fixtures/README.md`, never computed
//! by the code under test. Everything that names the crate's API is in the adapter section below.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::io::Read;
use std::path::PathBuf;
use std::process::Command;

use machsim_core::{
    ApplyError, Axis, AxisConfig, ClockRate, FirmwareEvent, Machine, MachineError, MachineState,
    Mm, Ns, OutOfTravel, ParseError, ParseErrorKind, Run, RunError, Steps, StepsPerMm, Ticks,
    ToolNumber, parse_events,
};

// ---------------------------------------------------------------------------------------------
// Adapter: the only place that names the crate's API. Each helper maps one spec sentence to calls.
// ---------------------------------------------------------------------------------------------

fn tick_to_ns(tick: u64) -> u64 {
    Ticks(tick).to_ns(ClockRate::GRBLHAL_SIM).0
}

fn parse(text: &str) -> Result<Vec<FirmwareEvent>, String> {
    parse_events(text, ClockRate::GRBLHAL_SIM).map_err(|e| e.to_string())
}

fn parse_ok(text: &str) -> Vec<FirmwareEvent> {
    parse(text).expect("event text parses")
}

/// Applies one event; `Err` carries the error text, `Ok` the out-of-travel reports of that step.
fn apply(state: &mut MachineState, event: &FirmwareEvent) -> Result<Vec<OutOfTravel>, String> {
    state.apply(event).map_err(|e| e.to_string())
}

fn apply_all(state: &mut MachineState, events: &[FirmwareEvent]) {
    for event in events {
        apply(state, event).expect("event applies");
    }
}

fn new_state() -> MachineState {
    MachineState::new(&Machine::generic_3axis())
}

fn new_run(events: Vec<FirmwareEvent>) -> Run {
    Run::new(Machine::generic_3axis(), events).expect("run builds")
}

/// Position in mm as (x, y, z).
fn xyz(state: &MachineState) -> (f64, f64, f64) {
    let p = state.position();
    (p[0].0, p[1].0, p[2].0)
}

/// Position of a run at time `t`, in mm as (x, y, z).
fn run_xyz(run: &Run, t: u64) -> (f64, f64, f64) {
    let p = run.position_at(Ns(t)).expect("position_at succeeds");
    (p[0].0, p[1].0, p[2].0)
}

fn ns(value: Ns) -> u64 {
    value.0
}

/// For a step event: (axis bits, negative bits). `None` for every other event.
fn step_signature(event: &FirmwareEvent) -> Option<(u8, u8)> {
    match event {
        FirmwareEvent::Step { axes, negative, .. } => Some((axes.0, negative.0)),
        _ => None,
    }
}

fn is_step(event: &FirmwareEvent) -> bool {
    step_signature(event).is_some()
}

fn step_count(events: &[FirmwareEvent]) -> usize {
    events.iter().filter(|e| is_step(e)).count()
}

/// Per-axis totals of step events (every axis bit set counts one step), indexed X, Y, Z.
fn axis_totals(events: &[FirmwareEvent]) -> [u64; 3] {
    let mut totals = [0_u64; 3];
    for (axes, _) in events.iter().filter_map(step_signature) {
        for (i, total) in totals.iter_mut().enumerate() {
            if axes & (1 << i) != 0 {
                *total += 1;
            }
        }
    }
    totals
}

fn tool_changes(events: &[FirmwareEvent]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|e| match e {
            FirmwareEvent::ToolChanged { tool, .. } => Some(tool.0),
            _ => None,
        })
        .collect()
}

/// True when the error text names the 1-based physical line `line` as a whole number.
fn names_line(error: &str, line: usize) -> bool {
    error
        .split(|c: char| !c.is_ascii_digit())
        .any(|token| token == line.to_string())
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures")
        .join(name)
}

fn fixture_text(name: &str) -> String {
    std::fs::read_to_string(fixture_path(name)).expect("fixture readable")
}

fn fixture_gz_text(name: &str) -> String {
    let file = std::fs::File::open(fixture_path(name)).expect("fixture readable");
    let mut text = String::new();
    flate2::read::GzDecoder::new(file)
        .read_to_string(&mut text)
        .expect("gzip fixture decodes");
    text
}

/// `count` step lines with the given axis and direction bits, 16 ticks apart from `start_tick`.
fn step_lines(start_tick: u64, count: u64, axis_bits: u8, dir_bits: u8) -> String {
    let mut text = String::new();
    for i in 0..count {
        writeln!(text, "{} S {axis_bits} {dir_bits}", start_tick + i * 16)
            .expect("writing to a String cannot fail");
    }
    text
}

/// Every position component within `tolerance` (mm) of `expected`.
fn assert_xyz(actual: (f64, f64, f64), expected: (f64, f64, f64), tolerance: f64) {
    assert!(
        (actual.0 - expected.0).abs() <= tolerance
            && (actual.1 - expected.1).abs() <= tolerance
            && (actual.2 - expected.2).abs() <= tolerance,
        "position {actual:?}, expected {expected:?} within {tolerance} mm"
    );
}

const X: u8 = 0b001;
const Z: u8 = 0b100;

// ---------------------------------------------------------------------------------------------
// Criterion 1: tick to ns at 16 MHz
// ---------------------------------------------------------------------------------------------

#[test]
fn c01_tick_to_ns_at_16_mhz_for_the_spec_values() {
    assert_eq!(tick_to_ns(0), 0);
    assert_eq!(tick_to_ns(1), 62);
    assert_eq!(tick_to_ns(16), 1000);
    assert_eq!(tick_to_ns(16_869_819_941), 1_054_363_746_312);
}

#[test]
fn c01_tick_to_ns_has_no_overflow_above_2_pow_34() {
    assert_eq!(tick_to_ns(1 << 34), 1_073_741_824_000);
    assert_eq!(tick_to_ns((1 << 34) + 1), 1_073_741_824_062);
    assert_eq!(tick_to_ns(1 << 40), 68_719_476_736_000);
    assert_eq!(tick_to_ns(1 << 50), 70_368_744_177_664_000);
}

// ---------------------------------------------------------------------------------------------
// Criterion 2: parser yields the events of the spec lines
// ---------------------------------------------------------------------------------------------

#[test]
fn c02_step_line_yields_positive_x_step_at_expected_ns() {
    let events = parse_ok("291898128 S 1 0\n");
    assert_eq!(events.len(), 1);
    match &events[0] {
        FirmwareEvent::Step { at, axes, negative } => {
            assert_eq!(ns(*at), 18_243_633_000);
            assert_eq!(axes.0, X);
            assert_eq!(negative.0, 0, "no negative axis");
        }
        other => panic!("expected a Step, got {other:?}"),
    }
}

#[test]
fn c02_step_line_with_direction_bit_yields_negative_z() {
    let events = parse_ok("100 S 5 4\n");
    match &events[0] {
        FirmwareEvent::Step { axes, negative, .. } => {
            assert_eq!(axes.0, X | Z, "axes {{X, Z}}");
            assert_eq!(negative.0, Z, "Z negative, X positive");
        }
        other => panic!("expected a Step, got {other:?}"),
    }
}

#[test]
fn c02_spindle_coolant_and_tool_lines_yield_given_values() {
    let events = parse_ok("1 M 1 0 12000\n2 C 1 0\n3 T 2\n");
    match &events[0] {
        FirmwareEvent::Spindle { on, ccw, s, .. } => {
            assert!(*on);
            assert!(!*ccw);
            assert_eq!(s.0, 12_000_000);
        }
        other => panic!("expected Spindle, got {other:?}"),
    }
    match &events[1] {
        FirmwareEvent::Coolant { flood, mist, .. } => {
            assert!(*flood);
            assert!(!*mist);
        }
        other => panic!("expected Coolant, got {other:?}"),
    }
    match &events[2] {
        FirmwareEvent::ToolChanged { tool, .. } => assert_eq!(tool.0, 2),
        other => panic!("expected ToolChanged, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------------------------
// Criterion 3: malformed input is an error naming the line, never a panic; blank lines ignored
// ---------------------------------------------------------------------------------------------

fn bad_line_is_named(bad: &str) {
    let text = format!("10 T 1\n20 T 1\n{bad}\n");
    let error = parse(&text).expect_err("malformed line must be rejected");
    assert!(
        names_line(&error, 3),
        "error for {bad:?} must name line 3, got {error:?}"
    );
}

#[test]
fn c03_unknown_tag_is_an_error_naming_the_line() {
    bad_line_is_named("30 Q 1 0");
}

#[test]
fn c03_missing_field_is_an_error_naming_the_line() {
    bad_line_is_named("30 S 1");
}

#[test]
fn c03_non_number_is_an_error_naming_the_line() {
    bad_line_is_named("30 S x 0");
}

#[test]
fn c03_step_mask_zero_is_an_error_naming_the_line() {
    bad_line_is_named("30 S 0 0");
}

#[test]
fn c03_tick_smaller_than_previous_is_an_error_naming_the_line() {
    let error = parse("100 T 1\n50 T 2\n").expect_err("decreasing tick must be rejected");
    assert!(
        names_line(&error, 2),
        "error must name line 2, got {error:?}"
    );
}

#[test]
fn c03_blank_lines_are_ignored() {
    let events = parse_ok("\n   \n1 T 1\n\n2 T 2\n\n");
    assert_eq!(tool_changes(&events), vec![1, 2]);
}

// ---------------------------------------------------------------------------------------------
// Criterion 4: equal ticks keep the order of the file
// ---------------------------------------------------------------------------------------------

#[test]
fn c04_equal_ticks_keep_file_order() {
    let events = parse_ok("7 T 1\n7 T 2\n7 M 1 0 100\n7 T 3\n");
    assert_eq!(events.len(), 4);
    assert!(matches!(events[0], FirmwareEvent::ToolChanged { .. }));
    assert!(matches!(events[1], FirmwareEvent::ToolChanged { .. }));
    assert!(matches!(events[2], FirmwareEvent::Spindle { .. }));
    assert!(matches!(events[3], FirmwareEvent::ToolChanged { .. }));
    assert_eq!(tool_changes(&events), vec![1, 2, 3]);
}

// ---------------------------------------------------------------------------------------------
// Criterion 5: position of the generic-3axis machine follows signed steps
// ---------------------------------------------------------------------------------------------

#[test]
fn c05_2500_positive_x_steps_are_10_mm_then_back_to_zero() {
    let mut state = new_state();

    let forward = parse_ok(&step_lines(16, 2500, X, 0));
    apply_all(&mut state, &forward);
    let (x, y, z) = xyz(&state);
    assert!(
        (x - 10.0).abs() <= 0.001,
        "X after 2500 positive steps is {x}, expected 10.000"
    );
    assert_eq!((y, z), (0.0, 0.0), "Y and Z stay 0");

    let back = parse_ok(&step_lines(16 * 2501, 2500, X, X));
    apply_all(&mut state, &back);
    let (x, _, _) = xyz(&state);
    assert!(
        x.abs() <= 0.001,
        "X after 2500 negative steps is {x}, expected 0"
    );
}

// ---------------------------------------------------------------------------------------------
// Criterion 6: a step on an axis the machine lacks is an error and changes nothing
// ---------------------------------------------------------------------------------------------

#[test]
fn c06_step_on_missing_axis_is_an_error_and_changes_nothing() {
    let mut state = new_state();
    apply_all(&mut state, &parse_ok("16 S 1 0\n"));
    let before = xyz(&state);

    let bad = parse_ok("32 S 8 0\n");
    let result = apply(&mut state, &bad[0]);
    assert!(
        result.is_err(),
        "mask bit 3 on a 3-axis machine must be an error"
    );
    assert_eq!(xyz(&state), before, "a rejected step changes no position");
}

// ---------------------------------------------------------------------------------------------
// Criterion 7: out of travel is reported, the step still counts, a return is not reported
// ---------------------------------------------------------------------------------------------

#[test]
fn c07_negative_step_below_zero_reports_out_of_travel_and_still_counts() {
    let mut state = new_state();

    let reports = apply(&mut state, &parse_ok("16 S 1 1\n")[0]).expect("step applies");
    assert_eq!(reports.len(), 1, "exactly one out-of-travel report");
    assert_eq!(reports[0].axis.0, 0, "axis X");
    assert!((reports[0].position.0 - (-0.004)).abs() <= 1e-6);
    assert!(
        (xyz(&state).0 - (-0.004)).abs() <= 1e-6,
        "the step is counted, not clamped"
    );

    let back = apply(&mut state, &parse_ok("32 S 1 0\n")[0]).expect("step applies");
    assert!(
        back.is_empty(),
        "a step back inside the travel is not reported"
    );
    assert!(xyz(&state).0.abs() <= 1e-6);
}

#[test]
fn c07_positive_steps_beyond_300_mm_report_out_of_travel() {
    let mut state = new_state();
    let forward = parse_ok(&step_lines(16, 75_000, X, 0));
    let mut reports = 0;
    for event in &forward {
        reports += apply(&mut state, event).expect("applies").len();
    }
    assert_eq!(reports, 0, "300.000 mm is the travel limit itself, inside");
    let beyond = apply(&mut state, &parse_ok("1200016 S 1 0\n")[0]).expect("applies");
    assert_eq!(beyond.len(), 1, "300.004 mm is beyond the limit");
    assert!(
        (xyz(&state).0 - 300.004).abs() <= 1e-6,
        "the step still counts"
    );
}

// ---------------------------------------------------------------------------------------------
// Criterion 8: position_at(t) is the position after the last step with at <= t
// ---------------------------------------------------------------------------------------------

#[test]
fn c08_position_at_is_position_after_last_step_at_or_before_t() {
    // Steps at 1000 ns (X +1), 2000 ns (X +1), 3000 ns (X -1).
    let run = new_run(parse_ok("16 S 1 0\n32 S 1 0\n48 S 1 1\n"));

    let at = |t: u64| run_xyz(&run, t);
    assert_eq!(
        at(0),
        (0.0, 0.0, 0.0),
        "before the first step: start position"
    );
    assert_eq!(at(999), (0.0, 0.0, 0.0));
    assert!((at(1000).0 - 0.004).abs() <= 1e-9);
    assert!((at(1999).0 - 0.004).abs() <= 1e-9);
    assert!((at(2000).0 - 0.008).abs() <= 1e-9);
    assert!((at(2999).0 - 0.008).abs() <= 1e-9);
    assert!((at(3000).0 - 0.004).abs() <= 1e-9);
    assert!(
        (at(u64::MAX).0 - 0.004).abs() <= 1e-9,
        "after the last step: final position"
    );
}

// ---------------------------------------------------------------------------------------------
// Criterion 9: fixture stdin-min
// ---------------------------------------------------------------------------------------------

#[test]
fn c09_stdin_min_fixture_has_5000_x_steps_and_ends_at_zero() {
    let events = parse_ok(&fixture_text("stdin-min.events.txt"));
    assert_eq!(
        events.len(),
        5006,
        "5000 steps plus 6 coolant and spindle lines"
    );

    let steps: Vec<(u8, u8)> = events.iter().filter_map(step_signature).collect();
    assert_eq!(steps.len(), 5000);
    assert!(steps.iter().all(|(axes, _)| *axes == X), "all steps on X");
    let positive = steps.iter().filter(|(_, neg)| *neg == 0).count();
    assert_eq!(positive, 2500, "2500 positive");
    assert_eq!(steps.len() - positive, 2500, "2500 negative");

    let kinds: Vec<char> = events
        .iter()
        .filter(|e| !is_step(e))
        .map(|e| match e {
            FirmwareEvent::Coolant { .. } => 'C',
            FirmwareEvent::Spindle { .. } => 'M',
            FirmwareEvent::Power { .. } => 'Q',
            FirmwareEvent::ToolChanged { .. } => 'T',
            FirmwareEvent::Mounted { .. } => 'U',
            FirmwareEvent::Step { .. } => 'S',
            FirmwareEvent::Idle { .. } => 'I',
            FirmwareEvent::Probe { .. } => 'P',
            FirmwareEvent::Line { .. } => 'L',
            FirmwareEvent::Alarm { .. } => 'A',
            FirmwareEvent::FaultPoint { .. } => 'F',
            FirmwareEvent::Inputs { .. } => 'N',
            FirmwareEvent::State { .. } => 'R',
            FirmwareEvent::Homed { .. } => 'H',
            FirmwareEvent::PowerCut { .. } => 'O',
            FirmwareEvent::Message { .. } => 'W',
        })
        .collect();
    assert_eq!(
        kinds,
        vec!['C', 'M', 'M', 'C', 'M', 'C'],
        "the 6 other lines in file order"
    );

    let mut state = new_state();
    apply_all(&mut state, &events);
    assert!(xyz(&state).0.abs() <= 1e-6, "final X is 0");
}

// ---------------------------------------------------------------------------------------------
// Criterion 10: fixture 3axis-fast-a
// ---------------------------------------------------------------------------------------------

#[test]
fn c10_3axis_fast_a_totals_final_position_and_tool_order() {
    let events = parse_ok(&fixture_gz_text("3axis-fast-a.events.txt.gz"));
    assert_eq!(step_count(&events), 71_983, "step event count");
    assert_eq!(
        axis_totals(&events),
        [33_000, 20_498, 19_250],
        "per-axis step totals X, Y, Z"
    );
    assert_eq!(tool_changes(&events), vec![1, 2], "T1 then T2");

    let mut state = new_state();
    apply_all(&mut state, &events);
    assert_xyz(xyz(&state), (0.0, 0.0, 5.000), 0.004);
}

// ---------------------------------------------------------------------------------------------
// Criterion 11: fast-a, fast-b and realtime agree on everything reproducible
// ---------------------------------------------------------------------------------------------

#[test]
fn c11_three_recordings_share_steps_directions_and_final_position() {
    let names = [
        // The old recordings (before issue 136): their `M`, `C` and `T` ticks after a motion differ, the committed three are one file.
        "old-3axis-fast-a.txt.gz",
        "old-3axis-fast-b.txt.gz",
        "old-3axis-realtime.txt.gz",
    ];
    let runs: Vec<Vec<FirmwareEvent>> = names
        .iter()
        .map(|n| parse_ok(&fixture_gz_text(n)))
        .collect();

    let reference_steps: Vec<(u8, u8)> = runs[0].iter().filter_map(step_signature).collect();
    let reference_totals = axis_totals(&runs[0]);
    let mut reference_state = new_state();
    apply_all(&mut reference_state, &runs[0]);
    let reference_position = xyz(&reference_state);

    for (name, events) in names.iter().zip(&runs).skip(1) {
        assert_eq!(step_count(events), 71_983, "{name}: step event count");
        assert_eq!(
            axis_totals(events),
            reference_totals,
            "{name}: per-axis totals"
        );
        let steps: Vec<(u8, u8)> = events.iter().filter_map(step_signature).collect();
        assert!(
            steps == reference_steps,
            "{name}: axis and direction per step differ"
        );
        let mut state = new_state();
        apply_all(&mut state, events);
        assert_eq!(xyz(&state), reference_position, "{name}: final position");
    }
}

// ---------------------------------------------------------------------------------------------
// Criterion 12: fixture probe-and-hold
// ---------------------------------------------------------------------------------------------

#[test]
fn c12_probe_and_hold_parses_completely_and_ends_at_recorded_status() {
    let events = parse_ok(&fixture_text("probe-and-hold.events.txt"));
    assert_eq!(step_count(&events), 10_600, "10 600 steps (README)");

    let mut state = new_state();
    apply_all(&mut state, &events);
    assert_xyz(xyz(&state), (0.0, 0.0, -2.400), 0.004);
}

// ---------------------------------------------------------------------------------------------
// Criterion 13: determinism and no I/O, clock, thread or random-number dependency
// ---------------------------------------------------------------------------------------------

fn bits(xyz: (f64, f64, f64)) -> (u64, u64, u64) {
    (xyz.0.to_bits(), xyz.1.to_bits(), xyz.2.to_bits())
}

#[test]
fn c13_same_text_twice_gives_bit_identical_states_and_positions() {
    let text = fixture_text("stdin-min.events.txt");

    let run_once = || {
        let events = parse_ok(&text);
        let mut state = new_state();
        apply_all(&mut state, &events);
        let run = new_run(events);
        let samples: Vec<(u64, u64, u64)> = [0_u64, 1_000_000, 288_700_000, 300_000_000, u64::MAX]
            .iter()
            .map(|t| bits(run_xyz(&run, *t)))
            .collect();
        (bits(xyz(&state)), samples)
    };

    assert_eq!(
        run_once(),
        run_once(),
        "parsing and applying twice gives equal results"
    );
}

#[test]
fn c13_core_has_no_io_clock_thread_or_random_dependency() {
    let output = Command::new(env!("CARGO"))
        .args([
            "tree",
            "--manifest-path",
            concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"),
            "-e",
            "normal",
            "--prefix",
            "none",
            "--no-dedupe",
        ])
        .output()
        .expect("cargo tree runs");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8_lossy(&output.stdout);
    let found: BTreeSet<&str> = tree
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();

    let banned: &[&str] = &[
        "rand",
        "getrandom",
        "fastrand",
        "chrono",
        "time",
        "tokio",
        "mio",
        "async-std",
        "smol",
        "rayon",
        "crossbeam",
        "nix",
        "libc",
        "socket2",
        "serialport",
        "reqwest",
        "hyper",
    ];
    for banned in banned {
        assert!(!found.contains(banned), "machsim-core depends on {banned}");
    }
    assert!(
        found.contains("thiserror"),
        "the only runtime dependency is thiserror"
    );
}

// ---------------------------------------------------------------------------------------------
// Criterion 14: wasm32 build (CI job, not in the gate; run with --run-ignored only)
// ---------------------------------------------------------------------------------------------

#[test]
#[ignore = "CI job: needs the wasm32-unknown-unknown target; run with --run-ignored only"]
fn c14_core_builds_for_wasm32_unknown_unknown() {
    let status = Command::new(env!("CARGO"))
        .args([
            "build",
            "--manifest-path",
            concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"),
            "--target",
            "wasm32-unknown-unknown",
        ])
        .status()
        .expect("cargo build runs");
    assert!(status.success(), "wasm32 build of machsim-core failed");
}

// ---------------------------------------------------------------------------------------------
// Edge tests, chosen from the diff after the criteria above were written (white-box)
// ---------------------------------------------------------------------------------------------

fn parse_err(text: &str) -> ParseError {
    parse_events(text, ClockRate::GRBLHAL_SIM).expect_err("text must be rejected")
}

#[test]
fn edge_empty_and_whitespace_only_files_give_an_empty_run() {
    assert_eq!(parse_ok(""), Vec::new());
    assert_eq!(parse_ok("\n\n   \n"), Vec::new());
    let run = Run::new(Machine::generic_3axis(), Vec::new()).expect("empty run builds");
    assert_eq!(run_xyz(&run, 0), (0.0, 0.0, 0.0));
    assert_eq!(run_xyz(&run, u64::MAX), (0.0, 0.0, 0.0));
    assert_eq!(run.out_of_travel().expect("applies"), Vec::new());
}

#[test]
fn edge_malformed_lines_map_to_their_error_kind_on_line_1() {
    let cases: Vec<(&str, ParseErrorKind)> = vec![
        (
            "1 S 1 0 extra",
            ParseErrorKind::UnexpectedField("extra".into()),
        ),
        ("1 S 1", ParseErrorKind::MissingField("direction mask")),
        (
            "1 S 256 0",
            ParseErrorKind::BadNumber {
                field: "step mask",
                text: "256".into(),
            },
        ),
        (
            "1 S 1 256",
            ParseErrorKind::BadNumber {
                field: "direction mask",
                text: "256".into(),
            },
        ),
        (
            "1 S 1 -1",
            ParseErrorKind::BadNumber {
                field: "direction mask",
                text: "-1".into(),
            },
        ),
        (
            "1 M 2 0 5",
            ParseErrorKind::BadFlag {
                field: "on",
                text: "2".into(),
            },
        ),
        ("1 C 0", ParseErrorKind::MissingField("mist")),
        (
            "1 M 1 0 -5",
            ParseErrorKind::BadNumber {
                field: "rpm",
                text: "-5".into(),
            },
        ),
        (
            "1 M 1 0 4294967296",
            ParseErrorKind::BadNumber {
                field: "rpm",
                text: "4294967296".into(),
            },
        ),
        (
            "1 T -1",
            ParseErrorKind::BadNumber {
                field: "tool",
                text: "-1".into(),
            },
        ),
        ("1 T", ParseErrorKind::MissingField("tool")),
        ("1", ParseErrorKind::MissingField("tag")),
        ("1 s 1 0", ParseErrorKind::UnknownTag("s".into())),
        (
            "S 1 0",
            ParseErrorKind::BadNumber {
                field: "tick",
                text: "S".into(),
            },
        ),
        (
            "-1 S 1 0",
            ParseErrorKind::BadNumber {
                field: "tick",
                text: "-1".into(),
            },
        ),
        (
            "1.5 S 1 0",
            ParseErrorKind::BadNumber {
                field: "tick",
                text: "1.5".into(),
            },
        ),
        (
            "18446744073709551616 S 1 0",
            ParseErrorKind::BadNumber {
                field: "tick",
                text: "18446744073709551616".into(),
            },
        ),
    ];
    for (text, kind) in cases {
        let error = parse_err(text);
        assert_eq!(error.line, 1, "{text:?}");
        assert_eq!(error.kind, kind, "{text:?}");
    }
}

#[test]
fn edge_line_numbers_count_blank_lines_and_crlf_and_spaces_parse_the_same() {
    assert_eq!(parse_err("\n\n1 Q 1 0").line, 3);
    assert_eq!(
        parse_ok("  1\tT   1  \r\n2 S 1 0\r\n"),
        parse_ok("1 T 1\n2 S 1 0\n")
    );
}

#[test]
fn edge_unsorted_text_is_rejected_with_the_line_of_the_earlier_tick() {
    let error = parse_err("20 T 1\n10 T 1\n");
    assert_eq!(error.line, 2);
    assert_eq!(
        error.kind,
        ParseErrorKind::TickWentBack {
            tick: 10,
            previous: 20
        }
    );
}

#[test]
fn edge_axis_mask_bits_beyond_the_machine_fail_on_the_first_missing_axis_and_change_nothing() {
    let mut state = new_state();
    // X (bit 0) is valid, bit 3 (axis 3) is not: the whole step is refused.
    let events = parse_ok("16 S 9 0\n");
    let error = state.apply(&events[0]).expect_err("axis 3 is missing");
    assert_eq!(
        error,
        ApplyError::UnknownAxis {
            at: Ns(1000),
            axis: Axis(3)
        }
    );
    assert_eq!(
        xyz(&state),
        (0.0, 0.0, 0.0),
        "the valid X bit was not applied"
    );
    assert!(state.steps().iter().all(|s| *s == Steps(0)));
    assert_eq!(state.step_totals().to_vec(), vec![0, 0, 0]);
}

#[test]
fn edge_direction_bits_of_idle_axes_are_ignored() {
    let events = parse_ok("16 S 1 6\n");
    match &events[0] {
        FirmwareEvent::Step { axes, negative, .. } => {
            assert_eq!(axes.0, X);
            assert_eq!(negative.0, 0, "Z was not stepping, so it has no direction");
        }
        other => panic!("expected a Step, got {other:?}"),
    }
    let mut state = new_state();
    apply_all(&mut state, &events);
    assert_eq!(xyz(&state), (0.004, 0.0, 0.0));
}

#[test]
fn edge_out_of_travel_reports_only_the_axes_that_end_outside() {
    let mut state = new_state();
    // X ends at +0.004 (inside), Z at +0.004 (above its 0 mm maximum).
    let reports = apply(&mut state, &parse_ok("16 S 5 0\n")[0]).expect("applies");
    assert_eq!(reports.len(), 1, "only Z is outside");
    assert_eq!(reports[0].axis, Axis(2));
    assert_eq!(reports[0].at, Ns(1000));
    assert!((reports[0].position.0 - 0.004).abs() <= 1e-9);
}

#[test]
fn edge_ticks_at_u64_max_saturate_instead_of_wrapping() {
    assert_eq!(tick_to_ns(u64::MAX), u64::MAX);
    let events = parse_ok(&format!("{} S 1 0\n", u64::MAX));
    assert_eq!(ns(events[0].at()), u64::MAX);
    let run = new_run(events);
    assert_eq!(
        run_xyz(&run, u64::MAX).0,
        0.004,
        "the last step is at the last instant"
    );
    assert_eq!(
        run_xyz(&run, u64::MAX - 1).0,
        0.0,
        "one ns earlier it has not happened"
    );
}

#[test]
fn edge_clock_rate_zero_is_raised_to_one_hz() {
    assert_eq!(Ticks(1).to_ns(ClockRate::from_hz(0)), Ns(1_000_000_000));
}

#[test]
fn edge_run_rejects_events_out_of_time_order_and_allows_equal_times() {
    let tool = |at: u64| FirmwareEvent::ToolChanged {
        at: Ns(at),
        tool: ToolNumber(1),
    };
    let error =
        Run::new(Machine::generic_3axis(), vec![tool(2000), tool(1000)]).expect_err("out of order");
    assert_eq!(error, RunError::OutOfOrder { index: 1 });
    assert!(Run::new(Machine::generic_3axis(), vec![tool(1000), tool(1000)]).is_ok());
}

#[test]
fn edge_machine_definitions_that_cannot_work_are_rejected() {
    let axis = |spm: f64, min: f64, max: f64| AxisConfig {
        steps_per_mm: StepsPerMm(spm),
        travel_min: Mm(min),
        travel_max: Mm(max),
    };
    let ok = axis(250.0, 0.0, 10.0);
    assert_eq!(
        Machine::new("m", vec![]).unwrap_err(),
        MachineError::AxisCount(0)
    );
    assert_eq!(
        Machine::new("m", vec![ok; 9]).unwrap_err(),
        MachineError::AxisCount(9)
    );
    assert!(Machine::new("m", vec![ok; 8]).is_ok());
    assert_eq!(
        Machine::new("m", vec![axis(0.0, 0.0, 1.0)]).unwrap_err(),
        MachineError::StepsPerMm(0)
    );
    assert_eq!(
        Machine::new("m", vec![axis(f64::NAN, 0.0, 1.0)]).unwrap_err(),
        MachineError::StepsPerMm(0)
    );
    assert_eq!(
        Machine::new("m", vec![axis(250.0, 1.0, 0.0)]).unwrap_err(),
        MachineError::Travel(0)
    );
    assert_eq!(
        Machine::new("m", vec![axis(250.0, f64::NAN, 0.0)]).unwrap_err(),
        MachineError::Travel(0)
    );
}

#[test]
fn edge_steps_convert_to_mm_exactly_for_small_counts() {
    assert_eq!(Steps(-2500).to_mm(StepsPerMm(250.0)), Mm(-10.0));
}

#[test]
fn edge_negative_steps_never_wrap_the_counters() {
    // 2500 steps on X at -0.004 mm each; the counter is signed, the total unsigned.
    let mut state = new_state();
    apply_all(&mut state, &parse_ok(&step_lines(16, 2500, X, X)));
    assert_eq!(state.steps()[0], Steps(-2500));
    assert_eq!(state.step_totals()[0], 2500);
    assert!((xyz(&state).0 + 10.0).abs() <= 1e-9);
}
