//! Spec ds2m criteria 6, 6a, 7 and 7a in the core: the recorded runs of the built grblHAL replayed on the model machines.
//! Expected values are the spec's, written by hand; the recordings are `tests/fixtures/lost-steps-*.events.txt.gz`.

use machsim_core::config::parse_machine;
use machsim_core::dump::{self, Input, LineCounts, Reads, Reason, Transport};
use machsim_core::{ClockRate, Machine, parse_events};
use serde_json::Value;

use crate::support::{fixture, fixture_dir};

fn machine_file(name: &str) -> Machine {
    let path = fixture_dir().join(format!("lost-steps-config/machines/{name}.toml"));
    parse_machine(name, &std::fs::read_to_string(path).unwrap())
        .unwrap()
        .machine
}

fn dump_of(machine: &Machine, recording: &str) -> Value {
    let events = parse_events(&fixture(recording), ClockRate::GRBLHAL_SIM).unwrap();
    let dump = dump::build(&Input {
        reason: Reason::End,
        scenario: None,
        job: None,
        machine,
        events: &events,
        reads: &Reads::default(),
        lines: LineCounts::default(),
        transport: Transport::default(),
        tools: &machsim_core::cut::ToolTable::new(),
        sheet: None,
    });
    serde_json::from_str(&dump.to_line()).unwrap()
}

/// `(kind, cause, steps or 0, value)` of the slip warnings of one axis.
fn slips(dump: &Value, axis: &str) -> Vec<(String, String, i64, f64)> {
    dump["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| (w["kind"] == "near_limit" || w["kind"] == "lost_steps") && w["axis"] == axis)
        .map(|w| {
            (
                w["kind"].as_str().unwrap().to_owned(),
                w["cause"].as_str().unwrap().to_owned(),
                w["steps"].as_i64().unwrap_or(0),
                w["value"].as_f64().unwrap(),
            )
        })
        .collect()
}

fn row(kind: &str, cause: &str, steps: i64, value: f64) -> (String, String, i64, f64) {
    (kind.to_owned(), cause.to_owned(), steps, value)
}

/// Criteria 6 and 7: the five levels; silence up to level 3, two nearness warnings per leg at level 4, and at level 5 a stall
/// out (-128) and one back (+64).
#[test]
fn c06_c07_the_recorded_five_levels_warn_at_four_and_lose_steps_at_five() {
    let dump = dump_of(
        &machine_file("model-accel"),
        "lost-steps-levels.events.txt.gz",
    );
    let near_accel = |value| row("near_limit", "accel", 0, value);
    let near_rate = |value| row("near_limit", "rate", 0, value);
    let want = [
        near_accel(36.023),
        near_rate(900.496),
        near_accel(36.023),
        near_rate(900.496),
        near_accel(36.373),
        row("lost_steps", "accel", -128, 40.201),
        near_rate(900.255),
        near_accel(36.373),
        row("lost_steps", "accel", 64, 40.201),
        near_rate(900.255),
    ];
    assert_eq!(slips(&dump, "x"), want);
    assert_eq!(dump["warnings"].as_array().unwrap().len(), 10);
    assert_eq!(dump["lost_steps"]["x"], -64);
    assert_eq!(dump["commanded"]["x"], 100.0);
    assert_eq!(dump["position"]["x"], 99.744);
}

/// Criterion 6a: Curvyo's pattern at three levels.
#[test]
fn c06a_the_recorded_pattern_is_silent_at_781_warns_at_976_and_loses_steps_at_1220() {
    let model = machine_file("model");
    let quiet = dump_of(&model, "lost-steps-pattern-781.events.txt.gz");
    assert!(quiet["warnings"].as_array().unwrap().is_empty());
    assert_eq!(quiet["position"], quiet["commanded"]);

    let warn = dump_of(&model, "lost-steps-pattern-976.events.txt.gz");
    for axis in ["x", "y"] {
        let all = slips(&warn, axis);
        assert_eq!(all.len(), 12, "{axis}");
        assert!(
            all.iter()
                .all(|(kind, cause, _, _)| kind == "near_limit" && cause == "rate")
        );
    }
    assert_eq!(
        warn["lost_steps"],
        serde_json::json!({"x": 0, "y": 0, "z": 0})
    );

    let lost = dump_of(&model, "lost-steps-pattern-1220.events.txt.gz");
    let count = |axis: &str, kind: &str| {
        slips(&lost, axis)
            .iter()
            .filter(|(k, ..)| k == kind)
            .count()
    };
    assert_eq!(
        [
            count("x", "near_limit"),
            count("y", "near_limit"),
            count("x", "lost_steps"),
            count("y", "lost_steps")
        ],
        [12, 12, 12, 12]
    );
    assert!(
        slips(&lost, "x")
            .iter()
            .all(|(.., cause, _, _)| cause != "accel")
    );
    assert_eq!(
        lost["lost_steps"],
        serde_json::json!({"x": -384, "y": -384, "z": 0})
    );
    assert_eq!(lost["commanded"]["x"], 100.0);
    assert_eq!(lost["position"]["x"], 98.464);
    assert_eq!(lost["position"]["y"], 98.464);
}

/// Criterion 7: the same recording twice gives the same dump.
#[test]
fn c07_replaying_the_same_events_twice_gives_the_same_warnings() {
    let model = machine_file("model");
    let text = |dump: Value| serde_json::to_string(&dump).unwrap();
    assert_eq!(
        text(dump_of(&model, "lost-steps-pattern-1220.events.txt.gz")),
        text(dump_of(&model, "lost-steps-pattern-1220.events.txt.gz"))
    );
}

/// Criterion 7a: a limit just above the firmware's own `$120` loses steps in a normal job (`laser-power-grid`, `$120 = 10`).
#[test]
fn c07a_a_limit_close_above_the_firmwares_acceleration_loses_steps_in_a_normal_job() {
    let laser = |accel: u32| {
        let text = std::fs::read_to_string(
            fixture_dir().join("../../config/machines/diode-laser-10w.toml"),
        )
        .unwrap()
        .replacen(
            "[axis.x]\nsteps_per_mm = 250\n",
            &format!("[axis.x]\nsteps_per_mm = 250\nmax_accel = {accel}\n"),
            1,
        );
        parse_machine("laser.toml", &text).unwrap().machine
    };
    let close = dump_of(&laser(12), "laser-power-grid.events.txt.gz");
    let lost: Vec<_> = slips(&close, "x")
        .into_iter()
        .filter(|(kind, ..)| kind == "lost_steps")
        .collect();
    assert_eq!(lost.len(), 8, "{lost:?}");
    assert!(lost.iter().all(|(_, cause, ..)| cause == "accel"));
    let roomy = dump_of(&laser(20), "laser-power-grid.events.txt.gz");
    assert!(
        slips(&roomy, "x")
            .iter()
            .all(|(kind, ..)| kind != "lost_steps")
    );
    assert!(slips(&roomy, "y").is_empty());
}
