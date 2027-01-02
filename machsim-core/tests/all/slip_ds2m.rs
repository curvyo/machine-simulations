//! Spec ds2m part A: lost steps, the rate and acceleration limits, the nearness warning (criteria 1 to 5, 8, 9, 9a, 12 in
//! the core). Expected values are written by hand from the spec; the events are hand-made or recorded.

use machsim_core::config::parse_machine;
use machsim_core::dump::{self, Input, LineCounts, Reads, Reason, Transport};
use machsim_core::playback::Playback;
use machsim_core::stream::{ClientMessage, ServerMessage, SpeedFactor};
use machsim_core::switch::End;
use machsim_core::{AxisMask, ClockRate, FirmwareEvent, Machine, Ns, Run, parse_events};
use serde_json::Value;

use crate::support::{fixture, fixture_dir, step};

const LEG: u64 = 2000;
const SPACING: u64 = 200_000;

/// A machine file whose X and Y carry `keys`, 250 steps/mm, travel 0 to 200, start 100.
fn file_with(keys: &str, steps_per_mm: u32) -> String {
    let axis = |name: &str| {
        format!(
            "[axis.{name}]\nsteps_per_mm = {steps_per_mm}\ntravel_min = 0\ntravel_max = 200\nstart = 100\n{keys}\n"
        )
    };
    format!(
        "format_version = 1\nname = \"t\"\n{}{}[axis.z]\nsteps_per_mm = 250\ntravel_min = -100\ntravel_max = 0\n",
        axis("x"),
        axis("y")
    )
}

fn machine(keys: &str) -> Machine {
    parse_machine("m.toml", &file_with(keys, 250))
        .unwrap()
        .machine
}

fn model() -> Machine {
    let text = std::fs::read_to_string(fixture_dir().join("lost-steps-config/machines/model.toml"))
        .unwrap();
    parse_machine("model.toml", &text).unwrap().machine
}

fn dump_of(machine: &Machine, events: &[FirmwareEvent]) -> Value {
    let dump = dump::build(&Input {
        reason: Reason::End,
        scenario: None,
        job: None,
        machine,
        events,
        reads: &Reads::default(),
        lines: LineCounts::default(),
        transport: Transport::default(),
        tools: &machsim_core::cut::ToolTable::new(),
        sheet: None,
    });
    serde_json::from_str(&dump.to_line()).unwrap()
}

/// `count` X steps from `from` ns, one every `spacing` ns.
fn leg(from: u64, count: u64, spacing: u64, negative: bool) -> Vec<FirmwareEvent> {
    (0..count)
        .map(|n| step(from + n * spacing, 1, u8::from(negative)))
        .collect()
}

/// Criterion 1's stream: 2000 steps in plus every 200 us from tick 0.
fn plus_leg() -> Vec<FirmwareEvent> {
    leg(0, LEG, SPACING, false)
}

fn warnings<'a>(dump: &'a Value, kind: &str) -> Vec<&'a Value> {
    dump["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["kind"] == kind)
        .collect()
}

fn slip_warnings(dump: &Value) -> Vec<&Value> {
    dump["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["kind"] == "near_limit" || w["kind"] == "lost_steps")
        .collect()
}

/// Criterion 1.
#[test]
fn c01_a_rate_above_the_limit_warns_at_step_79_and_loses_128_steps_at_step_87() {
    let dump = dump_of(&model(), &plus_leg());
    let all = slip_warnings(&dump);
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(
        all[0],
        &serde_json::json!({"kind": "near_limit", "axis": "x", "time_ns": 15_600_000,
            "cause": "rate", "value": 936.0, "limit": 1030.0})
    );
    assert_eq!(
        all[1],
        &serde_json::json!({"kind": "lost_steps", "axis": "x", "time_ns": 17_200_000,
            "steps": -128, "mm": -0.512, "cause": "rate", "value": 1032.0, "limit": 1030.0,
            "position": {"x": 99.836, "y": 100.0, "z": 0.0}})
    );
    assert_eq!(dump["warnings"].as_array().unwrap().len(), 2);
    assert_eq!(dump["steps"]["x"], 2000);
    assert_eq!(
        dump["lost_steps"],
        serde_json::json!({"x": -128, "y": 0, "z": 0})
    );
    assert_eq!(dump["commanded"]["x"], 108.0);
    assert_eq!(dump["position"]["x"], 107.488);
}

/// Criterion 2.
#[test]
fn c02_the_way_back_stalls_once_as_well_and_loses_64_steps() {
    let mut events = plus_leg();
    events.extend(leg(399_800_000 + 200_000_000, LEG, SPACING, true));
    let dump = dump_of(&model(), &events);
    let lost = warnings(&dump, "lost_steps");
    assert_eq!(lost.len(), 2);
    assert_eq!(lost[1]["steps"], 64);
    assert_eq!(lost[1]["mm"], 0.256);
    assert_eq!(lost[1]["time_ns"], 599_800_000 + 17_200_000);
    assert_eq!(dump["lost_steps"]["x"], -64);
    assert_eq!(dump["commanded"]["x"], 100.0);
    assert_eq!(dump["position"]["x"], 99.744);
}

/// Criterion 3: a reversal without a pause starts a stretch at rate 0; a pause of more than 100 ms is a standstill.
#[test]
fn c03_a_reversal_starts_a_stretch_and_a_pause_over_100_ms_starts_a_new_one() {
    let mut events = plus_leg();
    events.extend(leg(400_000_000, LEG, SPACING, true));
    let dump = dump_of(&model(), &events);
    let near = warnings(&dump, "near_limit");
    let lost = warnings(&dump, "lost_steps");
    assert_eq!((near.len(), lost.len()), (2, 2));
    assert_eq!(
        (near[1]["time_ns"].as_u64(), near[1]["value"].as_f64()),
        (Some(415_600_000), Some(936.0))
    );
    assert_eq!(lost[1]["time_ns"], 417_200_000);
    assert_eq!(
        (lost[1]["steps"].as_i64(), lost[1]["cause"].as_str()),
        (Some(64), Some("rate"))
    );

    let with_gap = |gap: u64, idle: bool| {
        let mut events = leg(0, 1000, SPACING, false);
        if idle {
            events.push(FirmwareEvent::Idle {
                at: Ns(999 * SPACING + 10_000_000),
                idle: true,
            });
        }
        events.extend(leg(999 * SPACING + gap, 1000, SPACING, false));
        warnings(&dump_of(&model(), &events), "lost_steps").len()
    };
    assert_eq!(with_gap(99_000_000, false), 1);
    assert_eq!(with_gap(101_000_000, false), 2);
    assert_eq!(with_gap(50_000_000, true), 2);
    assert_eq!(with_gap(50_000_000, false), 1);
}

/// Criterion 4: equal amounts cancel, the defaults do not.
#[test]
fn c04_three_round_trips_cancel_with_equal_amounts_and_not_with_the_defaults() {
    let trips = |machine: &Machine| {
        let mut events = Vec::new();
        for trip in 0..3 {
            let from = trip * 800_000_000;
            events.extend(leg(from, LEG, SPACING, false));
            events.extend(leg(from + 600_000_000, LEG, SPACING, true));
        }
        dump_of(machine, &events)
    };
    let equal = trips(&machine("max_rate = 1030\nlost_plus = 64\nlost_minus = 64"));
    assert_eq!(equal["lost_steps"]["x"], 0);
    assert_eq!(warnings(&equal, "lost_steps").len(), 6);
    let defaults = trips(&model());
    assert_eq!(defaults["lost_steps"]["x"], -192);
    assert_eq!(defaults["position"]["x"], 99.232);
    assert_eq!(defaults["commanded"]["x"], 100.0);
}

/// Criterion 4a: a steady speed is never read too high, at few steps per mm.
#[test]
fn c04a_a_steady_980_mm_per_min_at_80_steps_per_mm_only_warns() {
    let text = file_with("max_rate = 1000", 80);
    let machine = parse_machine("m.toml", &text).unwrap().machine;
    let dump = dump_of(&machine, &leg(0, 2000, 765_306, false));
    assert_eq!(warnings(&dump, "near_limit").len(), 1);
    assert_eq!(warnings(&dump, "lost_steps").len(), 0);
}

/// Criterion 4b: a slower leg after the stall adds nothing, and the offset stays.
#[test]
fn c04b_a_slow_second_leg_adds_no_warning_and_keeps_the_offset() {
    let mut events = plus_leg();
    events.extend(leg(399_800_000 + 200_000_000, LEG, 300_000, false));
    let dump = dump_of(&model(), &events);
    assert_eq!(slip_warnings(&dump).len(), 2);
    assert_eq!(dump["lost_steps"]["x"], -128);
    assert_eq!(dump["commanded"]["x"], 116.0);
    assert_eq!(dump["position"]["x"], 115.488);
}

/// Criterion 5 (the golden, written with the code before this spec): a machine without the keys dumps as before.
#[test]
fn c05_a_machine_without_the_keys_dumps_as_before() {
    let events = parse_events(
        &fixture("3axis-fast-a.events.txt.gz"),
        ClockRate::GRBLHAL_SIM,
    )
    .unwrap();
    let dump = dump::build(&Input {
        reason: Reason::End,
        scenario: None,
        job: None,
        machine: &Machine::generic_3axis(),
        events: &events,
        reads: &Reads::default(),
        lines: LineCounts::default(),
        transport: Transport::default(),
        tools: &machsim_core::cut::ToolTable::new(),
        sheet: None,
    })
    .to_pretty();
    let want = std::fs::read_to_string(fixture_dir().join("lost-steps-none.dump.json")).unwrap();
    assert_eq!(dump, want);
    assert!(!dump.contains("commanded") && !dump.contains("lost_steps"));
}

/// Criterion 8: an abrupt stop never counts as a stall.
#[test]
fn c08_an_alarm_a_power_cut_and_an_idle_marker_after_the_last_step_add_no_warning() {
    let stop = 85 * SPACING;
    let base = leg(0, 86, SPACING, false);
    let alarm = |code| FirmwareEvent::Alarm {
        at: Ns(stop + 1_000_000),
        code,
    };
    let idle = FirmwareEvent::Idle {
        at: Ns(stop + 5_000_000_000),
        idle: true,
    };
    let cut = FirmwareEvent::PowerCut {
        at: Ns(stop + 1_000_000),
        axis: machsim_core::Axis(0),
        end: End::Max,
    };
    for extra in [alarm(3), alarm(1), cut] {
        let mut events = base.clone();
        events.extend([extra, idle.clone()]);
        let dump = dump_of(&model(), &events);
        let all = slip_warnings(&dump);
        assert_eq!(all.len(), 1, "{all:?}");
        assert_eq!(all[0]["kind"], "near_limit");
        assert_eq!(dump["lost_steps"]["x"], 0);
    }
}

fn two_axis_stall() -> Vec<FirmwareEvent> {
    (0..100).map(|n| step(n * SPACING, 0b011, 0)).collect()
}

/// Criterion 9: the homed event repairs the axis it names.
#[test]
fn c09_a_homed_event_sets_the_offset_of_its_axes_to_zero_and_adds_no_warning() {
    let mut events = two_axis_stall();
    let before = dump_of(&model(), &events);
    assert_eq!(
        before["lost_steps"],
        serde_json::json!({"x": -128, "y": -128, "z": 0})
    );
    events.push(FirmwareEvent::Homed {
        at: Ns(99 * SPACING + 1_000),
        axes: AxisMask(1),
        ok: true,
    });
    let dump = dump_of(&model(), &events);
    assert_eq!(
        dump["lost_steps"],
        serde_json::json!({"x": 0, "y": -128, "z": 0})
    );
    assert_eq!(dump["position"]["x"], dump["commanded"]["x"]);
    assert_eq!(dump["warnings"], before["warnings"]);
    events.push(FirmwareEvent::Homed {
        at: Ns(99 * SPACING + 2_000),
        axes: AxisMask(2),
        ok: false,
    });
    assert_eq!(dump_of(&model(), &events)["lost_steps"]["y"], -128);
}

fn playback_of(events: Vec<FirmwareEvent>) -> Playback {
    let run = Run::new(model(), events).unwrap();
    let mut playback = Playback::recorded(&run).unwrap();
    playback.begin();
    playback
}

fn positions(messages: &[ServerMessage]) -> Vec<[f64; 3]> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Position { x, y, z, .. } => Some([x.0, y.0, z.0]),
            _ => None,
        })
        .collect()
}

fn timed(messages: &[ServerMessage]) -> Vec<(Ns, [f64; 3])> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Position { at_ns, x, y, z } => Some((*at_ns, [x.0, y.0, z.0])),
            _ => None,
        })
        .collect()
}

fn play_all(playback: &mut Playback) -> Vec<ServerMessage> {
    let mut out = playback.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Max,
    });
    out.extend(playback.handle(&ClientMessage::Play));
    for _ in 0..100_000 {
        let batch = playback.advance(Ns(16_666_667));
        let done = batch
            .iter()
            .any(|m| matches!(m, ServerMessage::Ended { .. }));
        out.extend(batch);
        if done {
            break;
        }
    }
    out
}

/// Criterion 9a: the playback sends the actual position.
#[test]
fn c09a_the_stream_sends_the_actual_position_and_one_position_for_a_homed_event_without_a_step() {
    let mut events = plus_leg();
    events.push(FirmwareEvent::Homed {
        at: Ns(LEG * SPACING + 100_000_000),
        axes: AxisMask(1),
        ok: true,
    });
    let out = play_all(&mut playback_of(events.clone()));
    let all = positions(&out);
    let last = all.last().unwrap();
    assert!((last[0] - 108.0).abs() < 1e-9, "{last:?}");
    assert!(
        all.iter().any(|p| (p[0] - 107.488).abs() < 1e-9),
        "after the stall and before homing"
    );
    let after_last_step: Vec<_> = timed(&out)
        .into_iter()
        .filter(|(at, _)| at.0 > LEG * SPACING)
        .collect();
    assert_eq!(after_last_step.len(), 1, "{after_last_step:?}");
    // A seek to the middle gives the state that playing to the middle gives.
    let stall_at = 17_200_000_i64;
    let mut jumper = playback_of(events.clone());
    let landed = jumper.handle(&ClientMessage::Seek { at_ns: stall_at });
    let after = positions(&landed).last().copied().unwrap();
    assert!(
        (after[0] - (100.0 + 87.0 / 250.0 - 0.512)).abs() < 1e-9,
        "{after:?}"
    );
    let played = Run::new(model(), events)
        .unwrap()
        .position_at(Ns(17_200_000))
        .unwrap();
    assert_eq!([played[0].0, played[1].0, played[2].0], after);
    assert_eq!(machsim_core::stream::FORMAT_VERSION, 18);
}

/// The error of a machine file whose X axis carries `keys`.
fn error_of(keys: &str) -> String {
    parse_machine("m.toml", &file_with(keys, 250))
        .unwrap_err()
        .to_string()
}

/// Criterion 12: a bad key fails with one line `<file>:<line>:<column>: <message>` naming the key.
#[test]
fn c12_bad_keys_fail_with_one_line_naming_the_key() {
    for (keys, key) in [
        ("lost_plus = 5", "lost_plus"),
        ("lost_minus = 5", "lost_minus"),
        ("max_rate = 0", "max_rate"),
        ("max_rate = 1000001", "max_rate"),
        ("max_accel = \"fast\"", "max_accel"),
        ("max_accel = 0.5", "max_accel"),
        ("max_rate = 100\nlost_minus = 100001", "lost_minus"),
        ("max_rate = 100\nlost_plus = -1", "lost_plus"),
        ("max_rate = 100\nlost_plus = 1.5", "lost_plus"),
    ] {
        let text = error_of(keys);
        let (place, message) = text.split_once(": ").unwrap();
        assert!(
            message.contains(&format!("`{key}`")) || message.contains(key),
            "{text}"
        );
        assert!(
            place.starts_with("m.toml:") && !text.contains('\n'),
            "{text}"
        );
        let numbers: Vec<&str> = place.split(':').skip(1).collect();
        assert!(
            numbers.len() == 2 && numbers.iter().all(|n| n.parse::<usize>().is_ok()),
            "{text}"
        );
    }
    assert!(error_of("max_rate = 100\nlost_plus = 1.5").starts_with("m.toml:9:13:"));
}

/// A limit and a loss within range load, with the defaults of 128 and 64.
#[test]
fn c12_the_defaults_and_the_range_ends_load() {
    let machine = machine("max_accel = 1\nlost_plus = 0\nlost_minus = 100000");
    let limits = machine.stall_limits(machsim_core::Axis(0)).unwrap();
    assert_eq!((limits.lost_plus, limits.lost_minus), (0, 100_000));
    let limits = self::machine("max_rate = 1000000")
        .stall_limits(machsim_core::Axis(1))
        .unwrap();
    assert_eq!((limits.lost_plus, limits.lost_minus), (128, 64));
    assert!(!Machine::generic_3axis().has_stall_limits());
}

/// What the consumers that follow the firmware's counts see after a loss (spec ds2m, table of what follows what).
#[test]
fn a3_fault_positions_and_the_power_cut_line_stay_commanded() {
    let mut events = plus_leg();
    events.push(FirmwareEvent::FaultPoint {
        at: Ns(LEG * SPACING + 1),
        n: 0,
    });
    let found = machsim_core::points::reached(&model(), &events);
    assert_eq!(found[0], Some((Ns(LEG * SPACING + 1), [108.0, 100.0, 0.0])));
    events.push(FirmwareEvent::PowerCut {
        at: Ns(LEG * SPACING + 2),
        axis: machsim_core::Axis(0),
        end: End::Max,
    });
    let text = dump::power_cut_text(&model(), &events).unwrap();
    assert!(text.ends_with("at X 108.000"), "{text}");
}
