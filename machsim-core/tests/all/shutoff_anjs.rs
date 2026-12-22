//! Spec anjs part A2 in the core: the shut-off switch keys, normally closed contacts, the inputs file with `stop` lines, the
//! `O` event, the `PowerCut` message, the dump's `power_cut`, a laser's home switches and the stream format 16. Expected
//! values are written by hand from the spec and its dated notes (Frage 7d31: the motors lose their power, the controller
//! stays connected and the firmware raises its hard limit alarm).

use machsim_core::catalog::{Catalog, HOME_LINES, LASER_HOME_LINES};
use machsim_core::config::parse_machine;
use machsim_core::homing::HomingRun;
use machsim_core::playback::Playback;
use machsim_core::probe::{ContactModel, Probes};
use machsim_core::stream::{
    ClientMessage, FORMAT_VERSION, MachineInfo, ServerMessage, StreamError, decode_server,
    encode_server,
};
use machsim_core::switch::{Contact, End, Kind, Switch};
use machsim_core::{Axis, ClockRate, FirmwareEvent, Machine, Mm, Ns, Run, parse_events};

use crate::support::fixture;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn shipped(stem: &str) -> String {
    std::fs::read_to_string(root().join(format!("config/machines/{stem}.toml"))).unwrap()
}

fn vf1_file() -> Machine {
    parse_machine("volksfraese-vf1", &shipped("volksfraese-vf1"))
        .unwrap()
        .machine
}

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
fn c36_bad_shut_off_keys_fail_with_one_line_naming_the_key() {
    for (keys, key) in [
        ("stop_min = \"a\"", "stop_min"),
        ("stop_max = 310.001", "stop_max"),
        ("stop_min = -10.001", "stop_min"),
        ("stop_min = 5\nstop_max = 5", "stop_max"),
        ("stop_min = 5\nstop_max = 4", "stop_max"),
        // A limit switch and a shut-off switch need different ends (one marker and one message per end).
        ("limit_max = 300\nstop_max = 301", "stop_max"),
        ("limit_min = 0\nstop_min = -1", "stop_min"),
        // The contact belongs to the limit input; a shut-off switch has no field of its own for it.
        ("stop_max = 301\nlimit_contact = \"nc\"", "limit_contact"),
    ] {
        let error = error_of(keys);
        assert!(error.starts_with("m.toml:"), "{keys}: {error}");
        assert!(error.contains(&format!("`{key}`")), "{keys}: {error}");
        assert_eq!(error.lines().count(), 1, "{keys}: {error}");
    }
}

#[test]
fn c36_a_shut_off_switch_in_the_switch_zone_loads() {
    let machine = parse_machine("m.toml", &file_with("stop_min = -10\nstop_max = 310"))
        .unwrap()
        .machine;
    assert_eq!(machine.switches().len(), 2);
    assert!(machine.switches().iter().all(|s| s.kind == Kind::Stop));
    // Only shut-off switches: nothing for a homing cycle to find.
    assert!(!machine.has_home_switches());
}

#[test]
fn c36_the_volksfraese_file_writes_the_inputs_file_of_the_fixture() {
    let machine = vf1_file();
    assert_eq!(inputs_text(&machine), fixture("inputs/volksfraese-vf1.txt"));
    // The `stop y max` line is (911 - 455) x 250 = 114 000 steps.
    assert!(inputs_text(&machine).contains("stop y max 114000\n"));
    let info = MachineInfo::from(&machine);
    assert_eq!(info.switches.len(), 6);
    let stops: Vec<_> = info
        .switches
        .iter()
        .filter(|switch| switch.kind == Kind::Stop)
        .map(|switch| (switch.axis, switch.end, switch.at))
        .collect();
    assert_eq!(
        stops,
        [
            (Axis(0), End::Max, Mm(561.0)),
            (Axis(1), End::Max, Mm(911.0)),
            (Axis(2), End::Min, Mm(-146.0)),
        ]
    );
    assert_eq!(machine.start(Axis(0)), Mm(280.0));
    assert_eq!(machine.start(Axis(1)), Mm(455.0));
    // The switch zone: the axis is not out of travel up to the shut-off switch.
    assert_eq!(machine.reach(Axis(1)), Some((Mm(-1.0), Mm(911.0))));
}

#[test]
fn c11_a_normally_closed_axis_writes_nc_in_its_limit_lines() {
    let machine = parse_machine(
        "m.toml",
        &file_with("limit_min = -1\nlimit_contact = \"nc\""),
    )
    .unwrap()
    .machine;
    assert!(
        machine
            .switches()
            .iter()
            .all(|s| s.contact == Contact::Nc && s.kind == Kind::Limit)
    );
    assert_eq!(
        inputs_text(&machine),
        "machsim-inputs 1\nlimit x min -250 nc\n"
    );
    // The default and "no" stay as before.
    let open = parse_machine("m.toml", &file_with("limit_min = -1")).unwrap();
    assert_eq!(
        inputs_text(&open.machine),
        "machsim-inputs 1\nlimit x min -250 no\n"
    );
}

#[test]
fn c11_a_contact_without_a_limit_switch_is_an_error_naming_the_key() {
    let error = error_of("limit_contact = \"nc\"");
    assert!(
        error.contains("`limit_contact`") && error.contains("limit_min"),
        "{error}"
    );
}

fn events(text: &str) -> Vec<FirmwareEvent> {
    parse_events(text, ClockRate::GRBLHAL_SIM).unwrap()
}

#[test]
fn the_o_event_parses_and_changes_no_position() {
    let parsed = events("16 S 2 0\n32 O y max\n");
    assert_eq!(
        parsed[1],
        FirmwareEvent::PowerCut {
            at: parsed[1].at(),
            axis: Axis(1),
            end: End::Max,
        }
    );
    for bad in ["16 O y\n", "16 O w max\n", "16 O y top\n", "16 O y max x\n"] {
        assert!(parse_events(bad, ClockRate::GRBLHAL_SIM).is_err(), "{bad}");
    }
    let machine = vf1_file();
    let run = Run::new(machine, parsed).unwrap();
    // One step in Y from the start (455), the cut leaves it there.
    let state = run.final_state().unwrap();
    assert_eq!(state.position()[1], Mm(455.004));
}

/// The VF1 machine file's Y axis with 250 steps/mm is too long to script step by step; this machine has 2 steps/mm.
fn small() -> Machine {
    use machsim_core::{AxisConfig, StepsPerMm};
    let axis = |min: f64, max: f64| AxisConfig {
        steps_per_mm: StepsPerMm(2.0),
        travel_min: Mm(min),
        travel_max: Mm(max),
    };
    Machine::new(
        "small",
        vec![axis(0.0, 10.0), axis(0.0, 10.0), axis(-10.0, 0.0)],
    )
    .unwrap()
    .with_starts(vec![Mm(0.0), Mm(8.0), Mm(0.0)])
    .with_switches(vec![
        Switch::home(Axis(1), End::Min, Mm(-1.0)),
        Switch {
            axis: Axis(1),
            end: End::Max,
            at: Mm(10.5),
            kind: Kind::Stop,
            contact: Contact::No,
        },
    ])
}

/// Y from 8 mm up to the shut-off switch at 10.5 mm: 5 steps at 2 steps/mm; the tap writes the `O` after the fifth.
fn run_into_the_switch() -> Vec<FirmwareEvent> {
    let mut lines = Vec::new();
    let mut tick = 0;
    for _ in 0..5 {
        tick += 16;
        lines.push(format!("{tick} S 2 0"));
    }
    lines.push(format!("{tick} N Y"));
    lines.push(format!("{tick} O y max"));
    lines.push(format!("{} R alarm", tick + 1));
    lines.push(format!("{} A 1", tick + 1));
    events(&lines.join("\n"))
}

#[test]
fn c37_the_power_cut_message_names_the_switch_and_where_the_axis_stands() {
    let mut run = HomingRun::new(&small());
    let mut out = Vec::new();
    for event in run_into_the_switch() {
        out.extend(run.apply(&event));
    }
    let cut: Vec<_> = out
        .iter()
        .filter_map(|message| match message {
            ServerMessage::PowerCut {
                axis,
                end,
                position,
                ..
            } => Some((*axis, *end, *position)),
            _ => None,
        })
        .collect();
    assert_eq!(cut, [(Axis(1), End::Max, Mm(10.5))]);
    // The step that reached the switch pressed it: the marker lights with the cut.
    assert!(out.iter().any(|m| matches!(
        m,
        ServerMessage::Switch {
            axis: Axis(1),
            end: End::Max,
            pressed: true,
            ..
        }
    )));
    assert_eq!(run.power_cut(), Some((Axis(1), End::Max, Mm(10.5))));
}

#[test]
fn c38_a_late_client_is_told_of_the_power_cut_and_the_stream_goes_on() {
    let machine = small();
    let history = run_into_the_switch();
    let mut live = Playback::live(machine);
    let told = live.catch_up_stock(&history);
    assert!(told.iter().any(|m| matches!(
        m,
        ServerMessage::PowerCut {
            axis: Axis(1),
            end: End::Max,
            ..
        }
    )));
    // The run is not over: the controller is on, nothing in the stream ends the run.
    assert!(
        !told
            .iter()
            .any(|m| matches!(m, ServerMessage::Ended { .. }))
    );
}

#[test]
fn c37_seeking_past_the_cut_tells_it_once_and_before_it_nothing() {
    let machine = small();
    let events = run_into_the_switch();
    let run = Run::new(machine, events).unwrap();
    let mut playback = Playback::recorded(&run).unwrap();
    playback.begin();
    let all = playback.handle(&ClientMessage::Seek {
        at_ns: i64::MAX / 2,
    });
    let count = |messages: &[ServerMessage]| {
        messages
            .iter()
            .filter(|m| matches!(m, ServerMessage::PowerCut { .. }))
            .count()
    };
    assert_eq!(count(&all), 1);
    let before = playback.handle(&ClientMessage::Seek { at_ns: 0 });
    assert_eq!(count(&before), 0);
}

#[test]
fn c37_the_dump_names_the_shut_off_switch() {
    use machsim_core::dump::{Input, LineCounts, Reads, Reason, Transport, build};
    let machine = small();
    let events = run_into_the_switch();
    let at = events[5].at();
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
    assert_eq!(
        value["power_cut"],
        serde_json::json!({ "time_ns": at.0, "axis": "y", "end": "max" })
    );
    assert_eq!(value["position"]["y"], 10.5);
    assert_eq!(value["alarms"][0]["code"], 1);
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
    assert!(!plain.to_line().contains("power_cut"));
}

#[test]
fn c39_a_catalog_laser_with_homing_gets_x_and_y_switches_and_the_cycle_lines() {
    let catalog = Catalog::load().unwrap();
    let mut homing_lasers = 0;
    let mut others = 0;
    for entry in catalog.entries() {
        let Ok(mapped) = catalog.resolve(&entry.id) else {
            continue;
        };
        if mapped.kind != machsim_core::catalog::Kind::Laser {
            continue;
        }
        let switches = mapped.config.machine.switches();
        let lines = mapped.setup_lines();
        if entry.homing.as_ref().is_some_and(|homing| homing.value) {
            homing_lasers += 1;
            let seen: Vec<_> = switches.iter().map(|s| (s.axis, s.end, s.at)).collect();
            assert_eq!(
                seen,
                [(Axis(0), End::Min, Mm(-1.0)), (Axis(1), End::Min, Mm(-1.0))],
                "{}",
                entry.id
            );
            let at = lines.iter().position(|l| l == HOME_LINES[0]).unwrap();
            let wanted: Vec<&str> = HOME_LINES
                .iter()
                .chain(&LASER_HOME_LINES)
                .copied()
                .collect();
            assert_eq!(
                lines[at..at + 6],
                ["$22=9", "$23=3", "$27=1.000", "$44=3", "$45=0", "$46=0"],
                "{}",
                entry.id
            );
            assert_eq!(wanted.len(), 6);
        } else {
            others += 1;
            assert!(switches.is_empty(), "{}", entry.id);
            assert!(lines.iter().any(|l| l == "$22=0"), "{}", entry.id);
            assert!(!lines.iter().any(|l| l == "$44=3"), "{}", entry.id);
        }
    }
    assert!(
        homing_lasers > 0,
        "the pinned snapshot has a laser with homing"
    );
    assert!(others > 0, "and one without");
}

#[test]
fn c39_a_laser_homing_cycle_homes_x_and_y_with_no_z_step_and_no_warning() {
    // X and Y running to their switches in one cycle; Z, the focus axis, never moves and is never warned about.
    let catalog = Catalog::load().unwrap();
    let id = catalog
        .entries()
        .iter()
        .find(|entry| {
            entry.homing.as_ref().is_some_and(|h| h.value)
                && catalog
                    .resolve(&entry.id)
                    .is_ok_and(|m| m.kind == machsim_core::catalog::Kind::Laser)
        })
        .map(|entry| entry.id.clone())
        .unwrap();
    let machine = catalog.resolve(&id).unwrap().config.machine;
    let mut run = HomingRun::new(&machine);
    let script = "0 R home\n16 S 3 3\n32 S 3 3\n48 S 3 3\n64 S 3 3\n80 S 3 3\n96 S 3 3\n112 S 3 3\n128 S 3 3\n";
    let mut out = Vec::new();
    for event in events(script) {
        out.extend(run.apply(&event));
    }
    assert!(
        !out.iter()
            .any(|m| matches!(m, ServerMessage::Warning { .. })),
        "{out:?}"
    );
}

fn round_trip(message: &ServerMessage) {
    let line = encode_server(message);
    assert!(!line.contains('\n'));
    assert_eq!(decode_server(1, &line).unwrap().as_ref(), Some(message));
}

#[test]
fn c40_the_power_cut_and_the_switch_kinds_round_trip_and_format_15_is_refused() {
    round_trip(&ServerMessage::PowerCut {
        at_ns: Ns(5),
        axis: Axis(1),
        end: End::Max,
        position: Mm(911.0),
    });
    let hello = Playback::live(vf1_file()).hello();
    round_trip(&hello);
    let line = encode_server(&hello);
    assert!(
        line.contains("\"kind\":\"stop\"") && line.contains("\"kind\":\"limit\""),
        "{line}"
    );
    assert!(line.contains("\"contact\":\"no\""), "{line}");
    assert_eq!(FORMAT_VERSION, 17);
    let old = line.replace("\"format_version\":17", "\"format_version\":15");
    assert!(matches!(
        decode_server(1, &old),
        Err(StreamError::Version {
            found: 15,
            supported: 17,
            ..
        })
    ));
    let json = serde_json::to_string(&MachineInfo::from(&Machine::generic_3axis())).unwrap();
    assert!(!json.contains("switches"), "{json}");
}
