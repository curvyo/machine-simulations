//! Tester's black-box checks of spec qrdr Part A, criterion 4: `Q` lines and decimal S in `M` lines parse as the spec says.
//! Written from the specification before the parser was read. The check uses only `parse_events` and the `Debug` text of the
//! events, so equal text means equal events. Not covered here: "rebasing moves `Q` like `M`" (needs the rebasing interface).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use machsim_core::{ClockRate, parse_events};

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

fn debug_lines(text: &str) -> Vec<String> {
    parse_events(text, ClockRate::GRBLHAL_SIM)
        .unwrap()
        .iter()
        .map(|e| format!("{e:?}"))
        .collect()
}

/// The error names the line by its number (`line: 1`) in the `Debug` text.
fn names_line_one(text: &str) -> bool {
    text.contains("line: 1,")
}

fn error_text(text: &str) -> String {
    match parse_events(text, ClockRate::GRBLHAL_SIM) {
        Ok(events) => panic!("expected an error, got {} events", events.len()),
        Err(error) => format!("{error:?}"),
    }
}

#[test]
fn c04_m_with_decimal_s_parses_like_m_with_whole_s() {
    assert_eq!(
        debug_lines("100 M 1 0 12000.000\n"),
        debug_lines("100 M 1 0 12000\n"),
        "M 1 0 12000.000 and M 1 0 12000 must be the same event"
    );
}

#[test]
fn c04_m_with_decimal_s_keeps_its_value_in_thousandths() {
    // Two parses of the same S with different written precision must agree; a different value must not.
    assert_eq!(
        debug_lines("100 M 1 0 250.500\n"),
        debug_lines("100 M 1 0 250.5\n")
    );
    assert_ne!(
        debug_lines("100 M 1 0 250.500\n"),
        debug_lines("100 M 1 0 250.501\n")
    );
}

#[test]
fn c04_q_line_with_one_decimal_parses() {
    let events = parse_events("100 Q 1.5 1 2\n", ClockRate::GRBLHAL_SIM);
    assert!(events.is_ok(), "{events:?}");
    assert_eq!(events.unwrap().len(), 1);
}

#[test]
fn c04_q_with_one_decimal_equals_the_same_value_with_three() {
    assert_eq!(
        debug_lines("100 Q 1.5 1 2\n"),
        debug_lines("100 Q 1.500 1 2\n")
    );
}

#[test]
fn c04_q_is_its_own_event_kind_not_an_m_line() {
    assert_ne!(
        debug_lines("100 Q 500.000 100 200\n"),
        debug_lines("100 M 1 0 500.000\n")
    );
}

#[test]
fn c04_q_zero_s_parses() {
    assert_eq!(debug_lines("100 Q 0.000 0 200\n").len(), 1);
}

#[test]
fn c04_q_with_four_decimals_is_an_error_that_names_the_line() {
    let text = error_text("100 Q 1.0001 1 2\n");
    assert!(names_line_one(&text), "the error must name line 1: {text}");
}

#[test]
fn c04_q_with_a_missing_field_is_an_error_that_names_the_line() {
    for line in ["100 Q 1.5 1\n", "100 Q 1.5\n"] {
        let text = error_text(line);
        assert!(names_line_one(&text), "{line:?} must name line 1: {text}");
    }
}

#[test]
fn c04_q_with_a_negative_s_is_an_error_that_names_the_line() {
    let text = error_text("100 Q -1.5 1 2\n");
    assert!(
        text.contains("-1.5"),
        "the negative S must be named: {text}"
    );
}

#[test]
fn c04_a_mixed_file_of_m_q_and_steps_parses_to_one_event_per_line() {
    let events = debug_lines("0 S 1 0\n100 Q 5.000 1 2\n200 M 1 0 5.000\n300 S 1 0\n");
    assert_eq!(events.len(), 4, "{events:?}");
}

#[test]
fn c04_every_uncompressed_fixture_still_parses() {
    for name in [
        "stdin-min.events.txt",
        "probe-and-hold.events.txt",
        "linuxcnc-min.events.txt",
    ] {
        let events = parse_events(&fixture(name), ClockRate::GRBLHAL_SIM);
        assert!(events.is_ok(), "{name}: {:?}", events.err());
        assert!(!events.unwrap().is_empty(), "{name} has events");
    }
}
