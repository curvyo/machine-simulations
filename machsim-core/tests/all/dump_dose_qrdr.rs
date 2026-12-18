//! Spec qrdr part C (criteria 20, 26) and part D (criteria 29, 31 to 33): the dump's `laser` key and warnings.

use machsim_core::dump::{self, Input, LineCounts, Reads, Reason, Transport};
use machsim_core::{FirmwareEvent, Machine};
use serde_json::Value;

use crate::dose_qrdr::{events, machine, sheet};

fn dump_of(name: &str, machine: &Machine, with_sheet: bool) -> Value {
    let events: Vec<FirmwareEvent> = events(name);
    let sheet = sheet("plywood-3mm");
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
        sheet: with_sheet.then_some(&sheet),
    });
    serde_json::from_str(&dump.to_line()).unwrap()
}

#[test]
fn c26_the_end_dump_lists_the_five_s_values_with_watts_time_and_energy() {
    let dump = dump_of(
        "laser-power-grid.events.txt.gz",
        &machine("diode-laser-curve"),
        true,
    );
    let laser = &dump["laser"];
    assert_eq!(laser["power_w"], 10.0);
    assert_eq!(laser["s_max"], 1000.0);
    assert_eq!(laser["curve"][1], serde_json::json!([100.0, 0.5]));
    let rows = laser["by_s"].as_array().unwrap();
    let s: Vec<f64> = rows.iter().map(|r| r["s"].as_f64().unwrap()).collect();
    assert_eq!(s, [100.0, 250.0, 500.0, 750.0, 1000.0]);
    let watts: Vec<f64> = rows.iter().map(|r| r["watts"].as_f64().unwrap()).collect();
    assert_eq!(watts, [0.5, 2.563, 6.0, 8.0, 10.0]);
    let energy: f64 = rows.iter().map(|r| r["energy_j"].as_f64().unwrap()).sum();
    assert!((laser["energy_j"].as_f64().unwrap() - energy).abs() < 0.003);
    assert_eq!(
        laser["beam_ns"].as_u64().unwrap(),
        rows.iter()
            .map(|r| r["time_ns"].as_u64().unwrap())
            .sum::<u64>()
    );
    assert!(laser["travel"]["x1"].as_f64().unwrap() >= 20.0);
    // The spindle's rpm is the S in effect at the end (the last Q 0).
    assert_eq!(dump["spindle"]["rpm"], 0);
}

#[test]
fn c20_the_dumps_energy_is_the_sum_of_the_dose_map() {
    let dump = dump_of(
        "laser-line.events.txt.gz",
        &machine("diode-laser-10w"),
        true,
    );
    let joules = dump["laser"]["energy_j"].as_f64().unwrap();
    let run =
        crate::dose_qrdr::run_of("laser-line.events.txt.gz", "diode-laser-10w", "plywood-3mm");
    let sum: f64 = run
        .map()
        .unwrap()
        .values()
        .iter()
        .map(|v| f64::from(*v) / 1e6)
        .sum::<f64>()
        * 0.01;
    assert!(
        (sum - joules).abs() <= joules * 0.005,
        "{sum} against {joules}"
    );
    assert!(dump["laser"]["marked"].is_object());
    assert!(
        dump["laser"]["cut_area_mm2"].as_f64().unwrap() > 0.0,
        "M3 cuts through at the slow start"
    );
}

#[test]
fn a_mill_has_a_null_laser_key() {
    let dump = dump_of("laser-line.events.txt.gz", &Machine::generic_3axis(), false);
    assert!(dump["laser"].is_null());
}

#[test]
fn c29_the_frames_dump_has_travel_and_marked_boxes_that_nest() {
    let dump = dump_of(
        "laser-frame.events.txt.gz",
        &machine("diode-laser-10w"),
        true,
    );
    let laser = &dump["laser"];
    let get = |key: &str, edge: &str| laser[key][edge].as_f64().unwrap();
    assert_eq!(
        (
            get("travel", "x0"),
            get("travel", "y0"),
            get("travel", "x1"),
            get("travel", "y1")
        ),
        (0.0, 0.0, 260.0, 180.0)
    );
    assert!(
        get("marked", "x0") >= get("travel", "x0") && get("marked", "x1") <= get("travel", "x1")
    );
    assert!((get("marked", "x0") - 20.0).abs() <= 0.3 && (get("marked", "x1") - 40.0).abs() <= 0.3);
}

#[test]
fn c31_c32_the_warnings_carry_kind_time_position_and_s() {
    let dump = dump_of(
        "laser-still.events.txt.gz",
        &machine("diode-laser-10w"),
        true,
    );
    let warnings = dump["warnings"].as_array().unwrap();
    let still: Vec<&Value> = warnings
        .iter()
        .filter(|w| w["kind"] == "beam_on_still")
        .collect();
    assert_eq!(still.len(), 1, "{warnings:?}");
    assert_eq!(still[0]["s"], 300);
    assert_eq!(still[0]["position"]["x"], 1.0);
    assert!(still[0]["time_ns"].as_u64().unwrap() > 0);
    let outside = dump_of(
        "laser-outside.events.txt.gz",
        &machine("diode-laser-10w"),
        true,
    );
    let kinds: Vec<&str> = outside["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds.iter().filter(|k| **k == "beam_outside_sheet").count(),
        1,
        "{kinds:?}"
    );
}

#[test]
fn c33_two_dumps_of_the_same_events_are_equal() {
    let a = dump_of(
        "laser-line-2pass.events.txt.gz",
        &machine("diode-laser-10w"),
        true,
    );
    let b = dump_of(
        "laser-line-2pass.events.txt.gz",
        &machine("diode-laser-10w"),
        true,
    );
    assert_eq!(a, b);
}
