//! White-box edge tests of spec td2h for the `halsampler` converter: malformed, empty and overrun text, and the
//! arithmetic of the tick grid. They call the converter directly; the run-level behaviour is in `machsim-ctl`'s
//! `acceptance_td2h.rs`. Written after reading `git diff main...HEAD` (the converter), not in place of the black-box tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use machsim_firmware_io::{SamplerError, halsampler_to_events};

const BASE_PERIOD_NS: u64 = 25_000;

#[test]
fn empty_text_gives_no_events_and_no_error() {
    assert_eq!(halsampler_to_events("", BASE_PERIOD_NS).unwrap(), "");
    assert_eq!(
        halsampler_to_events("\n\n  \n", BASE_PERIOD_NS).unwrap(),
        ""
    );
}

#[test]
fn an_overrun_line_is_an_error_with_its_line_number() {
    let text = "0 0 0 0 0 0 0 0 0 0 0 0.000000 0 1\noverrun\n1 0 0 0 0 0 0 0 0 0 0 0.000000 0 1\n";
    assert_eq!(
        halsampler_to_events(text, BASE_PERIOD_NS),
        Err(SamplerError::Overrun { line: 2 })
    );
}

#[test]
fn a_row_with_the_wrong_number_of_columns_is_an_error_with_its_line_number() {
    let text = "0 0 0 0 0 0 0 0 0 0 0 0.000000 0 1\n1 0 0 0 0\n";
    let error = halsampler_to_events(text, BASE_PERIOD_NS).unwrap_err();
    assert!(
        matches!(error, SamplerError::BadLine { line: 2, .. }),
        "{error:?}"
    );
}

#[test]
fn a_bit_column_other_than_zero_or_one_is_an_error() {
    let text = "0 2 0 0 0 0 0 0 0 0 0 0.000000 0 1\n";
    assert!(matches!(
        halsampler_to_events(text, BASE_PERIOD_NS),
        Err(SamplerError::BadLine { line: 1, .. })
    ));
}

#[test]
fn a_non_numeric_or_non_finite_spindle_speed_is_an_error() {
    for speed in ["fast", "NaN", "inf"] {
        let text = format!("0 0 0 0 0 0 0 0 0 0 0 {speed} 0 1\n");
        assert!(
            matches!(
                halsampler_to_events(&text, BASE_PERIOD_NS),
                Err(SamplerError::BadLine { .. })
            ),
            "speed {speed} accepted"
        );
    }
}

#[test]
fn a_negative_direction_on_a_rising_step_is_written_as_negative() {
    // Sample 2 at 25 000 ns is tick 800 at 16 MHz; X steps with dir 1 (negative).
    let text = "0 0 0 0 0 0 0 0 0 0 0 0.000000 0 1\n1 0 0 0 0 0 0 0 0 0 0 0.000000 0 1\n2 1 1 0 0 0 0 0 0 0 0 0.000000 0 1\n";
    let out = halsampler_to_events(text, BASE_PERIOD_NS).unwrap();
    assert_eq!(out, "800 S 1 1\n");
}

#[test]
fn a_step_held_high_for_several_samples_is_one_event() {
    let text = "0 1 0 0 0 0 0 0 0 0 0 0.000000 0 1\n1 1 0 0 0 0 0 0 0 0 0 0.000000 0 1\n2 0 0 0 0 0 0 0 0 0 0 0.000000 0 1\n";
    assert_eq!(
        halsampler_to_events(text, BASE_PERIOD_NS).unwrap(),
        "0 S 1 0\n"
    );
}
