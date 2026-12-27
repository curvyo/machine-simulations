//! Spec anjs part B in the core: the fault kind `input` of a scenario (criteria 22 and 23), the letters of the `N` event
//! (criterion 22) and the inputs file with header 4.

use std::fmt::Write as _;

use machsim_core::config::{ConfigError, Scenario, parse_scenario};
use machsim_core::fault::{FaultKind, Level, Trigger, faults_toml, ticks_of};
use machsim_core::pin::{Pin, PinMask};
use machsim_core::{AxisMask, Mm};
use machsim_core::{ClockRate, FirmwareEvent, ParseError, parse_events};

use crate::support::fixture_dir;

fn text(name: &str) -> String {
    std::fs::read_to_string(fixture_dir().join("scenarios").join(name)).unwrap()
}

fn parse_event_file_for_tests(text: &str) -> Result<Vec<FirmwareEvent>, ParseError> {
    parse_events(text, ClockRate::GRBLHAL_SIM)
}

fn read(name: &str) -> Result<Scenario, ConfigError> {
    parse_scenario(name, &text(name))
}

fn error_of(name: &str) -> String {
    read(name).unwrap_err().to_string()
}

#[test]
fn c16_the_door_scenario_reads_as_a_door_that_opens_at_x_50_for_two_seconds() {
    let scenario = read("door.toml").unwrap();
    let fault = &scenario.faults[0];
    assert_eq!(fault.id, "door-opens");
    assert_eq!(
        fault.kind,
        FaultKind::Input {
            pin: Pin::Door,
            level: Level::On,
            duration: Some(ticks_of(2.0)),
        }
    );
    let Trigger::Position(region) = fault.trigger else {
        panic!("a position trigger: {:?}", fault.trigger);
    };
    assert_eq!(region.axes, [Some((Mm(50.0), Mm(300.0))), None, None]);
    assert!(fault.needs_tap());
    assert!(fault.presses_input());
}

#[test]
fn c20_c21_every_part_b_scenario_reads_with_its_triggers() {
    let hold = read("input-hold-start.toml").unwrap();
    assert_eq!(hold.faults.len(), 2);
    assert!(matches!(hold.faults[0].trigger, Trigger::Position(_)));
    assert_eq!(hold.faults[1].trigger, Trigger::Line(2));
    let lines = read("input-lines.toml").unwrap();
    let kinds: Vec<FaultKind> = lines.faults.iter().map(|fault| fault.kind).collect();
    assert_eq!(
        kinds,
        [
            FaultKind::Input {
                pin: Pin::Door,
                level: Level::On,
                duration: None
            },
            FaultKind::Input {
                pin: Pin::Door,
                level: Level::Off,
                duration: None
            },
        ]
    );
    for name in ["estop.toml", "input-reset.toml"] {
        assert!(read(name).is_ok(), "{name}");
    }
}

#[test]
fn c23_an_unknown_pin_a_bad_level_and_a_duration_of_zero_fail_loading_at_the_key() {
    assert_eq!(
        error_of("bad-fault-input-pin.toml"),
        "bad-fault-input-pin.toml:5:7: `pin` \"bell\" is not one of door, estop, reset, hold, start, probe"
    );
    assert_eq!(
        error_of("bad-fault-input-level.toml"),
        "bad-fault-input-level.toml:6:9: `level` must be \"on\" or \"off\""
    );
    assert_eq!(
        error_of("bad-fault-input-duration-zero.toml"),
        "bad-fault-input-duration-zero.toml:7:12: `duration` is 0; allowed: above 0 to 600 seconds"
    );
}

#[test]
fn c23_a_missing_pin_or_level_and_a_foreign_key_are_named() {
    let no_pin = error_of("bad-fault-input-no-pin.toml");
    assert!(
        no_pin.starts_with("bad-fault-input-no-pin.toml:3:")
            && no_pin.ends_with("kind \"input\" needs the key `pin`"),
        "{no_pin}"
    );
    let no_level = error_of("bad-fault-input-no-level.toml");
    assert!(
        no_level.ends_with("kind \"input\" needs the key `level`"),
        "{no_level}"
    );
    assert_eq!(
        error_of("bad-fault-input-key-on-error.toml"),
        "bad-fault-input-key-on-error.toml:7:12: `duration` is a key of kind \"input\", not of kind \"error\""
    );
}

#[test]
fn c23_a_duration_above_600_seconds_is_refused() {
    let toml = "format_version = 1\n\n[[fault]]\nkind = \"input\"\npin = \"hold\"\nlevel = \"on\"\nduration = 601\nline = 3\n";
    let error = parse_scenario("long.toml", toml).unwrap_err().to_string();
    assert_eq!(
        error,
        "long.toml:7:12: `duration` is 601; allowed: above 0 to 600 seconds"
    );
}

#[test]
fn the_scenario_text_of_an_input_fault_reads_back_to_the_same_fault() {
    let scenario = read("door.toml").unwrap();
    let again = faults_toml(&scenario.faults);
    assert!(
        again.contains("kind = \"input\"\n")
            && again.contains("pin = \"door\"\nlevel = \"on\"\nduration = 2.0\n"),
        "{again}"
    );
    let reread = parse_scenario("again.toml", &format!("format_version = 1\n{again}")).unwrap();
    assert_eq!(reread.faults, scenario.faults);
}

#[test]
fn c22_the_letters_of_an_n_event_are_the_axes_then_r_h_s_d_e() {
    let events = parse_event_file_for_tests("0 N XD\n1 N -\n2 N RHSDE\n3 N ZE\n4 N D\n").unwrap();
    let masks: Vec<(AxisMask, PinMask)> = events
        .iter()
        .filter_map(|event| match event {
            FirmwareEvent::Inputs {
                limits, controls, ..
            } => Some((*limits, *controls)),
            _ => None,
        })
        .collect();
    assert_eq!(
        masks,
        [
            (AxisMask(1), PinMask(1 << 3)),
            (AxisMask(0), PinMask(0)),
            (AxisMask(0), PinMask(0b1_1111)),
            (AxisMask(4), PinMask(1 << 4)),
            (AxisMask(0), PinMask(1 << 3)),
        ]
    );
}

#[test]
fn c22_letters_out_of_order_or_unknown_are_not_an_inputs_event() {
    for bad in ["DX", "EZ", "Q", "DD", "XX"] {
        assert!(
            parse_event_file_for_tests(&format!("0 N {bad}\n")).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn c35_more_input_faults_at_a_line_than_the_tap_has_room_for_are_refused_and_the_message_names_the_kind()
 {
    let mut text = String::from("format_version = 1\n");
    for line in 1..=257 {
        let _ = writeln!(
            text,
            "[[fault]]\nkind = \"input\"\npin = \"door\"\nlevel = \"on\"\nline = {line}"
        );
    }
    let error = parse_scenario("many.toml", &text).unwrap_err().to_string();
    assert!(
        error.contains("at most 256 faults may stop the simulated clock")
            && error.contains("\"input\""),
        "{error}"
    );
}
