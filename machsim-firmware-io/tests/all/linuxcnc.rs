//! Spec td2h part A, criteria 4 to 9, at the level of recorded data: no LinuxCNC runs in the gate. The tests against the
//! real LinuxCNC are `#[ignore]` (`linuxcnc_live.rs`). Criterion numbers refer to `specs/td2h-linuxcnc-target/specification.md`.

use std::io::Read;

use machsim_core::{ClockRate, FirmwareEvent, parse_events};
use machsim_firmware_io::{SamplerError, halsampler_to_events};

use crate::support::root;

const BASE_PERIOD_NS: u64 = 25_000;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(root().join("tests/fixtures").join(name)).unwrap()
}

fn gunzip(name: &str) -> String {
    let mut text = String::new();
    flate2::read::GzDecoder::new(fixture(name).as_slice())
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// Steps per axis (count, signed sum) from an event file.
fn totals(events: &str) -> ([u64; 3], [i64; 3]) {
    let mut count = [0; 3];
    let mut sum = [0; 3];
    for event in parse_events(events, ClockRate::GRBLHAL_SIM).unwrap() {
        if let FirmwareEvent::Step { axes, negative, .. } = event {
            for axis in 0..3 {
                if axes.0 >> axis & 1 == 1 {
                    count[axis] += 1;
                    sum[axis] += if negative.0 >> axis & 1 == 1 { -1 } else { 1 };
                }
            }
        }
    }
    (count, sum)
}

#[test]
fn c9_the_converter_turns_the_recorded_halsampler_output_into_the_recorded_events_byte_for_byte() {
    let converted =
        halsampler_to_events(&gunzip("linuxcnc-min.halsampler.txt.gz"), BASE_PERIOD_NS).unwrap();
    assert_eq!(
        converted,
        String::from_utf8(fixture("linuxcnc-min.events.txt")).unwrap()
    );
}

#[test]
fn c4_the_converted_events_parse_and_hold_steps_spindle_coolant_and_tool() {
    let events = parse_events(
        &gunzip("linuxcnc-3axis.events.txt.gz"),
        ClockRate::GRBLHAL_SIM,
    )
    .unwrap();
    let steps = events
        .iter()
        .filter(|e| matches!(e, FirmwareEvent::Step { .. }))
        .count();
    assert!(steps > 70_000);
    let text = gunzip("linuxcnc-3axis.events.txt.gz");
    for line in ["M 1 0 12000", "C 1 0", "C 0 0", "T 1", "T 2"] {
        assert!(text.lines().any(|l| l.ends_with(line)), "no `{line}` event");
    }
}

#[test]
fn c5_the_step_sums_equal_the_final_position_that_linuxcncrsh_reported() {
    // The transcript's last `get abs_act_pos` says X 0, Y 0, Z 5 (mm); 250 steps per mm.
    let transcript = String::from_utf8(fixture("linuxcnc-3axis.transcript.txt")).unwrap();
    assert!(transcript.contains("ABS_ACT_POS 0.000000 0.000000 5.000000"));
    let (count, sum) = totals(&gunzip("linuxcnc-3axis.events.txt.gz"));
    assert_eq!(sum, [0, 0, 1250]);
    assert_eq!(count, [33_000, 20_488, 19_250]);
}

#[test]
fn c6_linuxcnc_and_grblhal_end_at_the_same_position_with_the_same_reach() {
    let (_, linuxcnc) = totals(&gunzip("linuxcnc-3axis.events.txt.gz"));
    let (_, grblhal) = totals(&gunzip("3axis-fast-a.events.txt.gz"));
    for axis in 0..3 {
        assert!((linuxcnc[axis] - grblhal[axis]).abs() <= 1, "axis {axis}");
    }
}

#[test]
fn c4_an_overrun_line_fails_the_conversion() {
    let text = "0 0 0 0 0 0 0 0 0 0 0 0.000000 0 1\noverrun\n";
    assert_eq!(
        halsampler_to_events(text, BASE_PERIOD_NS),
        Err(SamplerError::Overrun { line: 2 })
    );
}

#[test]
fn c4_a_row_with_the_wrong_columns_fails_with_its_line_number() {
    assert!(matches!(
        halsampler_to_events("0 0 0\n", BASE_PERIOD_NS),
        Err(SamplerError::BadLine { line: 1, .. })
    ));
}

#[test]
fn c4_only_the_rising_edge_of_a_step_bit_is_a_step_and_its_direction_is_read_in_that_row() {
    let text = "\
0 0 0 0 0 0 0 0 0 0 0 0.000000 0 1
1 1 1 0 0 0 0 0 0 0 0 0.000000 0 1
2 1 1 0 0 0 0 0 0 0 0 0.000000 0 1
3 0 1 0 0 0 0 0 0 0 0 0.000000 0 1
4 1 0 0 0 1 0 0 0 0 0 0.000000 0 1
";
    // 25 000 ns is 400 ticks of 62.5 ns.
    assert_eq!(
        halsampler_to_events(text, BASE_PERIOD_NS).unwrap(),
        "400 S 1 1\n1600 S 5 0\n"
    );
}

#[test]
fn c7_idle_comes_from_the_in_position_pin_and_the_spindle_speed_is_rounded() {
    let text = "\
0 0 0 0 0 0 0 0 0 0 0 0.000000 0 1
1 0 0 0 0 0 0 1 1 0 0 11999.600000 3 0
2 0 0 0 0 0 0 1 1 0 0 11999.600000 3 1
";
    assert_eq!(
        halsampler_to_events(text, BASE_PERIOD_NS).unwrap(),
        "400 I 0\n400 T 3\n400 M 1 1 12000\n800 I 1\n"
    );
}
