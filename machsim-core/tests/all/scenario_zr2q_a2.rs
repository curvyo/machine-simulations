//! Spec zr2q part A-ii in the core: the pin `probe` of the fault kind `input` (criteria 12, 14 and 15): its levels, its
//! refusals with file, line and column, the scenario text it prints and the inputs file it makes. Expected values are the
//! spec's, written by hand.

use machsim_core::Machine;
use machsim_core::config::{ConfigError, Scenario, parse_scenario};
use machsim_core::fault::{FaultKind, Level, Trigger, faults_toml, ticks_of};
use machsim_core::pin::{Pin, PinMask};
use machsim_core::points::inputs_text;

use crate::support::fixture_dir;

fn text(name: &str) -> String {
    std::fs::read_to_string(fixture_dir().join("scenarios").join(name)).unwrap()
}

fn read(name: &str) -> Result<Scenario, ConfigError> {
    parse_scenario(name, &text(name))
}

fn error_of(name: &str) -> String {
    read(name).unwrap_err().to_string()
}

fn one(extra: &str) -> String {
    format!("format_version = 1\n\n[[fault]]\nkind = \"input\"\npin = \"probe\"\n{extra}\n")
}

#[test]
fn criterion_12_the_probe_is_forced_closed_or_open_at_a_line() {
    for (file, level) in [
        ("tool-change-probe-closed.toml", Level::On),
        ("tool-change-probe-open.toml", Level::Off),
    ] {
        let scenario = read(file).unwrap();
        assert_eq!(scenario.faults.len(), 1, "{file}");
        assert_eq!(
            scenario.faults[0].kind,
            FaultKind::Input {
                pin: Pin::Probe,
                level,
                duration: None
            },
            "{file}"
        );
        assert_eq!(scenario.faults[0].trigger, Trigger::Line(6), "{file}");
        assert!(scenario.faults[0].presses_input() && scenario.faults[0].needs_tap());
    }
}

#[test]
fn criterion_14_auto_gives_the_probe_back_to_the_rules() {
    let scenario = read("tool-change-probe-recover.toml").unwrap();
    let levels: Vec<Level> = scenario
        .faults
        .iter()
        .map(|fault| match fault.kind {
            FaultKind::Input { level, .. } => level,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(levels, [Level::On, Level::Auto]);
    assert_eq!(scenario.faults[1].trigger, Trigger::Line(5));
}

#[test]
fn criterion_15_the_probe_works_with_the_time_and_position_triggers() {
    let scenario = read("tool-change-probe-box.toml").unwrap();
    assert!(matches!(scenario.faults[0].trigger, Trigger::Position(_)));
    assert!(scenario.faults[0].trigger.is_point());
    let by_time = parse_scenario("t.toml", &one("level = \"auto\"\ntime = 2.5")).unwrap();
    assert_eq!(by_time.faults[0].trigger, Trigger::Time(ticks_of(2.5)));
}

#[test]
fn criterion_15_a_duration_on_the_probe_fails_at_the_key() {
    assert_eq!(
        error_of("bad-fault-probe-duration.toml"),
        "bad-fault-probe-duration.toml:7:12: `duration` is not a key of the pin \"probe\": a probe forced stays until a fault sets it \"auto\""
    );
}

#[test]
fn criterion_15_a_level_the_probe_does_not_know_fails_at_the_value() {
    assert_eq!(
        error_of("bad-fault-probe-level.toml"),
        "bad-fault-probe-level.toml:6:9: `level` must be \"on\", \"off\" or \"auto\" for the pin \"probe\""
    );
}

#[test]
fn auto_is_the_probe_s_only() {
    assert_eq!(
        error_of("bad-fault-door-auto.toml"),
        "bad-fault-door-auto.toml:6:9: `level` must be \"on\" or \"off\""
    );
}

#[test]
fn the_probe_is_no_control_input() {
    assert_eq!(Pin::parse("probe"), Some(Pin::Probe));
    assert_eq!(Pin::Probe.name(), "probe");
    assert_eq!(Pin::Probe.letter(), 'P');
    assert!(!Pin::ALL.contains(&Pin::Probe));
    assert_eq!(Pin::Probe.bit(), None);
    assert!(!Pin::Probe.is_critical());
    assert_eq!(Pin::WORDS.last(), Some(&"probe"));
    // `P` is no letter of a control mask: `Pn:` lists it first, the dump's `inputs` never.
    assert_eq!(PinMask::from_letters("P"), None);
}

#[test]
fn a_probe_fault_survives_the_round_trip_through_faults_toml() {
    let faults = read("tool-change-probe-recover.toml").unwrap().faults;
    let printed = faults_toml(&faults);
    assert!(
        printed.contains("pin = \"probe\"\nlevel = \"auto\""),
        "{printed}"
    );
    let again = parse_scenario("again.toml", &format!("format_version = 1\n{printed}")).unwrap();
    assert_eq!(
        again.faults.iter().map(|f| f.kind).collect::<Vec<_>>(),
        faults.iter().map(|f| f.kind).collect::<Vec<_>>()
    );
}

#[test]
fn a_probe_fault_makes_the_run_press_inputs_with_header_4() {
    let faults = read("tool-change-probe-closed.toml").unwrap().faults;
    let inputs = inputs_text(None, &Machine::generic_3axis(), &faults, 16_000_000).unwrap();
    assert!(inputs.starts_with("machsim-inputs 4\n"), "{inputs}");
}
