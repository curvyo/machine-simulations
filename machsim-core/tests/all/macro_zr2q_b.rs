//! Spec zr2q part B on the core (criteria 18, 19, 22, 25): the machine file's `macro`, the parameter lines a macro changer is sent,
//! the refusal of a `$341` there, and the dump's `changer`. Expected values are the spec's, written by hand.

use machsim_core::config::parse_machine;
use machsim_core::dump::{self, Input, LineCounts, Reads, Reason, Transport};
use machsim_core::tool_change::{Refusal, macro_setup};
use machsim_core::{ClockRate, Machine, parse_events};

fn read(path: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(path),
    )
    .unwrap()
}

fn atc() -> machsim_core::config::MachineConfig {
    parse_machine("atc-router.toml", &read("config/machines/atc-router.toml")).unwrap()
}

#[test]
fn criterion_18_the_shipped_atc_router_names_its_macro_and_does_not_wait() {
    let config = atc();
    let macro_ref = config
        .changer_macro
        .as_ref()
        .expect("atc-router has a macro");
    assert_eq!(macro_ref.name, "atc-router");
    assert_eq!(config.changer.change_time().0, 0, "change_time_s is 0");
    assert!(config.setter.is_some(), "the macro measures on a setter");
}

#[test]
fn criterion_19_the_lines_after_the_settings_are_the_racks_numbers_and_each_slots_number() {
    let lines = macro_setup(Some(&atc()), None).unwrap().unwrap();
    assert_eq!(
        lines,
        [
            "#<_tc_rack_x>=150",
            "#<_tc_rack_y>=380",
            "#<_tc_rack_z>=0",
            "#<_tc_pitch>=50",
            "#1001=1",
            "#1002=2",
            "#1003=3",
            "#1004=4",
            "#1005=5",
            "#1006=6",
        ]
    );
}

#[test]
fn criterion_19_a_changed_rack_changes_only_the_number() {
    let text = read("config/machines/atc-router.toml").replace("rack_x = 150", "rack_x = 200");
    let moved = parse_machine("copy.toml", &text).unwrap();
    let lines = macro_setup(Some(&moved), None).unwrap().unwrap();
    assert_eq!(lines[0], "#<_tc_rack_x>=200");
    assert_eq!(
        lines[1..],
        macro_setup(Some(&atc()), None).unwrap().unwrap()[1..]
    );
}

#[test]
fn criterion_19_a_slot_number_is_sent_under_its_tools_number() {
    let text =
        read("config/machines/atc-router.toml").replace("slot = 2\ntool = 2", "slot = 2\ntool = 7");
    let lines = macro_setup(Some(&parse_machine("copy.toml", &text).unwrap()), None)
        .unwrap()
        .unwrap();
    assert!(lines.contains(&"#1007=2".to_owned()), "{lines:?}");
    assert!(!lines.contains(&"#1002=2".to_owned()), "{lines:?}");
}

#[test]
fn criterion_18_a_machine_without_a_macro_gets_no_line() {
    let hobby = parse_machine("h", &read("config/machines/hobby-router.toml")).unwrap();
    assert_eq!(macro_setup(Some(&hobby), None), Ok(None));
    assert_eq!(macro_setup(None, Some(3)), Ok(None));
}

#[test]
fn criterion_18_any_341_on_a_macro_machine_is_refused() {
    for mode in [0, 1, 3, 4] {
        assert_eq!(
            macro_setup(Some(&atc()), Some(mode)),
            Err(Refusal::Macro(mode))
        );
    }
    let text = Refusal::Macro(3).to_string();
    assert!(text.contains("$341=3") && text.contains("macro"), "{text}");
}

#[test]
fn criterion_25_a_macro_on_a_manual_machine_names_the_key() {
    let text = read("config/machines/hobby-router.toml").replacen(
        "[changer]\n",
        "[changer]\nmacro = \"x\"\n",
        1,
    );
    let error = parse_machine("hobby.toml", &text).unwrap_err();
    assert_eq!(error.file, "hobby.toml");
    // Like every value error of the file, the error stands at the value.
    let (line, column) = position_of(&text, "\"x\"");
    assert_eq!((error.line, error.column), (line, column), "{error}");
    assert!(
        error.message.contains("macro") && error.message.contains("magazine"),
        "{error}"
    );
}

#[test]
fn criterion_25_a_name_that_leaves_the_macros_folder_is_refused() {
    for name in ["", "../x", "a/b", ".hidden", "a b"] {
        let text = read("config/machines/atc-router.toml").replacen(
            "macro = \"atc-router\"",
            &format!("macro = \"{name}\""),
            1,
        );
        let error = parse_machine("atc.toml", &text).unwrap_err();
        assert!(error.message.contains("macro"), "{name:?}: {error}");
        let (line, column) = position_of(&text, &format!("\"{name}\""));
        assert_eq!(
            (error.line, error.column),
            (line, column),
            "{name:?}: {error}"
        );
    }
}

#[test]
fn criterion_25_the_position_of_the_key_is_kept_for_the_folder_check() {
    let config = atc();
    let macro_ref = config.changer_macro.unwrap();
    let text = read("config/machines/atc-router.toml");
    assert_eq!(
        (macro_ref.line, macro_ref.column),
        position_of(&text, "\"atc-router\"")
    );
}

/// 1-based line and column of the first `needle`.
fn position_of(text: &str, needle: &str) -> (usize, usize) {
    let offset = text.find(needle).unwrap();
    let before = &text[..offset];
    (
        before.matches('\n').count() + 1,
        before.rsplit('\n').next().unwrap().chars().count() + 1,
    )
}

fn dump_with_changer(events: &str) -> serde_json::Value {
    let config = atc();
    let events = parse_events(events, ClockRate::GRBLHAL_SIM).unwrap();
    let machine: Machine = config.machine.clone();
    let dump = dump::build(&Input {
        reason: Reason::End,
        scenario: None,
        job: None,
        machine: &machine,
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

#[test]
fn criterion_22_the_tool_in_the_spindle_leaves_its_slot_empty() {
    let json = dump_with_changer("10 T 1\n20 T 2\n");
    let changer = &json["changer"];
    assert_eq!(changer["in_spindle"], 2);
    assert_eq!(changer["source"], "model");
    let slots = changer["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 6);
    for (index, slot) in slots.iter().enumerate() {
        let n = index as u64 + 1;
        assert_eq!(slot["slot"], n);
        assert_eq!(slot["tool"], n);
        assert_eq!(slot["present"], n != 2, "slot {n}");
    }
    assert_eq!(json["tool"], 2);
}

#[test]
fn criterion_22_without_a_tool_every_slot_is_present_and_the_spindle_is_null() {
    let json = dump_with_changer("10 I 1\n");
    assert!(json["changer"]["in_spindle"].is_null());
    assert!(
        json["changer"]["slots"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["present"] == true)
    );
}

#[test]
fn criterion_22_a_manual_changer_has_no_key() {
    let hobby = parse_machine("h", &read("config/machines/hobby-router.toml")).unwrap();
    let dump = dump::build(&Input {
        reason: Reason::End,
        scenario: None,
        job: None,
        machine: &hobby.machine,
        events: &[],
        reads: &Reads::default(),
        lines: LineCounts::default(),
        tools: &machsim_core::cut::ToolTable::new(),
        transport: Transport::default(),
        sheet: None,
    })
    .with_changer(&hobby.changer);
    let json: serde_json::Value = serde_json::from_str(&dump.to_line()).unwrap();
    assert!(json.get("changer").is_none(), "{json}");
}

// ---------------------------------------------------------------- the recorded runs (criteria 20, 22, 23, 24, default suite)

use machsim_core::{FirmwareEvent, MachineState};

use crate::support::fixture;

/// A recorded run of `atc-router` (`tests/fixtures/README.md`): its events, its dump, and the machine.
fn recorded(name: &str) -> (Vec<FirmwareEvent>, serde_json::Value) {
    let events = parse_events(
        &fixture(&format!("{name}.events.txt.gz")),
        ClockRate::GRBLHAL_SIM,
    )
    .unwrap();
    let dump = serde_json::from_str(&fixture(&format!("{name}.dump.json"))).unwrap();
    (events, dump)
}

/// The machine position in mm after every event, with the event's index.
fn positions(events: &[FirmwareEvent]) -> Vec<(usize, [f64; 3])> {
    let mut state = MachineState::new(&atc().machine);
    let mut out = Vec::new();
    for (index, event) in events.iter().enumerate() {
        state.apply(event).unwrap();
        if matches!(event, FirmwareEvent::Step { .. }) {
            let p = state.position();
            out.push((index, [p[0].0, p[1].0, p[2].0]));
        }
    }
    out
}

fn reach(path: &[(usize, [f64; 3])], from: usize, target: [f64; 3]) -> usize {
    path.iter()
        .enumerate()
        .skip(from)
        .find(|(_, (_, at))| (0..3).all(|axis| (at[axis] - target[axis]).abs() <= 0.02))
        .unwrap_or_else(|| panic!("{target:?} is never reached after step {from}"))
        .0
}

#[test]
fn criterion_20_the_recorded_change_goes_slot_1_slot_2_setter_and_back_and_t2_comes_last() {
    let (events, dump) = recorded("tool-change-macro");
    let path = positions(&events);
    let mut at = reach(&path, 0, [300.0, 300.0, -20.0]);
    for target in [
        [150.0, 380.0, 0.0],   // slot 1, down
        [150.0, 380.0, 15.0],  // up
        [200.0, 380.0, 0.0],   // slot 2, down
        [200.0, 380.0, 15.0],  // up
        [420.0, 330.0, 15.0],  // over the setter
        [420.0, 330.0, -90.0], // the probe's contact
        [420.0, 330.0, 15.0],  // up
        [300.0, 300.0, -20.0], // where the change started
    ] {
        at = reach(&path, at, target);
    }
    let last_step = path[at].0;
    let t2 = events
        .iter()
        .position(|e| matches!(e, FirmwareEvent::ToolChanged { tool, .. } if tool.0 == 2))
        .expect("T 2");
    assert!(
        t2 > last_step,
        "T 2 (event {t2}) before the macro's last move (event {last_step})"
    );
    assert_eq!(dump["tool"], 2);
    assert!(
        dump.get("states").is_none(),
        "the state never was `Tool`: {}",
        dump["states"]
    );
    // The probe touched: one rising and one falling `P` line.
    let levels: Vec<bool> = events
        .iter()
        .filter_map(|e| match e {
            FirmwareEvent::Probe { triggered, .. } => Some(*triggered),
            _ => None,
        })
        .collect();
    assert_eq!(levels, [true, false]);
}

#[test]
fn criterion_22_and_24_the_recorded_dump_has_the_changer_and_the_macros_step_names() {
    let (_, dump) = recorded("tool-change-macro");
    assert_eq!(
        dump["messages"],
        serde_json::json!(["drop", "pick", "measure", "return"])
    );
    let changer = &dump["changer"];
    assert_eq!(changer["in_spindle"], 2);
    assert_eq!(changer["source"], "model");
    let present: Vec<bool> = changer["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|slot| slot["present"].as_bool().unwrap())
        .collect();
    assert_eq!(present, [true, false, true, true, true, true]);
    assert_eq!(dump["format_version"], 1);
}

#[test]
fn criterion_23_a_closed_setter_is_alarm_4_and_an_open_one_alarm_5_and_error_9_in_the_macro() {
    for (name, code, warned, z) in [
        ("tool-change-macro-closed", 4, true, 15.0),
        ("tool-change-macro-open", 5, true, -120.0),
    ] {
        let (events, dump) = recorded(name);
        assert_eq!(dump["alarms"].as_array().unwrap().len(), 1, "{name}");
        assert_eq!(dump["alarms"][0]["code"], code, "{name}");
        assert_eq!(dump["faults"][0]["fired"], true);
        assert_eq!(dump["faults"][0]["effect"], "firmware");
        assert_eq!(dump["tool"], 1, "{name}: T2 never came");
        let messages: Vec<&str> = dump["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m.as_str().unwrap())
            .collect();
        assert_eq!(
            messages.contains(&"Warning: error 9 in macro P99.macro"),
            warned,
            "{name}: {messages:?}"
        );
        assert!(
            messages.starts_with(&["drop", "pick", "measure"]),
            "{messages:?}"
        );
        assert!(
            events
                .iter()
                .all(|e| !matches!(e, FirmwareEvent::ToolChanged { tool, .. } if tool.0 == 2)),
            "{name}: T 2"
        );
        let end = positions(&events).last().unwrap().1;
        assert_eq!((end[0], end[1]), (420.0, 330.0), "{name}");
        assert!((end[2] - z).abs() <= 0.02, "{name}: Z {}", end[2]);
    }
}
