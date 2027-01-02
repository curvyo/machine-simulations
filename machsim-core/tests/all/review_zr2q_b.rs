//! Review findings of zr2q part B on the core: a tool that stands in two slots, and a `T0` that runs no change.

use machsim_core::config::{MachineConfig, parse_machine};
use machsim_core::dump::{self, Input, LineCounts, Reads, Reason, Transport};
use machsim_core::tool_change::macro_setup;
use machsim_core::{ClockRate, parse_events};

fn atc_with_spare() -> MachineConfig {
    // Slot 5 holds a second T2, a spare.
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../config/machines/atc-router.toml"),
    )
    .unwrap()
    .replace("slot = 5\ntool = 5", "slot = 5\ntool = 2");
    parse_machine("copy.toml", &text).unwrap()
}

fn dump_of(config: &MachineConfig, events: &str) -> serde_json::Value {
    let events = parse_events(events, ClockRate::GRBLHAL_SIM).unwrap();
    let dump = dump::build(&Input {
        reason: Reason::End,
        scenario: None,
        job: None,
        machine: &config.machine,
        events: &events,
        reads: &Reads::default(),
        lines: LineCounts::default(),
        tools: &machsim_core::cut::ToolTable::new(),
        transport: Transport::default(),
        sheet: None,
    })
    .with_changer(&config.changer);
    serde_json::from_str(&dump.to_line()).unwrap()
}

fn presence(json: &serde_json::Value) -> Vec<bool> {
    json["changer"]["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|slot| slot["present"].as_bool().unwrap())
        .collect()
}

#[test]
fn a_tool_in_two_slots_is_sent_once_under_its_first_slot() {
    let config = atc_with_spare();
    let lines = macro_setup(Some(&config), None).unwrap().unwrap();
    assert_eq!(config.changer.slot_of(machsim_core::ToolNumber(2)), Some(2));
    assert!(lines.contains(&"#1002=2".to_owned()), "{lines:?}");
    assert!(!lines.contains(&"#1002=5".to_owned()), "{lines:?}");
    assert_eq!(lines.len(), 4 + 5, "one line per tool: {lines:?}");
}

#[test]
fn a_tool_in_two_slots_leaves_only_the_slot_it_was_taken_from() {
    let json = dump_of(&atc_with_spare(), "10 T 2\n");
    assert_eq!(presence(&json), [true, false, true, true, true, true]);
}

#[test]
fn t0_puts_nothing_back_and_the_spindle_keeps_its_tool() {
    let config = atc_with_spare();
    let json = dump_of(&config, "10 T 1\n20 T 0\n");
    assert_eq!(json["tool"], 0);
    assert_eq!(json["changer"]["in_spindle"], 1);
    assert_eq!(presence(&json), [false, true, true, true, true, true]);
}

#[test]
fn t0_before_any_tool_leaves_every_slot_present_and_the_spindle_null() {
    let json = dump_of(&atc_with_spare(), "10 T 0\n");
    assert!(json["changer"]["in_spindle"].is_null());
    assert!(presence(&json).iter().all(|present| *present));
}
