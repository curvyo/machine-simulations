//! Spec anjs part A1 in the core: the machine keys, the inputs file, the physical position, the events `N`, `R` and `H`, the
//! switch and homing messages, the alarm table, the catalog's assumed switches and the stream format 15. Expected values are
//! written by hand from the spec.

use machsim_core::catalog::{Catalog, HOME_LINES, HOMING_OFF_LINE, Origin, homing_off_line};
use machsim_core::config::{parse_machine, probes_of};
use machsim_core::homing::{FirmwareState, Phase};
use machsim_core::playback::Playback;
use machsim_core::probe::{ContactModel, Probes};
use machsim_core::stream::{
    ClientMessage, FORMAT_VERSION, MachineInfo, ServerMessage, StreamError, WarningCode,
    decode_server, encode_server,
};
use machsim_core::switch::{End, Switch};
use machsim_core::{
    Axis, AxisConfig, ClockRate, FirmwareEvent, Machine, MachineState, Mm, Ns, Run, StepsPerMm,
    parse_events,
};

use crate::support::fixture;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn shipped(stem: &str) -> String {
    std::fs::read_to_string(root().join(format!("config/machines/{stem}.toml"))).unwrap()
}

fn limits_router() -> Machine {
    parse_machine("limits-router", &shipped("limits-router"))
        .unwrap()
        .machine
}

/// A one-line machine file with the keys of `x` after the X axis' travel 0..300.
fn file_with(x_keys: &str) -> String {
    format!(
        "format_version = 1\nname = \"t\"\n[axis.x]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 300\n{x_keys}\n\
         [axis.y]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 200\n\
         [axis.z]\nsteps_per_mm = 250\ntravel_min = -100\ntravel_max = 0\n"
    )
}

fn error_of(x_keys: &str) -> String {
    parse_machine("m.toml", &file_with(x_keys))
        .unwrap_err()
        .to_string()
}

#[test]
fn c1_bad_switch_keys_fail_with_one_line_naming_the_key() {
    for (keys, key) in [
        ("limit_min = -10.001", "limit_min"),
        ("limit_max = 310.001", "limit_max"),
        ("limit_min = 5\nlimit_max = 5", "limit_max"),
        ("limit_min = 5\nlimit_max = 4", "limit_max"),
        ("start = 301", "start"),
        ("start = -0.5", "start"),
        ("limit_contact = \"maybe\"", "limit_contact"),
        ("limit_min = \"a\"", "limit_min"),
    ] {
        let error = error_of(keys);
        assert!(error.starts_with("m.toml:"), "{keys}: {error}");
        assert!(error.contains(&format!("`{key}`")), "{keys}: {error}");
        assert_eq!(error.lines().count(), 1, "{keys}: {error}");
    }
}

#[test]
fn c1_a_switch_in_the_switch_zone_loads_and_so_does_a_file_without_keys() {
    let machine = parse_machine("m.toml", &file_with("limit_min = -10\nlimit_max = 310"))
        .unwrap()
        .machine;
    assert_eq!(machine.switches().len(), 2);
    let plain = parse_machine("m.toml", &file_with("")).unwrap().machine;
    assert!(plain.switches().is_empty());
    assert_eq!(plain.start(Axis(0)), Mm(0.0));
}

#[test]
fn c1_normally_closed_switches_come_with_part_a2() {
    let error = error_of("limit_min = 1\nlimit_contact = \"nc\"");
    assert!(
        error.contains("part A2") && error.contains("`limit_contact`"),
        "{error}"
    );
    parse_machine(
        "m.toml",
        &file_with("limit_min = 1\nlimit_contact = \"no\""),
    )
    .unwrap();
}

fn inputs_text(machine: &Machine) -> String {
    ContactModel::new(
        machine,
        Probes::default(),
        &machsim_core::cut::ToolTable::new(),
    )
    .unwrap()
    .rules()
    .text()
}

#[test]
fn c2_limits_router_writes_the_inputs_file_of_the_fixture() {
    assert_eq!(
        inputs_text(&limits_router()),
        fixture("inputs/limits-router.txt")
    );
}

#[test]
fn c2_a_machine_without_switches_keeps_the_probe_header() {
    let config = parse_machine("probe-router", &shipped("probe-router")).unwrap();
    let (probes, _) = probes_of("probe-router", &config, Some(Mm(-60.0)));
    let tools = machsim_core::config::parse_tools(
        "probe-tools",
        &std::fs::read_to_string(root().join("config/tools/probe-tools.toml")).unwrap(),
    )
    .unwrap()
    .tools;
    let text = ContactModel::new(&config.machine, probes, &tools)
        .unwrap()
        .rules()
        .text();
    assert!(text.starts_with("machsim-probe 1\n"), "{text}");
    assert!(!text.contains("limit"));
    assert!(
        ContactModel::new(
            &Machine::generic_3axis(),
            Probes::default(),
            &machsim_core::cut::ToolTable::new()
        )
        .is_none()
    );
}

#[test]
fn c3_the_machine_stands_at_its_start_and_a_step_moves_it_from_there() {
    let machine = limits_router();
    let mut state = MachineState::new(&machine);
    assert_eq!(state.position(), [Mm(150.0), Mm(100.0), Mm(-50.0)]);
    state
        .apply(&parse_events("0 S 1 1\n", ClockRate::GRBLHAL_SIM).unwrap()[0])
        .unwrap();
    assert_eq!(state.position()[0], Mm(150.0 - 0.004));
}

#[test]
fn c12_the_probe_box_moves_with_the_start() {
    let plain = parse_machine("probe-router", &shipped("probe-router")).unwrap();
    let text = shipped("probe-router").replace(
        "[axis.x]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 300\n",
        "[axis.x]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 300\nstart = 10\n",
    );
    let moved = parse_machine("probe-router", &text).unwrap();
    let rules = |config: &machsim_core::config::MachineConfig| {
        let (probes, _) = probes_of("probe-router", config, Some(Mm(-60.0)));
        let tools = machsim_core::cut::ToolTable::new();
        ContactModel::new(&config.machine, probes, &tools)
            .unwrap()
            .rules()
            .text()
    };
    let (a, b) = (rules(&plain), rules(&moved));
    let box_line = |text: &str| {
        text.lines()
            .find(|line| line.starts_with("box 0"))
            .unwrap()
            .to_owned()
    };
    let x0 = |line: String| line.split(' ').nth(2).unwrap().parse::<i64>().unwrap();
    assert_eq!(x0(box_line(&a)) - x0(box_line(&b)), 2_500);
}

#[test]
fn c13_the_new_events_parse_move_nothing_and_old_files_parse_as_before() {
    let text = "0 R home\n10 S 1 1\n10 N X\n20 N -\n30 H XYZ 1\n40 H - 0\n50 R idle\n";
    let events = parse_events(text, ClockRate::GRBLHAL_SIM).unwrap();
    assert_eq!(events.len(), 7);
    assert!(matches!(
        events[0],
        FirmwareEvent::State {
            state: FirmwareState::Home,
            ..
        }
    ));
    let mut state = MachineState::new(&Machine::generic_3axis());
    let mut positions = Vec::new();
    for event in &events {
        state.apply(event).unwrap();
        positions.push(state.position());
    }
    assert_eq!(
        positions[0],
        positions[6].iter().map(|_| Mm(0.0)).collect::<Vec<_>>()
    );
    assert_eq!(positions[1], positions[6]);
    for bad in ["0 R sleeping\n", "0 N XZY\n", "0 H X\n", "0 N x\n"] {
        assert!(parse_events(bad, ClockRate::GRBLHAL_SIM).is_err(), "{bad}");
    }
}

fn catalog_machine(id: &str) -> machsim_core::catalog::Mapped {
    Catalog::load().unwrap().resolve(id).unwrap()
}

#[test]
fn c25_the_vf1_has_its_assumed_home_switches() {
    let vf1 = catalog_machine("unclephil-volksfraese-vf1");
    let machine = &vf1.config.machine;
    let want = [
        (Axis(0), End::Min, Mm(-1.0)),
        (Axis(1), End::Min, Mm(-1.0)),
        (Axis(2), End::Max, Mm(1.0)),
    ];
    let got: Vec<_> = machine
        .switches()
        .iter()
        .map(|switch| (switch.axis, switch.end, switch.at))
        .collect();
    assert_eq!(got, want);
    assert_eq!(machine.start(Axis(0)), Mm(0.0));
    let row = |key: &str| vf1.facts.iter().find(|row| row.key == key).unwrap();
    assert_eq!(row("limit_switches").value, "fitted");
    assert_eq!(row("limit_switches").origin, Origin::Own);
    let positions = row("switch_positions");
    assert_eq!(positions.value, "X \u{2212}1, Y \u{2212}1, Z +1 mm (home)");
    assert_eq!(positions.origin, Origin::Assumed);
    assert_eq!(positions.constant.as_deref(), Some("HOME_SWITCHES"));
    assert_eq!(inputs_text(machine), fixture("inputs/vf1.txt"));
}

#[test]
fn c25_exactly_the_mills_with_homing_have_switches() {
    let catalog = Catalog::load().unwrap();
    let (mut with, mut without) = (0, 0);
    // The spec's two cases without switches: `homing = false`, and no `homing` at all (a mill of the snapshot).
    let (mut homing_false, mut homing_missing) = (0, 0);
    for entry in catalog.entries() {
        let Ok(mapped) = catalog.resolve(&format!("db:{}", entry.id).replace("db:", "")) else {
            continue;
        };
        let homing = entry.homing.as_ref().is_some_and(|homing| homing.value);
        let mill = mapped.config.machine.laser().is_none();
        let has = !mapped.config.machine.switches().is_empty();
        assert_eq!(has, homing && mill, "{}", entry.id);
        if mill {
            match &entry.homing {
                Some(homing) if !homing.value => homing_false += 1,
                None => homing_missing += 1,
                Some(_) => {}
            }
        }
        if has {
            with += 1;
            assert!(mapped.facts.iter().any(|row| row.key == "switch_positions"));
        } else {
            without += 1;
            assert!(mapped.facts.iter().all(|row| row.key != "switch_positions"));
            assert!(
                ContactModel::new(
                    &mapped.config.machine,
                    Probes::default(),
                    &machsim_core::cut::ToolTable::new()
                )
                .is_none()
            );
        }
    }
    assert!(with > 0 && without > 0);
    assert!(
        homing_false > 0 && homing_missing > 0,
        "the snapshot has mills with homing = false ({homing_false}) and without homing ({homing_missing})"
    );
}

#[test]
fn c26_the_setup_lines_of_a_machine_with_switches_and_without() {
    let vf1 = catalog_machine("unclephil-volksfraese-vf1");
    let lines = vf1.setup_lines();
    assert_eq!(HOME_LINES, ["$22=9", "$23=3", "$27=1.000"]);
    assert_eq!(&lines[12..15], HOME_LINES);
    // The entry's own settings ($110, ... $132) are the derived lines; none of them is `$22`, `$23` or `$27`.
    assert_eq!(lines.len(), 15);
    // A mill without homing has homing off in the firmware's own settings (Frage 8jfp): the twelve lines, then `$22=0`.
    let catalog = Catalog::load().unwrap();
    let plain = catalog
        .entries()
        .iter()
        .find(|entry| {
            entry.homing.as_ref().is_some_and(|homing| !homing.value)
                && entry.work_area.is_some()
                && entry.note.is_none()
        })
        .map(|entry| catalog.resolve(&entry.id).unwrap())
        .unwrap();
    assert_eq!(HOMING_OFF_LINE, "$22=0");
    let lines = plain.setup_lines();
    assert_eq!(
        lines.iter().filter(|line| line.starts_with("$22=")).count(),
        1
    );
    // It follows the entry's own settings; only a laser's lines come after it.
    assert!(lines[12..].iter().any(|line| line == "$22=0"), "{lines:?}");
    assert!(lines[..12].iter().all(|line| line != "$22=0"), "{lines:?}");
    assert!(plain.config.machine.switches().is_empty());
    // One line for a machine without switches, none for one with.
    assert_eq!(
        homing_off_line(&plain.config.machine).as_deref(),
        Some("$22=0")
    );
    assert_eq!(homing_off_line(&vf1.config.machine), None);
    assert!(vf1.setup_lines().iter().all(|line| line != "$22=0"));
}

/// A machine of 2 steps per mm whose switches are at -1, -1 and +1 mm like the catalog's: 2 steps from the start.
fn tiny() -> Machine {
    let axis = |min: f64, max: f64| AxisConfig {
        steps_per_mm: StepsPerMm(2.0),
        travel_min: Mm(min),
        travel_max: Mm(max),
    };
    Machine::new(
        "tiny",
        vec![axis(0.0, 10.0), axis(0.0, 10.0), axis(-10.0, 0.0)],
    )
    .unwrap()
    .with_switches(vec![
        Switch {
            axis: Axis(0),
            end: End::Min,
            at: Mm(-1.0),
        },
        Switch {
            axis: Axis(1),
            end: End::Min,
            at: Mm(-1.0),
        },
        Switch {
            axis: Axis(2),
            end: End::Max,
            at: Mm(1.0),
        },
    ])
}

/// One step per line at 1 us spacing from tick 16; `axes` is the mask, `dir` the negative axes.
struct Script {
    lines: Vec<String>,
    tick: u64,
}

impl Script {
    fn new() -> Script {
        Script {
            lines: Vec::new(),
            tick: 0,
        }
    }
    fn say(&mut self, text: &str) {
        self.lines.push(format!("{} {text}", self.tick));
    }
    fn steps(&mut self, count: u32, axes: u8, dir: u8) {
        for _ in 0..count {
            self.tick += 16;
            self.say(&format!("S {axes} {dir}"));
        }
    }
    fn events(&self) -> Vec<FirmwareEvent> {
        parse_events(&self.lines.join("\n"), ClockRate::GRBLHAL_SIM).unwrap()
    }
}

/// The homing cycle of the VF1 shape in 2 steps per mm: Z up to its switch (2 steps), pull off 2 steps, locate 2, pull off
/// 2; then X and Y together toward their low ends.
fn homing() -> Script {
    let mut script = Script::new();
    script.say("R home");
    script.steps(2, 4, 0);
    script.say("N Z");
    script.steps(2, 4, 4);
    script.say("N -");
    script.steps(2, 4, 0);
    script.say("N Z");
    script.steps(2, 4, 4);
    script.say("N -");
    script.steps(2, 3, 3);
    script.say("N XY");
    script.steps(2, 3, 0);
    script.say("N -");
    script.steps(2, 3, 3);
    script.say("N XY");
    script.steps(2, 3, 0);
    script.say("N -");
    script.say("H XYZ 1");
    script.say("R idle");
    script
}

fn messages_of(machine: &Machine, events: Vec<FirmwareEvent>) -> Vec<ServerMessage> {
    let run = Run::new(machine.clone(), events).unwrap();
    let mut playback = Playback::recorded(&run).unwrap();
    playback.begin();
    playback.handle(&ClientMessage::Seek {
        at_ns: i64::MAX / 2,
    })
}

/// A compact word for each homing message, in order.
fn words(messages: &[ServerMessage]) -> Vec<String> {
    let axis = |axis: &Axis| ["X", "Y", "Z"][usize::from(axis.0)];
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Switch {
                axis: a,
                end,
                pressed,
                ..
            } => Some(format!(
                "switch {}{} {}",
                axis(a),
                end.name(),
                if *pressed { "pressed" } else { "released" }
            )),
            ServerMessage::Firmware { state, .. } => Some(format!("firmware {}", state.name())),
            ServerMessage::Homing { axis: a, phase, .. } => {
                Some(format!("homing {} {}", axis(a), phase.word()))
            }
            ServerMessage::Homed { axes, ok, .. } => Some(format!(
                "homed {} {}",
                axes.iter().map(axis).collect::<String>(),
                ok
            )),
            ServerMessage::Alarm { code, .. } => Some(format!("alarm {code}")),
            ServerMessage::Warning {
                code: WarningCode::HomingWithoutSwitch,
                ..
            } => Some("warning homing_without_switch".to_owned()),
            _ => None,
        })
        .collect()
}

fn expected_homing() -> Vec<&'static str> {
    vec![
        "firmware home",
        "homing Z seek",
        "switch Zmax pressed",
        "homing Z pull-off",
        "switch Zmax released",
        "homing Z locate",
        "switch Zmax pressed",
        "homing Z pull-off",
        "switch Zmax released",
        "homing X seek",
        "homing Y seek",
        "switch Xmin pressed",
        "switch Ymin pressed",
        "homing X pull-off",
        "homing Y pull-off",
        "switch Xmin released",
        "switch Ymin released",
        "homing X locate",
        "homing Y locate",
        "switch Xmin pressed",
        "switch Ymin pressed",
        "homing X pull-off",
        "homing Y pull-off",
        "switch Xmin released",
        "switch Ymin released",
        "homed XYZ true",
        "firmware idle",
    ]
}

#[test]
fn c27_c32_a_homing_cycle_gives_switches_phases_and_homed_in_order() {
    let messages = messages_of(&tiny(), homing().events());
    assert_eq!(words(&messages), expected_homing());
    assert!(
        !messages
            .iter()
            .any(|message| matches!(message, ServerMessage::OutOfTravel { .. }))
    );
}

#[test]
fn c32_a_seek_gives_the_states_of_that_time() {
    let script = homing();
    let events = script.events();
    let run = Run::new(tiny(), events.clone()).unwrap();
    let mut playback = Playback::recorded(&run).unwrap();
    playback.begin();
    // After the third step of the Z seek's pull-off: the first press happened, the switch is released again.
    let press_at = events
        .iter()
        .find(|event| matches!(event, FirmwareEvent::Inputs { .. }))
        .unwrap()
        .at();
    let seek = |playback: &mut Playback, at: Ns| {
        playback.handle(&ClientMessage::Seek {
            at_ns: i64::try_from(at.0).unwrap(),
        })
    };
    let at_press = words(&seek(&mut playback, press_at));
    assert_eq!(
        at_press,
        ["firmware home", "homing Z seek", "switch Zmax pressed"]
    );
    let end = words(&seek(&mut playback, Ns(u64::MAX / 4)));
    assert_eq!(end, expected_homing());
}

#[test]
fn c28_an_axis_without_a_switch_warns_once_and_the_alarm_has_its_text() {
    let mut script = Script::new();
    script.say("R home");
    script.steps(3, 4, 0);
    script.steps(2, 3, 3);
    script.say("A 9");
    script.say("R alarm");
    let messages = messages_of(&Machine::generic_3axis(), script.events());
    assert_eq!(
        words(&messages),
        [
            "firmware home",
            "homing Z seek",
            "warning homing_without_switch",
            "homing X seek",
            "warning homing_without_switch",
            "homing Y seek",
            "warning homing_without_switch",
            "alarm 9",
            "firmware alarm"
        ]
    );
    // The warning of Z comes with Z's first step, the other two with theirs, once each.
    let warnings: Vec<&str> = messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Warning { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(warnings.len(), 3, "{warnings:?}");
    assert!(warnings[0].starts_with("No switch on Z in this machine's model"));
    let alarm = messages
        .iter()
        .find_map(|message| match message {
            ServerMessage::Alarm { text, .. } => Some(text.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(alarm, machsim_core::alarms::alarm_text(9));
}

#[test]
fn c28_a_machine_with_every_switch_never_warns() {
    let messages = messages_of(&tiny(), homing().events());
    assert!(
        !words(&messages)
            .iter()
            .any(|word| word.starts_with("warning"))
    );
}

#[test]
fn c29_a_hard_limit_presses_the_switch_and_alarms_with_the_text() {
    let mut script = Script::new();
    script.steps(2, 1, 1);
    script.say("N X");
    script.say("A 1");
    script.say("R alarm");
    script.say("R idle");
    script.steps(1, 1, 0);
    script.say("N -");
    let messages = messages_of(&tiny(), script.events());
    assert_eq!(
        words(&messages),
        [
            "switch Xmin pressed",
            "alarm 1",
            "firmware alarm",
            "firmware idle",
            "switch Xmin released"
        ]
    );
    let text = messages
        .iter()
        .find_map(|message| match message {
            ServerMessage::Alarm { code: 1, text, .. } => Some(text.clone()),
            _ => None,
        })
        .unwrap();
    assert!(text.starts_with("Hard limit"), "{text}");
    for code in 1..=22 {
        assert!(!machsim_core::alarms::alarm_text(code).is_empty());
    }
    assert_eq!(machsim_core::alarms::alarm_text(77), "Alarm 77");
}

#[test]
fn c30_machine_info_lists_the_switches_and_a_machine_without_has_none_in_its_line() {
    let info = MachineInfo::from(&limits_router());
    let seen: Vec<_> = info
        .switches
        .iter()
        .map(|switch| (switch.axis, switch.end, switch.at))
        .collect();
    assert_eq!(
        seen,
        [
            (Axis(0), End::Min, Mm(-1.0)),
            (Axis(1), End::Min, Mm(-1.0)),
            (Axis(2), End::Max, Mm(1.0))
        ]
    );
    let json = serde_json::to_string(&MachineInfo::from(&Machine::generic_3axis())).unwrap();
    assert!(!json.contains("switches"), "{json}");
}

fn round_trip(message: &ServerMessage) {
    let line = encode_server(message);
    assert!(!line.contains('\n'));
    assert_eq!(decode_server(1, &line).unwrap().as_ref(), Some(message));
}

#[test]
fn c31_the_new_messages_round_trip_as_one_line_each() {
    for message in [
        ServerMessage::Switch {
            at_ns: Ns(5),
            axis: Axis(2),
            end: End::Max,
            pressed: true,
        },
        ServerMessage::Firmware {
            at_ns: Ns(5),
            state: FirmwareState::Home,
        },
        ServerMessage::Homing {
            at_ns: Ns(5),
            axis: Axis(0),
            phase: Phase::PullOff,
        },
        ServerMessage::Homed {
            at_ns: Ns(5),
            axes: vec![Axis(0), Axis(1), Axis(2)],
            ok: true,
        },
        ServerMessage::Alarm {
            at_ns: Ns(5),
            code: 9,
            text: "x".to_owned(),
        },
        ServerMessage::Warning {
            at_ns: Ns(5),
            code: WarningCode::HomingWithoutSwitch,
            text: "x".to_owned(),
        },
        ServerMessage::Warning {
            at_ns: Ns(5),
            code: WarningCode::SwitchesNotSimulated,
            text: "x".to_owned(),
        },
    ] {
        round_trip(&message);
    }
    let hello = Playback::live(limits_router()).hello();
    round_trip(&hello);
    assert!(encode_server(&hello).contains("\"switches\""));
    assert_eq!(FORMAT_VERSION, 15);
    let old = encode_server(&hello).replace("\"format_version\":15", "\"format_version\":14");
    assert!(matches!(
        decode_server(1, &old),
        Err(StreamError::Version {
            found: 14,
            supported: 15,
            ..
        })
    ));
}

#[test]
fn the_dump_has_the_inputs_the_states_and_the_axes_homed() {
    use machsim_core::dump::{Input, LineCounts, Reads, Reason, Transport, build};
    let machine = tiny();
    let events = homing().events();
    let dump = build(&Input {
        reason: Reason::End,
        scenario: None,
        job: None,
        machine: &machine,
        events: &events,
        reads: &Reads::default(),
        lines: LineCounts::default(),
        transport: Transport::default(),
        sheet: None,
        tools: &machsim_core::cut::ToolTable::new(),
    });
    let value: serde_json::Value = serde_json::from_str(&dump.to_line()).unwrap();
    assert_eq!(value["homed"], serde_json::json!(["x", "y", "z"]));
    assert_eq!(value["states"][0]["state"], "home");
    assert_eq!(value["states"].as_array().unwrap().len(), 2);
    assert_eq!(value["inputs"].as_array().unwrap().len(), 8);
    assert_eq!(value["inputs"][0]["active"], serde_json::json!(["z"]));
    assert_eq!(value["position"]["x"], 0.0);
    // A run without the events leaves the three keys out.
    let plain = build(&Input {
        reason: Reason::End,
        scenario: None,
        job: None,
        machine: &Machine::generic_3axis(),
        events: &[],
        reads: &Reads::default(),
        lines: LineCounts::default(),
        transport: Transport::default(),
        sheet: None,
        tools: &machsim_core::cut::ToolTable::new(),
    });
    let line = plain.to_line();
    assert!(
        !line.contains("\"homed\"") && !line.contains("\"states\"") && !line.contains("\"inputs\"")
    );
}

#[test]
fn a_late_client_is_told_where_the_state_stands() {
    let machine = tiny();
    let script = homing();
    let events = script.events();
    let split = events
        .iter()
        .position(|event| matches!(event, FirmwareEvent::Inputs { .. }))
        .unwrap();
    let mut live = Playback::live(machine);
    let joined = live.catch_up_stock(&events[..=split]);
    assert_eq!(
        words(&joined),
        ["switch Zmax pressed", "firmware home", "homing Z seek"]
    );
}
