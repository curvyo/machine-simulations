//! Spec zr2q part A-i on the core: the `U` event (the tool the probe model measures with) and what reads it. Expected values
//! are the spec's, written by hand.

use std::fmt::Write;

use machsim_core::config::{parse_machine, parse_tools, probes_of};
use machsim_core::probe::{ContactModel, transitions};
use machsim_core::tool_change::{Refusal, mode_of, setup_line};
use machsim_core::{ClockRate, FirmwareEvent, ToolNumber, parse_events};

fn read(path: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(path),
    )
    .unwrap()
}

/// The probe router (setter at X 280, Y 160, top at Z -70) with the tools of `probe-tools` (T2 has a gauge length of 32.5).
fn model() -> (machsim_core::config::MachineConfig, ContactModel) {
    let machine =
        parse_machine("probe-router", &read("config/machines/probe-router.toml")).unwrap();
    let tools = parse_tools("probe-tools", &read("config/tools/probe-tools.toml"))
        .unwrap()
        .tools;
    let (probes, _) = probes_of("probe-router", &machine, None);
    let model = ContactModel::new(&machine.machine, probes, &tools).unwrap();
    (machine, model)
}

/// Event lines that move the tool tip over the setter (X 280 mm = 70 000 steps, Y 160 mm = 40 000) and then down `z_steps`
/// steps; `before` comes first.
fn approach(before: &str, z_steps: u32) -> String {
    let mut text = String::from(before);
    let mut tick = 10_u64;
    for (mask, count) in [(1_u32, 70_000_u32), (2, 40_000), (4, z_steps)] {
        for _ in 0..count {
            tick += 800;
            // direction bit set means negative: X and Y go up, Z goes down
            let dir = if mask == 4 { 4 } else { 0 };
            writeln!(text, "{tick} S {mask} {dir}").unwrap();
        }
    }
    text
}

fn levels(text: &str) -> Vec<(usize, bool)> {
    let (machine, model) = model();
    let events = parse_events(text, ClockRate::GRBLHAL_SIM).unwrap();
    transitions(&model.rules(), &machine.machine, &events)
        .unwrap()
        .iter()
        .map(|t| (t.index, t.triggered))
        .collect()
}

#[test]
fn the_u_event_parses_as_the_tool_the_probe_model_uses() {
    let events = parse_events("5 U 2\n9 T 2\n", ClockRate::GRBLHAL_SIM).unwrap();
    assert!(matches!(
        events[0],
        FirmwareEvent::Mounted { tool, .. } if tool == ToolNumber(2)
    ));
    assert!(matches!(events[1], FirmwareEvent::ToolChanged { .. }));
    let error = parse_events("5 U\n", ClockRate::GRBLHAL_SIM).unwrap_err();
    assert_eq!(error.line, 1);
}

/// Criterion 5: the probe levels follow the `U` tool before any `T` event. T2's gauge line triggers at Z -37.5 (9 375 steps
/// down), a tool without rules at the pad's top (Z -70: 17 500 steps).
#[test]
fn criterion_5_a_u_event_switches_the_tool_of_the_probe_levels() {
    let with_u = levels(&approach("5 U 2\n", 9_375));
    assert_eq!(with_u, vec![(70_000 + 40_000 + 9_375, true)]);
    // Without the `U` the model measures with tool 0 and sees nothing at that depth.
    assert_eq!(levels(&approach("", 9_375)), vec![]);
}

/// A later `T` event takes over from a `U`: the tool in the spindle is the one the probe model measures with again.
#[test]
fn the_latest_of_u_and_t_decides() {
    // T2 triggers at Z -37.5; a `T 1` at the end (gauge 40: triggers at Z -30, already passed) keeps the level.
    let mut text = approach("1 T 1\n5 U 2\n", 9_375);
    text.push_str("99999999 T 1\n");
    assert_eq!(levels(&text), vec![(1 + 70_000 + 40_000 + 9_375, true)]);
    // A `T 1` after a `U 2` whose gauge line (T1: 40 mm) stands lower than T1's trigger height ends in the same level; a tool
    // 1 `U` at the end does the same.
    let mut again = approach("5 U 2\n", 9_375);
    again.push_str("99999999 U 1\n");
    assert_eq!(levels(&again), vec![(70_000 + 40_000 + 9_375, true)]);
}

// ---------------------------------------------------------------- criterion 6: `touch_off_z` and the setup line

fn setter_machine(setter_extra: &str) -> String {
    read("config/machines/limits-router.toml")
        + &format!("\n[tool_setter]\nx = 250\ny = 150\ndiameter = 10\ntop_z = -90\n{setter_extra}")
}

#[test]
fn criterion_6_the_setup_line_names_the_setters_x_and_y_and_touch_off_z() {
    let config = parse_machine("m", &setter_machine("touch_off_z = -40\n")).unwrap();
    assert_eq!(
        setup_line(Some(&config), 3),
        Ok(Some("G10 L2 P9 X250.000 Y150.000 Z-40.000".to_owned()))
    );
    assert_eq!(setup_line(Some(&config), 2), setup_line(Some(&config), 3));
    for mode in [0, 1, 4] {
        assert_eq!(setup_line(Some(&config), mode), Ok(None), "$341={mode}");
    }
}

#[test]
fn criterion_6_a_mode_that_goes_to_the_setter_needs_the_setter_and_its_key() {
    let without_key = parse_machine("m", &setter_machine("")).unwrap();
    assert_eq!(
        setup_line(Some(&without_key), 3),
        Err(Refusal::NoTouchOffZ(3))
    );
    assert_eq!(
        setup_line(Some(&without_key), 2),
        Err(Refusal::NoTouchOffZ(2))
    );
    assert_eq!(setup_line(Some(&without_key), 1), Ok(None));
    let no_setter = parse_machine("m", &read("config/machines/limits-router.toml")).unwrap();
    assert_eq!(setup_line(Some(&no_setter), 3), Err(Refusal::NoSetter(3)));
    assert_eq!(setup_line(None, 3), Err(Refusal::NoSetter(3)));
}

#[test]
fn criterion_6_touch_off_z_outside_its_range_fails_at_the_value() {
    // top_z -90: a value at or below it, and one above the Z axis's travel_max (2), fail with file, line and column.
    for value in ["-90", "-120", "3"] {
        let text = setter_machine(&format!("touch_off_z = {value}\n"));
        let error = parse_machine("limits-setter.toml", &text).unwrap_err();
        let at = text
            .lines()
            .position(|l| l.starts_with("touch_off_z"))
            .unwrap()
            + 1;
        assert_eq!(error.file, "limits-setter.toml");
        assert_eq!((error.line, error.column), (at, 15), "{value}: {error}");
        assert!(error.message.contains("touch_off_z"), "{error}");
    }
    assert!(parse_machine("m", &setter_machine("touch_off_z = 2\n")).is_ok());
    assert!(parse_machine("m", &setter_machine("touch_off_z = -89.9\n")).is_ok());
}

#[test]
fn criterion_8_a_magazine_machine_without_a_macro_refuses_the_core_modes() {
    let config = parse_machine("atc", &read("config/machines/atc-router.toml")).unwrap();
    for mode in [1, 2, 3] {
        assert_eq!(
            setup_line(Some(&config), mode),
            Err(Refusal::Magazine(mode))
        );
    }
    assert_eq!(setup_line(Some(&config), 0), Ok(None));
}

#[test]
fn the_effective_mode_is_the_last_341_line() {
    assert_eq!(mode_of(["$22=9", "$341=3", "G10 L2 P1 X0"]), Some((3, 1)));
    assert_eq!(mode_of(["$341=3", "$341 = 0", "$3410=1"]), Some((0, 1)));
    assert_eq!(mode_of(["$22=9"]), None);
    assert_eq!(mode_of(["$341=x"]), None);
}

// ---------------------------------------------------------------- the recorded run (criteria 3 and 5, default suite)

use machsim_core::MachineState;

use crate::support::fixture;

/// The recorded demo: `tool-change-mode3.events.txt.gz` and its dump (`tests/fixtures/README.md`), the real firmware's own
/// touch-off at the setter of the limits setter router (X 250, Y 150, top at Z -90, G59.3 at Z -40) with T2 (gauge 32.5).
fn recorded() -> (
    machsim_core::config::MachineConfig,
    Vec<FirmwareEvent>,
    serde_json::Value,
) {
    let machine = parse_machine(
        "limits-setter-router",
        &read("config/machines/limits-setter-router.toml"),
    )
    .unwrap();
    let events = parse_events(
        &fixture("tool-change-mode3.events.txt.gz"),
        ClockRate::GRBLHAL_SIM,
    )
    .unwrap();
    let dump = serde_json::from_str(&fixture("tool-change-mode3.dump.json")).unwrap();
    (machine, events, dump)
}

fn position_after(
    machine: &machsim_core::config::MachineConfig,
    events: &[FirmwareEvent],
) -> [f64; 3] {
    let mut state = MachineState::new(&machine.machine);
    for event in events {
        state.apply(event).unwrap();
    }
    let p = state.position();
    [p[0].0, p[1].0, p[2].0]
}

fn near(got: [f64; 3], want: [f64; 3]) {
    for axis in 0..3 {
        assert!(
            (got[axis] - want[axis]).abs() <= 0.004 + 1e-9,
            "{got:?} vs {want:?}"
        );
    }
}

/// Criterion 3 on the recording: `T 2` comes once, after the return; the first `U` stands at the G59.3 position before
/// the first `P`; the contacts are at T2's height; the dump's states and offsets are the firmware's.
#[test]
fn criterion_3_the_recorded_touch_off_goes_to_the_setter_probes_twice_and_returns() {
    let (machine, events, dump) = recorded();
    let index = |wanted: &dyn Fn(&FirmwareEvent) -> bool| events.iter().position(wanted).unwrap();
    let u = index(&|e| matches!(e, FirmwareEvent::Mounted { tool, .. } if *tool == ToolNumber(2)));
    let first_p = index(&|e| matches!(e, FirmwareEvent::Probe { .. }));
    assert!(u < first_p, "U 2 before the first P");
    near(
        position_after(&machine, &events[..u]),
        [250.0, 150.0, -40.0],
    );
    let tool_changes: Vec<usize> = (0..events.len())
        .filter(|i| matches!(events[*i], FirmwareEvent::ToolChanged { .. }))
        .collect();
    assert_eq!(tool_changes.len(), 1);
    near(
        position_after(&machine, &events[..tool_changes[0]]),
        [100.0, 60.0, -20.0],
    );
    // After the `T` only the program's own `G0 X120` moves (X alone), and the probe's levels are two contacts, each with its release.
    assert!(events[tool_changes[0]..].iter().all(|e| match e {
        FirmwareEvent::Step { axes, .. } => axes.0 == 1,
        _ => true,
    }));
    let levels: Vec<bool> = events
        .iter()
        .filter_map(|e| match e {
            FirmwareEvent::Probe { triggered, .. } => Some(*triggered),
            _ => None,
        })
        .collect();
    assert_eq!(levels, [true, false, true, false]);

    let states: Vec<&str> = dump["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["state"].as_str().unwrap())
        .collect();
    assert_eq!(states, ["home", "idle", "tool", "idle"]);
    let offsets = &dump["firmware"]["offsets"];
    assert_eq!(offsets["G59.3"], serde_json::json!([250.0, 150.0, -40.0]));
    assert_eq!(
        offsets["PRB"]["position"],
        serde_json::json!([250.0, 150.0, -57.5])
    );
    assert_eq!(offsets["PRB"]["ok"], true);
    assert_eq!(offsets["TLR"], serde_json::json!([-57.5]));
    assert_eq!(offsets["TLO"], serde_json::json!([0.0, 0.0, 0.0]));
    assert_eq!(dump["tool"], 2);
}

/// Criterion 5 on the recording: the core's probe transitions are the tap's `P` lines, with the `U` event in the stream.
#[test]
fn criterion_5_the_recorded_p_lines_are_the_transitions_the_core_computes() {
    let (machine, events, _) = recorded();
    let tools = parse_tools("probe-tools", &read("config/tools/probe-tools.toml"))
        .unwrap()
        .tools;
    let (probes, _) = probes_of("limits-setter-router", &machine, None);
    let model = ContactModel::new(&machine.machine, probes, &tools).unwrap();
    let computed: Vec<(usize, bool)> = transitions(&model.rules(), &machine.machine, &events)
        .unwrap()
        .iter()
        .map(|t| {
            let before = events[..t.index]
                .iter()
                .filter(|e| !matches!(e, FirmwareEvent::Probe { .. }))
                .count();
            (before, t.triggered)
        })
        .collect();
    let mut others = 0_usize;
    let mut recorded = Vec::new();
    for event in &events {
        match event {
            FirmwareEvent::Probe { triggered, .. } => recorded.push((others - 1, *triggered)),
            _ => others += 1,
        }
    }
    assert_eq!(recorded.len(), 4);
    assert_eq!(computed, recorded);
}
