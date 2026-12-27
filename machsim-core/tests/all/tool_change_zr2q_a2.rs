//! Spec zr2q part A-ii on the core: the recorded runs of the real grblHAL with the setter forced closed and open
//! (`tests/fixtures/tool-change-probe-*`, README there): criteria 12, 13 and 15 as the firmware wrote them. Expected values are
//! the spec's and the firmware's own, written by hand.

use machsim_core::homing::FirmwareState;
use machsim_core::{ClockRate, FirmwareEvent, MachineState, ToolNumber, parse_events};
use serde_json::Value;

use crate::support::fixture;

fn run(name: &str) -> (Vec<FirmwareEvent>, Value) {
    let events = parse_events(
        &fixture(&format!("{name}.events.txt.gz")),
        ClockRate::GRBLHAL_SIM,
    )
    .unwrap();
    let dump = serde_json::from_str(&fixture(&format!("{name}.dump.json"))).unwrap();
    (events, dump)
}

/// The tags of the events this part is about, in the file's order: `T n`, `U n`, `A n`, `P 0|1`, `F n`.
fn story(events: &[FirmwareEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            FirmwareEvent::ToolChanged { tool, .. } => Some(format!("T {}", tool.0)),
            FirmwareEvent::Mounted { tool, .. } => Some(format!("U {}", tool.0)),
            FirmwareEvent::Alarm { code, .. } => Some(format!("A {code}")),
            FirmwareEvent::Probe { triggered, .. } => Some(format!("P {}", u8::from(*triggered))),
            FirmwareEvent::FaultPoint { n, .. } => Some(format!("F {n}")),
            _ => None,
        })
        .collect()
}

fn fault_of(dump: &Value) -> &Value {
    &dump["faults"][0]
}

#[test]
fn criterion_12_a_setter_closed_before_the_probe_move_is_the_firmwares_alarm_4() {
    let (events, dump) = run("tool-change-probe-closed");
    assert_eq!(dump["alarms"].as_array().unwrap().len(), 1);
    assert_eq!(dump["alarms"][0]["code"], 4);
    let fault = fault_of(&dump);
    assert_eq!(fault["fired"], true);
    assert_eq!(fault["effect"], "firmware");
    assert_eq!(fault["kind"], "input");
    assert_eq!(fault["trigger"]["line"], 6);
    assert_eq!(fault["detail"]["pin"], "probe");
    assert_eq!(fault["detail"]["level"], "on");
    // The firmware stands in its alarm at the setter, Z at the G59.3 Z, and its status shows the closed probe.
    let status = dump["firmware"]["status"]["raw"].as_str().unwrap();
    assert!(
        status.starts_with("<Alarm") && status.contains("|Pn:P|"),
        "{status}"
    );
    assert_eq!(dump["position"]["z"], -40.0);
    let states: Vec<&str> = dump["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["state"].as_str().unwrap())
        .collect();
    assert_eq!(states.last(), Some(&"alarm"));
    // The change of T2 never ended: T1 stays, nothing says T 2.
    let story = story(&events);
    assert!(!story.contains(&"T 2".to_owned()), "{story:?}");
    assert_eq!(dump["tool"], 1);
    let state = {
        let machine = machsim_core::config::parse_machine(
            "limits-setter-router",
            &std::fs::read_to_string(
                crate::support::fixture_dir()
                    .join("../../config/machines/limits-setter-router.toml"),
            )
            .unwrap(),
        )
        .unwrap();
        let mut state = MachineState::new(&machine.machine);
        for event in &events {
            state.apply(event).unwrap();
        }
        state
    };
    assert_eq!(state.tool(), Some(ToolNumber(1)));
}

#[test]
fn criterion_13_the_probe_model_goes_back_to_the_firmwares_tool_after_the_alarm() {
    for name in ["tool-change-probe-closed", "tool-change-probe-open"] {
        let (events, _) = run(name);
        let story = story(&events);
        let at = story.iter().position(|s| s == "F 0").unwrap();
        let after: Vec<&str> = story[at..].iter().map(String::as_str).collect();
        // `U 2` at the probe start, the alarm, then the hook's end call: the firmware's current tool, T1 (adrs D3).
        let u = after.iter().position(|s| *s == "U 2").unwrap();
        let a = after.iter().position(|s| s.starts_with("A ")).unwrap();
        let back = after.iter().rposition(|s| *s == "U 1").unwrap();
        assert!(u < a && a < back, "{name}: {after:?}");
        assert_eq!(after.last(), Some(&"U 1"), "{name}: {after:?}");
        assert!(!after.contains(&"T 2"), "{name}: {after:?}");
    }
}

#[test]
fn criterion_12_a_setter_never_hit_is_alarm_5_after_the_whole_search_travel() {
    let (events, dump) = run("tool-change-probe-open");
    assert_eq!(dump["alarms"][0]["code"], 5);
    assert_eq!(fault_of(&dump)["detail"]["level"], "off");
    // The default `$342` is 30 mm below the G59.3 Z (-40): the search ends at -70 and `$#` says the probe did not touch.
    assert_eq!(dump["position"]["z"], -70.0);
    let prb = &dump["firmware"]["offsets"]["PRB"];
    assert_eq!(prb["ok"], false, "{prb}");
    assert_eq!(prb["position"][2], -70.0);
    let status = dump["firmware"]["status"]["raw"].as_str().unwrap();
    assert!(
        status.starts_with("<Alarm") && !status.contains("Pn:"),
        "{status}"
    );
    // After the forced level (the fault stands at the line before T2 M6) the probe never closes again.
    let story = story(&events);
    let f = story.iter().position(|s| s == "F 0").unwrap();
    assert!(
        story[f..].iter().all(|s| !s.starts_with("P ")),
        "{:?}",
        &story[f..]
    );
    let last_state = events.iter().rev().find_map(|event| match event {
        FirmwareEvent::State { state, .. } => Some(*state),
        _ => None,
    });
    assert_eq!(last_state, Some(FirmwareState::Alarm));
}

#[test]
fn criterion_15_a_position_box_at_the_setter_scripts_the_failure_of_one_change() {
    let (events, dump) = run("tool-change-probe-box");
    assert_eq!(dump["alarms"][0]["code"], 5);
    assert_eq!(dump["position"]["z"], -70.0);
    assert_eq!(dump["tool"], Value::Null);
    let fault = fault_of(&dump);
    assert_eq!(fault["fired"], true);
    assert!(fault["trigger"]["position"]["x"].is_array());
    // The box was reached at the setter's X and Y above the G59.3 Z.
    let at = &fault["position"];
    let (x, y, z) = (
        at["x"].as_f64().unwrap(),
        at["y"].as_f64().unwrap(),
        at["z"].as_f64().unwrap(),
    );
    assert!(
        (248.0..=252.0).contains(&x) && (148.0..=152.0).contains(&y),
        "{at}"
    );
    assert!((-40.0..=0.0).contains(&z), "{at}");
    // The firmware's U 2 comes after the fault and the alarm last: with no tool before, the model goes back to tool 0.
    assert_eq!(story(&events).last().map(String::as_str), Some("U 0"));
}
