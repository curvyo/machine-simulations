//! Tester's black-box acceptance tests of spec anjs part A1, criterion 13 (`machsim-core`): the events `N`, `R` and `H` parse,
//! and applying them changes no position; files without them parse as before. Written from the specification.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::too_many_lines
)]

use machsim_core::{ClockRate, Machine, Ns, Run, parse_events};

/// Steps of X: three forward, one back, then Y twice forward (bit 0 = X, bit 1 = Y; direction bit set = negative).
const STEPS: &str = "\
100 S 1 0
200 S 1 0
300 S 1 0
400 S 1 1
500 S 2 0
600 S 2 0
";

/// The same steps with the switch, state and homing lines of part A1 between them.
fn with_lines() -> String {
    "100 S 1 0
150 N X
160 N -
200 S 1 0
250 R home
260 R idle
300 S 1 0
350 N X
380 H XYZ 1
400 S 1 1
500 S 2 0
600 S 2 0
"
    .to_owned()
}

fn positions_at(text: &str, ticks: &[u64]) -> Vec<String> {
    let events = parse_events(text, ClockRate::GRBLHAL_SIM).expect("the event file parses");
    let run = Run::new(Machine::generic_3axis(), events).expect("the run builds");
    ticks
        .iter()
        .map(|t| format!("{:?}", run.position_at(Ns(*t)).expect("a position")))
        .collect()
}

#[test]
fn c13_the_new_lines_parse_and_change_no_position() {
    let ticks = [0_u64, 100, 150, 200, 250, 300, 350, 400, 500, 600, 1_000];
    let plain = positions_at(STEPS, &ticks);
    let with = positions_at(&with_lines(), &ticks);
    assert_eq!(plain, with, "N, R and H lines must not change any position");
}

#[test]
fn c13_the_state_event_is_r_and_a_q_line_is_still_dnm7_power() {
    // `R` parses as the state event; `Q` keeps its power meaning (qrdr), with the four fields of `Q <S> <duty> <period>`.
    let text = format!("{STEPS}700 R hold\n800 Q 0.000 0 200\n");
    let events = parse_events(&text, ClockRate::GRBLHAL_SIM);
    assert!(
        events.is_ok(),
        "R and Q lines must parse: {:?}",
        events.err()
    );
}

#[test]
fn c13_a_file_without_the_new_lines_parses_as_before() {
    let events = parse_events(STEPS, ClockRate::GRBLHAL_SIM);
    assert!(events.is_ok(), "a plain step file must parse as before");
    assert_eq!(events.unwrap().len(), 6);
}
