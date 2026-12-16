//! Spec ed3f criteria 8 to 13 and 20 (core part): the tool changer's waits on the timeline, slots, warnings, and the
//! playback that sends `ToolChange`, `Tool` and `Warning`, seeks into a wait and follows a live run.

use machsim_core::changer::{Changer, Rack, Slot, Timeline};
use machsim_core::config::{parse_machine, parse_tools};
use machsim_core::cut::{StockRun, ToolTable};
use machsim_core::playback::Playback;
use machsim_core::stock::{DEFAULT_CELL, Stock, StockBox, Tool};
use machsim_core::stream::{ClientMessage, ServerMessage, SpeedFactor, WarningCode};
use machsim_core::{
    ClockRate, FirmwareEvent, Machine, Mm, Ns, Run, SpindleS, ToolNumber, parse_events,
};

use crate::support::{fixture, polyline_events, step};

const S: u64 = 1_000_000_000;
const TICK: Ns = Ns(16_666_667);

fn tool_changed(at: u64, tool: u32) -> FirmwareEvent {
    FirmwareEvent::ToolChanged {
        at: Ns(at),
        tool: ToolNumber(tool),
    }
}

fn spindle_on(at: u64) -> FirmwareEvent {
    FirmwareEvent::Spindle {
        at: Ns(at),
        on: true,
        ccw: false,
        s: SpindleS::whole(12_000),
    }
}

fn manual(seconds: u64) -> Changer {
    Changer::Manual {
        change_time: Ns(seconds * S),
    }
}

/// A magazine of `change` seconds whose slots 1 to 3 hold tools 1 to 3.
fn magazine(seconds: u64) -> Changer {
    Changer::Magazine {
        change_time: Ns(seconds * S),
        slots: (1..=3)
            .map(|n| Slot {
                slot: n,
                tool: ToolNumber(n),
            })
            .collect(),
        rack: Rack {
            x: Mm(10.0),
            y: Mm(190.0),
            z: Mm(-20.0),
            pitch: Mm(40.0),
        },
    }
}

fn library(numbers: &[u32]) -> ToolTable {
    let mut tools = ToolTable::new();
    for number in numbers {
        tools.insert(ToolNumber(*number), Tool::flat(Mm(6.0)).unwrap());
    }
    tools
}

fn default_stock() -> Stock {
    Stock::new(StockBox::default_box(), DEFAULT_CELL).unwrap()
}

fn recorded(events: Vec<FirmwareEvent>, tools: ToolTable, changer: Changer) -> Playback {
    let run = Run::new(Machine::generic_3axis(), events).unwrap();
    Playback::recorded(&run)
        .unwrap()
        .with_cutting(Some(default_stock()), tools)
        .with_changer(changer)
}

fn play_max(playback: &mut Playback) -> Vec<ServerMessage> {
    let mut out = playback.begin();
    out.extend(playback.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Max,
    }));
    out.extend(playback.handle(&ClientMessage::Play));
    for _ in 0..1_000_000 {
        let batch = playback.advance(TICK);
        let ended = batch
            .iter()
            .any(|m| matches!(m, ServerMessage::Ended { .. }));
        out.extend(batch);
        if ended {
            return out;
        }
    }
    panic!("the run did not end");
}

/// T1 at 0 (from no tool), one X step at 1 s, T2 at 5 s, X steps at 7 s and 8 s (firmware time). With a change time of
/// 5 s the first wait is 0..5 s, so T2 arrives at 10.000 s and the step at 7 s comes at 17.000 s.
fn two_changes() -> Vec<FirmwareEvent> {
    vec![
        tool_changed(0, 1),
        spindle_on(0),
        step(S, 0b001, 0),
        tool_changed(5 * S, 2),
        step(7 * S, 0b001, 0),
        step(8 * S, 0b001, 0),
    ]
}

/// at, from, to, slot, duration.
type ChangeRow = (u64, Option<u32>, u32, Option<u32>, u64);

fn tool_changes(messages: &[ServerMessage]) -> Vec<ChangeRow> {
    messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::ToolChange {
                at_ns,
                from,
                to,
                slot,
                duration_ns,
                ..
            } => Some((at_ns.0, from.map(|t| t.0), to.0, *slot, duration_ns.0)),
            _ => None,
        })
        .collect()
}

fn tools_sent(messages: &[ServerMessage]) -> Vec<(u64, u32)> {
    messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Tool { at_ns, tool, .. } => Some((at_ns.0, tool.0)),
            _ => None,
        })
        .collect()
}

fn warnings(messages: &[ServerMessage]) -> Vec<(u64, WarningCode, String)> {
    messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Warning { at_ns, code, text } => Some((at_ns.0, *code, text.clone())),
            _ => None,
        })
        .collect()
}

fn x_positions(messages: &[ServerMessage]) -> Vec<(u64, f64)> {
    messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Position { at_ns, x, .. } => Some((at_ns.0, x.0)),
            _ => None,
        })
        .collect()
}

#[test]
fn c09_the_machine_stands_still_for_the_change_time_and_the_run_gets_longer() {
    let tools = library(&[1, 2]);
    let mut playback = recorded(two_changes(), tools.clone(), manual(5));
    assert_eq!(playback.duration(), Ns(18 * S), "8 s plus two waits of 5 s");
    let out = play_max(&mut playback);
    assert_eq!(
        tool_changes(&out),
        [(0, None, 1, None, 5 * S), (10 * S, Some(1), 2, None, 5 * S)]
    );
    assert_eq!(tools_sent(&out), [(5 * S, 1), (15 * S, 2)]);
    let x = x_positions(&out);
    let step_mm = 1.0 / 250.0;
    // One step before the change, the next at 17 s: nothing moves from 10 s to 15 s and up to 17 s.
    for (at, value) in &x {
        if (6 * S..17 * S).contains(at) {
            assert_eq!(*value, step_mm, "at {at}");
        }
    }
    assert!(
        x.iter().any(|(at, v)| *at == 17 * S && *v == 2.0 * step_mm),
        "{x:?}"
    );
    assert!(x.iter().all(|(at, v)| *at >= 17 * S || *v <= step_mm));

    // The tool cuts from 15 s on: the delayed events fed up to 14.999 s cut with T1, from 15 s with T2.
    let (events, _) = Timeline::new(manual(5), &tools).rebase(&two_changes());
    let mut tools_ball = ToolTable::new();
    tools_ball.insert(ToolNumber(1), Tool::flat(Mm(6.0)).unwrap());
    tools_ball.insert(ToolNumber(2), Tool::ball(Mm(3.0)).unwrap());
    let mut run = StockRun::new(&Machine::generic_3axis(), default_stock(), tools_ball);
    let before: Vec<_> = events.iter().filter(|e| e.at() < Ns(15 * S)).collect();
    for event in &before {
        run.apply(event).unwrap();
    }
    assert_eq!(run.tool(), Tool::flat(Mm(6.0)).unwrap());
    for event in &events[before.len()..] {
        if event.at() == Ns(15 * S) {
            run.apply(event).unwrap();
        }
    }
    assert_eq!(run.tool(), Tool::ball(Mm(3.0)).unwrap());
}

#[test]
fn c10_a_magazine_names_the_slot_and_warns_once_for_a_tool_outside_it() {
    // T2 (slot 2), T5 (in no slot), T5 again, T3 (slot 3).
    let events = vec![
        tool_changed(S, 2),
        tool_changed(2 * S, 5),
        tool_changed(3 * S, 5),
        tool_changed(4 * S, 3),
    ];
    let mut playback = recorded(events.clone(), library(&[1, 2, 3, 5]), magazine(1));
    let out = play_max(&mut playback);
    let slots: Vec<(u32, Option<u32>)> = tool_changes(&out).iter().map(|c| (c.2, c.3)).collect();
    assert_eq!(slots, [(2, Some(2)), (5, None), (5, None), (3, Some(3))]);
    assert_eq!(
        tools_sent(&out).iter().map(|t| t.1).collect::<Vec<_>>(),
        [2, 5, 5, 3]
    );
    let warned = warnings(&out);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(
        (warned[0].0, warned[0].1),
        (3 * S, WarningCode::NotInMagazine)
    );
    assert!(warned[0].2.contains('5'), "{}", warned[0].2);

    let mut manual_playback = recorded(events, library(&[1, 2, 3, 5]), manual(1));
    let out = play_max(&mut manual_playback);
    assert!(tool_changes(&out).iter().all(|c| c.3.is_none()));
    assert!(warnings(&out).is_empty());
}

#[test]
fn c11_an_unknown_tool_warns_once_and_cuts_as_a_flat_6_mm() {
    let (name, text) = (
        "hobby-tools.toml",
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../config/tools/hobby-tools.toml"),
        )
        .unwrap(),
    );
    let hobby = parse_tools(name, &text).unwrap().tools;
    let path = [[20.0, 20.0, 0.0], [20.0, 20.0, -2.0], [60.0, 30.0, -2.0]];
    let mut unknown = polyline_events(&path, 7);
    // A second change to T7 later: still one warning for the number.
    let end = unknown.last().unwrap().at().0;
    unknown.push(tool_changed(end + 1_000, 7));
    let mut seven = recorded(unknown, hobby, manual(0));
    let out = play_max(&mut seven);
    let warned = warnings(&out);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!((warned[0].0, warned[0].1), (0, WarningCode::UnknownTool));
    assert!(warned[0].2.contains("tool 7"), "{}", warned[0].2);
    assert!(
        matches!(out.last(), Some(ServerMessage::Ended { .. })),
        "the run goes on"
    );

    let mut flat = recorded(polyline_events(&path, 1), library(&[1]), manual(0));
    play_max(&mut flat);
    assert_eq!(
        seven.stock().unwrap().heights(),
        flat.stock().unwrap().heights()
    );
    assert!(seven.stock().unwrap().removed_volume().0 > 100.0);
}

#[test]
fn c12_every_change_waits_and_a_change_during_a_wait_waits_for_it() {
    let tools = library(&[2]);
    let (_, changes) =
        Timeline::new(manual(5), &tools).rebase(&[tool_changed(S, 2), tool_changed(2 * S, 2)]);
    let times: Vec<(u64, u64)> = changes.iter().map(|c| (c.at.0, c.duration.0)).collect();
    assert_eq!(times, [(S, 5 * S), (7 * S, 5 * S)], "same tool, both full");

    // A second ToolChanged at 3 s while the first wait (1 s to 6 s) runs.
    let (events, changes) = Timeline::new(manual(5), &tools).rebase(&[
        tool_changed(S, 2),
        tool_changed(3 * S, 2),
        step(4 * S, 1, 0),
    ]);
    assert!(changes[1].at >= changes[0].end(), "{changes:?}");
    assert_eq!(changes[1].at, Ns(8 * S));
    assert_eq!(events.last().unwrap().at(), Ns(14 * S));
}

#[test]
fn c13_a_seek_into_a_wait_repeats_the_change_and_a_seek_after_it_equals_a_whole_run() {
    let tools = library(&[1, 2]);
    let mut playback = recorded(two_changes(), tools.clone(), magazine(5));
    playback.begin();
    let out = playback.handle(&ClientMessage::Seek {
        at_ns: 12 * S as i64,
    });
    assert!(matches!(out[0], ServerMessage::Reset { at_ns } if at_ns == Ns(12 * S)));
    assert_eq!(tool_changes(&out), [(12 * S, Some(1), 2, Some(2), 3 * S)]);
    assert_eq!(tools_sent(&out).last(), Some(&(5 * S, 1)), "the old tool");
    let x = x_positions(&out);
    assert_eq!(
        x.last(),
        Some(&(12 * S, 1.0 / 250.0)),
        "the position before the change"
    );

    for at in [5 * S, 15 * S, 16 * S, 18 * S] {
        let out = playback.handle(&ClientMessage::Seek { at_ns: at as i64 });
        assert!(
            tool_changes(&out).is_empty(),
            "outside a wait at {at}: {out:?}"
        );
        // The stock and tool of a run that was never interrupted.
        let (events, _) = Timeline::new(magazine(5), &tools).rebase(&two_changes());
        let mut whole = StockRun::new(&Machine::generic_3axis(), default_stock(), tools.clone());
        whole
            .feed(&events[..events.partition_point(|e| e.at() <= Ns(at))])
            .unwrap();
        assert_eq!(playback.stock().unwrap().heights(), whole.stock().heights());
        let expected_tool = if at >= 15 * S { 2 } else { 1 };
        assert_eq!(
            tools_sent(&out).last().map(|t| t.1),
            Some(expected_tool),
            "at {at}"
        );
    }
}

#[test]
fn c08_a_change_time_of_0_equals_the_m585_stream() {
    let events = parse_events(
        &fixture("3axis-fast-a.events.txt.gz"),
        ClockRate::GRBLHAL_SIM,
    )
    .unwrap();
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/config/equivalent");
    let machine_text = std::fs::read_to_string(dir.join("machine.toml")).unwrap();
    let tools_text = std::fs::read_to_string(dir.join("tools.toml")).unwrap();
    let machine = parse_machine("machine.toml", &machine_text).unwrap();
    let tools = parse_tools("tools.toml", &tools_text).unwrap().tools;
    assert_eq!(machine.changer.change_time(), Ns(0));

    let mut m585 = recorded(events.clone(), ToolTable::new(), Changer::default());
    let mut configured =
        Playback::recorded(&Run::new(machine.machine.clone(), events.clone()).unwrap())
            .unwrap()
            .with_cutting(Some(default_stock()), tools.clone())
            .with_changer(machine.changer.clone());
    let expected = play_max(&mut m585);
    let got = play_max(&mut configured);
    assert_eq!(got, expected, "every message after Hello");
    assert_eq!(
        configured.stock().unwrap().heights(),
        m585.stock().unwrap().heights()
    );

    let mut whole = StockRun::new(&machine.machine, default_stock(), tools);
    whole.feed(&events).unwrap();
    assert_eq!(whole.stock().heights(), m585.stock().unwrap().heights());
    let run = Run::new(Machine::generic_3axis(), events).unwrap();
    let last = got
        .iter()
        .rev()
        .find_map(|m| match m {
            ServerMessage::Position { x, y, z, .. } => Some([x.0, y.0, z.0]),
            _ => None,
        })
        .unwrap();
    let final_position: Vec<f64> = run
        .final_state()
        .unwrap()
        .position()
        .iter()
        .map(|v| v.0)
        .collect();
    assert_eq!(last.to_vec(), final_position);
}

#[test]
fn c20_a_live_run_is_delayed_like_the_recorded_one() {
    let tools = library(&[1, 2]);
    let mut recorded_playback = recorded(two_changes(), tools.clone(), manual(5));
    let recorded_out = play_max(&mut recorded_playback);

    let mut live = Playback::live(Machine::generic_3axis())
        .with_cutting(Some(default_stock()), tools)
        .with_changer(manual(5));
    let events = two_changes();
    let mut live_out = live.begin();
    live_out.extend(live.push(&events[..3]).unwrap());
    live_out.extend(live.push(&events[3..]).unwrap());
    assert_eq!(tool_changes(&live_out), tool_changes(&recorded_out));
    assert_eq!(tools_sent(&live_out), tools_sent(&recorded_out));
    assert_eq!(
        live.stock().unwrap().heights(),
        recorded_playback.stock().unwrap().heights()
    );
    // Firmware times after a wait are earlier than the delayed ones; the live feed still takes them in order.
    assert!(live.push(&[step(9 * S, 1, 0)]).is_ok());

    // A late client: Reset at the delayed time, the whole grid; no change is running once the feed is in.
    let mut late = Playback::live(Machine::generic_3axis())
        .with_cutting(Some(default_stock()), library(&[1, 2]))
        .with_changer(manual(5));
    let join = late.late_join(&events);
    assert!(matches!(join[0], ServerMessage::Reset { at_ns } if at_ns == Ns(18 * S)));
    assert!(matches!(join[1], ServerMessage::StockDelta { .. }));
    assert_eq!(join.len(), 2);
    assert!(
        Playback::live(Machine::generic_3axis())
            .late_join(&[])
            .is_empty()
    );
}

#[test]
fn c20_configure_and_reload_are_refused_by_a_live_playback() {
    let mut live = Playback::live(Machine::generic_3axis());
    for message in [
        ClientMessage::Reload,
        ClientMessage::Configure {
            job: None,
            machine: Some("atc-router".to_owned()),
            tools: None,
            material: None,
        },
    ] {
        let out = live.handle(&message);
        assert!(
            matches!(
                &out[..],
                [ServerMessage::Error {
                    code: machsim_core::stream::ErrorCode::Unsupported,
                    ..
                }]
            ),
            "{out:?}"
        );
    }
}
