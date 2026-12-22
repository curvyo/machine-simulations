//! Tester's black-box acceptance tests of spec anjs part A2 for `machsim-core`: criterion 36 (the machine file's `stop_min` and
//! `stop_max` keys and the inputs file of the Volksfräse VF1 machine file) and the edges of those keys. Written from the
//! specification (the Amendment of 2026-12-21 and its dated notes) before the implementation was read. Expected values are
//! the spec's and the fixture's; nothing is computed by the code under test.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::needless_pass_by_value
)]

use std::path::{Path, PathBuf};

use machsim_core::config::{MachineConfig, parse_machine};
use machsim_core::probe::INPUTS_HEADER_STOP;

const VF1: &str = "config/machines/volksfraese-vf1.toml";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(relative: &str) -> String {
    std::fs::read_to_string(root().join(relative)).unwrap()
}

/// The VF1 machine file with one line replaced (`from` must occur exactly once), parsed; the error text if it fails.
fn vf1_with(from: &str, to: &str) -> Result<MachineConfig, String> {
    let text = read(VF1);
    assert_eq!(text.matches(from).count(), 1, "{from:?} must occur once");
    parse_machine(VF1, &text.replacen(from, to, 1)).map_err(|error| error.to_string())
}

/// The switch lines of a machine: `limit ...` and `stop ...`, sorted, as the inputs file writes them (order-free).
fn switch_lines(machine: &MachineConfig) -> Vec<String> {
    let mut lines: Vec<String> = machine
        .machine
        .limits()
        .iter()
        .map(machsim_core::switch::Limit::line)
        .collect();
    lines.sort();
    lines
}

// ---- criterion 36: machine files with bad stop keys fail with one line naming the key --------------------------------

#[test]
fn c36_stop_min_as_text_fails_with_one_line_naming_the_key() {
    let error = vf1_with("stop_min = -146", "stop_min = \"a\"").unwrap_err();
    assert!(
        error.contains("stop_min"),
        "the error must name stop_min: {error}"
    );
    assert!(
        !error.contains('\n'),
        "one error line is expected: {error:?}"
    );
}

#[test]
fn c36_stop_max_more_than_10_mm_beyond_travel_max_fails_with_one_line() {
    // travel_max of X is 560: 570.5 is 10.5 mm beyond it.
    let error = vf1_with("stop_max = 561", "stop_max = 570.5").unwrap_err();
    assert!(
        error.contains("stop_max"),
        "the error must name stop_max: {error}"
    );
    assert!(
        !error.contains('\n'),
        "one error line is expected: {error:?}"
    );
}

#[test]
fn c36_stop_max_exactly_10_mm_beyond_travel_max_loads() {
    // The switch zone of the Amendment: 10 mm beyond the travel's end is still within it.
    let machine = vf1_with("stop_max = 561", "stop_max = 570");
    assert!(
        machine.is_ok(),
        "570 is 10 mm beyond 560 and must load: {machine:?}"
    );
}

#[test]
fn c36_stop_max_at_or_below_stop_min_fails_with_one_line() {
    // Y: stop_max 911 with a stop_min of 911 is "at" the stop_min: refused.
    let error = vf1_with("stop_max = 911", "stop_max = 911\nstop_min = 911").unwrap_err();
    assert!(
        error.contains("stop_"),
        "the error must name a stop key: {error}"
    );
    assert!(
        !error.contains('\n'),
        "one error line is expected: {error:?}"
    );
}

#[test]
fn c36_stop_max_below_stop_min_fails_with_one_line() {
    // Y: stop_min 900 with stop_max 911 would be fine; with stop_min 950 stop_max 911 is below it.
    let error = vf1_with("stop_max = 911", "stop_max = 911\nstop_min = 950").unwrap_err();
    assert!(
        error.contains("stop_"),
        "the error must name a stop key: {error}"
    );
}

// ---- criterion 36: the inputs file of the VF1 machine file ---------------------------------------------------------------

#[test]
fn c36_the_vf1_machine_file_writes_the_fixture_lines_under_the_stop_header() {
    let machine = parse_machine(VF1, &read(VF1)).unwrap();
    let fixture = read("tests/fixtures/inputs/volksfraese-vf1.txt");
    let mut fixture_lines = fixture.lines();
    assert_eq!(
        fixture_lines.next(),
        Some(INPUTS_HEADER_STOP),
        "the fixture's header is the stop header"
    );
    let mut want: Vec<String> = fixture_lines.map(str::to_owned).collect();
    want.sort();
    let got = switch_lines(&machine);
    assert_eq!(got, want, "the switch lines must equal the fixture's");
}

#[test]
fn c36_the_stop_y_max_line_is_at_114000_steps() {
    // (911 - 455) mm x 250 steps/mm = 114 000 steps: the spec's arithmetic.
    let machine = parse_machine(VF1, &read(VF1)).unwrap();
    let lines = switch_lines(&machine);
    assert!(
        lines.iter().any(|line| line == "stop y max 114000"),
        "a `stop y max 114000` line is expected: {lines:?}"
    );
}

#[test]
fn c36_the_stop_z_min_line_is_at_minus_36500_steps() {
    // (-146 - 0) mm x 250 steps/mm: the Z shut-off switch 1 mm below the travel's bottom.
    let machine = parse_machine(VF1, &read(VF1)).unwrap();
    let lines = switch_lines(&machine);
    assert!(
        lines.iter().any(|line| line == "stop z min -36500"),
        "a `stop z min -36500` line is expected: {lines:?}"
    );
}

#[test]
fn c36_a_stop_key_on_one_end_does_not_change_the_other_switches_of_the_axis() {
    // Edge: the Y home switch (`limit_min`, -1 mm, 114 000 steps below the start 455) keeps its own line next to the shut-off
    // switch of the other end. The steps count from the power-on `start`.
    let machine = parse_machine(VF1, &read(VF1)).unwrap();
    let lines = switch_lines(&machine);
    assert!(
        lines.iter().any(|line| line == "limit y min -114000 no"),
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|line| line == "stop y max 114000"),
        "{lines:?}"
    );
}

#[test]
fn c36_a_machine_file_without_stop_keys_writes_no_stop_line() {
    // Edge: the A1 machine keeps its lines; no `stop` line appears (its header is the A1 header, not the stop header).
    let machine = parse_machine(
        "config/machines/limits-router.toml",
        &read("config/machines/limits-router.toml"),
    )
    .unwrap();
    let lines = switch_lines(&machine);
    assert!(
        lines.iter().all(|line| line.starts_with("limit ")),
        "no stop line: {lines:?}"
    );
}

#[test]
fn c36_the_stop_switch_of_the_vf1_file_is_missing_when_the_key_is_removed() {
    // Edge: removing `stop_max` on Y (the file otherwise unchanged) loads and writes no `stop y max` line.
    let text = read(VF1);
    let without = text.replacen("stop_max = 911\n", "", 1);
    assert_ne!(text, without);
    let machine = parse_machine(VF1, &without).unwrap();
    let lines = switch_lines(&machine);
    assert!(
        lines.iter().all(|line| !line.starts_with("stop y")),
        "{lines:?}"
    );
}

// ---- edges of the stop keys: the switch zone of the Amendment applies to stop_min as to stop_max -------------------------

#[test]
fn edge_stop_min_exactly_10_mm_below_travel_min_loads_and_10_001_mm_fails() {
    // The VF1's Z travel is -145..0; its shut-off switch is at -146 (1 mm beyond). -155 is 10 mm beyond: still in the zone.
    let loads = vf1_with("stop_min = -146", "stop_min = -155");
    assert!(
        loads.is_ok(),
        "-155 is 10 mm below -145 and must load: {loads:?}"
    );
    let error = vf1_with("stop_min = -146", "stop_min = -155.001").unwrap_err();
    assert!(
        error.contains("stop_min"),
        "the error must name stop_min: {error}"
    );
}
