//! Spec hzak part C (criteria 31 to 34 and 37, core part): the start tool, mounts, the holds of a recorded run and the
//! rule file for a mounted tool. Expected values are written by hand from the spec.

use machsim_core::changer::Changer;
use machsim_core::config::{parse_machine, parse_tools, probes_of};
use machsim_core::cut::ToolTable;
use machsim_core::job::Mount;
use machsim_core::mount::{ToolPlan, suggested, with_mount};
use machsim_core::playback::Playback;
use machsim_core::probe::ContactModel;
use machsim_core::stock::{DEFAULT_CELL, Stock, StockBox, Tool};
use machsim_core::stream::{ClientMessage, ErrorCode, HoldReason, ServerMessage, SpeedFactor};
use machsim_core::{FirmwareEvent, Machine, Mm, Ns, Run, SpindleS, ToolNumber};

use crate::support::{polyline_events, step};

const S: u64 = 1_000_000_000;
const TICK: Ns = Ns(16_666_667);

fn tool_changed(at: u64, tool: u32) -> FirmwareEvent {
    FirmwareEvent::ToolChanged {
        at: Ns(at),
        tool: ToolNumber(tool),
    }
}

/// Spindle on, T1 at 1 s, a step at 2 s, T2 at 5 s, steps at 6 s and 7 s (firmware time).
fn events() -> Vec<FirmwareEvent> {
    vec![
        FirmwareEvent::Spindle {
            at: Ns(0),
            on: true,
            ccw: false,
            s: SpindleS::whole(12_000),
        },
        tool_changed(S, 1),
        step(2 * S, 0b001, 0),
        tool_changed(5 * S, 2),
        step(6 * S, 0b001, 0),
        step(7 * S, 0b001, 0),
    ]
}

fn library() -> ToolTable {
    let mut tools = ToolTable::new();
    for number in 1..=3 {
        tools.insert(ToolNumber(number), Tool::flat(Mm(3.0)).unwrap());
    }
    tools
}

fn plan(start: Option<u32>, confirm: bool, mounts: &[(u32, u32)]) -> ToolPlan {
    ToolPlan {
        start: start.map(ToolNumber),
        mounts: mounts
            .iter()
            .map(|(program, tool)| Mount {
                program: *program,
                tool: *tool,
            })
            .collect(),
        confirm,
    }
}

fn recorded(plan: ToolPlan) -> Playback {
    let run = Run::new(Machine::generic_3axis(), events()).unwrap();
    Playback::recorded(&run)
        .unwrap()
        .with_cutting(
            Some(Stock::new(StockBox::default_box(), DEFAULT_CELL).unwrap()),
            library(),
        )
        .with_tool_plan(plan)
        .with_changer(Changer::Manual { change_time: Ns(0) })
}

/// Plays at speed max until the run ends or stops at a hold; the messages.
fn play(playback: &mut Playback) -> Vec<ServerMessage> {
    let mut out = playback.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Max,
    });
    out.extend(playback.handle(&ClientMessage::Play));
    for _ in 0..100_000 {
        let batch = playback.advance(TICK);
        let stop = batch
            .iter()
            .any(|m| matches!(m, ServerMessage::Ended { .. } | ServerMessage::Hold { .. }));
        out.extend(batch);
        if stop {
            return out;
        }
    }
    panic!("the run neither ended nor held");
}

fn tools(messages: &[ServerMessage]) -> Vec<(u64, u32, Option<u32>)> {
    messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Tool {
                at_ns,
                tool,
                programmed,
            } => Some((at_ns.0, tool.0, programmed.map(|p| p.0))),
            _ => None,
        })
        .collect()
}

#[test]
fn c31_the_start_tool_is_announced_at_zero_and_none_is_announced_without_one() {
    let mut with = recorded(plan(Some(3), false, &[]));
    assert_eq!(tools(&with.begin()), [(0, 3, None)]);
    let mut without = recorded(plan(None, false, &[]));
    assert!(tools(&without.begin()).is_empty());
}

#[test]
fn c31_a_seek_announces_the_start_tool_again_after_the_reset() {
    let mut playback = recorded(plan(Some(3), false, &[]));
    playback.begin();
    let out = playback.handle(&ClientMessage::Seek { at_ns: 0 });
    assert!(matches!(out[0], ServerMessage::Reset { .. }));
    assert_eq!(tools(&out), [(0, 3, None)]);
}

#[test]
fn c31_the_first_change_to_the_start_tool_changes_nothing() {
    // The firmware has T1 already: it holds no change and sends no event (the recording has one).
    let mut playback = recorded(plan(Some(1), true, &[]));
    playback.begin();
    let out = play(&mut playback);
    // The first hold is the change to T2 at 5 s, not the one to T1 at 1 s.
    let hold = out
        .iter()
        .find_map(|m| match m {
            ServerMessage::Hold { at_ns, to, .. } => Some((at_ns.0, to.map(|t| t.0))),
            _ => None,
        })
        .unwrap();
    assert_eq!(hold, (5 * S, Some(2)));
}

#[test]
fn c32_the_clock_stops_at_each_manual_change_and_goes_on_with_continue() {
    let mut playback = recorded(plan(None, true, &[]));
    playback.begin();
    let out = play(&mut playback);
    let last = out.last().unwrap();
    assert!(matches!(last, ServerMessage::State { playing: false, .. }));
    let hold = out
        .iter()
        .find(|m| matches!(m, ServerMessage::Hold { .. }))
        .unwrap();
    assert_eq!(
        *hold,
        ServerMessage::Hold {
            at_ns: Ns(S),
            reason: HoldReason::ToolChange,
            from: None,
            to: Some(ToolNumber(1)),
            suggested: Some(ToolNumber(1)),
            line: None,
        }
    );
    // No Position after the hold's time, and the new tool is not announced yet.
    let positions: Vec<u64> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Position { at_ns, .. } => Some(at_ns.0),
            _ => None,
        })
        .collect();
    assert!(positions.iter().all(|at| *at <= S));
    assert!(tools(&out).is_empty());
    assert!(playback.hold().is_some());
    // Continue goes on; the run stops again at T2 and ends after the second Continue.
    let go = playback.handle(&ClientMessage::Continue { tool: None });
    assert_eq!(
        go,
        [ServerMessage::State {
            playing: true,
            speed: SpeedFactor::Max,
            at_ns: Ns(S)
        }]
    );
    let second = play_on(&mut playback);
    assert_eq!(tools(&second), [(S, 1, None)]);
    let hold2 = second
        .iter()
        .find_map(|m| match m {
            ServerMessage::Hold {
                at_ns, from, to, ..
            } => Some((at_ns.0, from.map(|f| f.0), to.map(|t| t.0))),
            _ => None,
        })
        .unwrap();
    assert_eq!(hold2, (5 * S, Some(1), Some(2)));
    // `Play` goes on like `Continue`.
    playback.handle(&ClientMessage::Play);
    let third = play_on(&mut playback);
    assert!(
        third
            .iter()
            .any(|m| matches!(m, ServerMessage::Ended { .. }))
    );
}

/// Goes on advancing a playback that was told to continue.
fn play_on(playback: &mut Playback) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    for _ in 0..100_000 {
        let batch = playback.advance(TICK);
        let stop = batch
            .iter()
            .any(|m| matches!(m, ServerMessage::Ended { .. } | ServerMessage::Hold { .. }));
        out.extend(batch);
        if stop {
            return out;
        }
    }
    panic!("the run neither ended nor held");
}

#[test]
fn c32_a_seek_before_a_change_stops_there_again_and_a_seek_past_it_does_not() {
    let mut playback = recorded(plan(None, true, &[]));
    playback.begin();
    // Past the first change (1 s): the next hold is the one at 5 s.
    playback.handle(&ClientMessage::Seek {
        at_ns: (2 * S) as i64,
    });
    playback.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Max,
    });
    playback.handle(&ClientMessage::Play);
    let out = play_on(&mut playback);
    let at: Vec<u64> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Hold { at_ns, .. } => Some(at_ns.0),
            _ => None,
        })
        .collect();
    assert_eq!(at, [5 * S]);
    // Back to the start: the first hold again.
    playback.handle(&ClientMessage::Seek { at_ns: 0 });
    playback.handle(&ClientMessage::Play);
    let again = play_on(&mut playback);
    assert!(again.iter().any(|m| matches!(
        m,
        ServerMessage::Hold { at_ns, .. } if at_ns.0 == S
    )));
}

#[test]
fn c32_confirm_off_or_a_magazine_never_stops() {
    let mut playback = recorded(plan(None, false, &[]));
    playback.begin();
    let out = play(&mut playback);
    assert!(out.iter().all(|m| !matches!(m, ServerMessage::Hold { .. })));
    assert!(out.iter().any(|m| matches!(m, ServerMessage::Ended { .. })));
}

#[test]
fn c34_continue_without_a_hold_is_not_held_and_a_tool_outside_the_library_is_refused() {
    let mut playback = recorded(plan(None, true, &[]));
    playback.begin();
    let out = playback.handle(&ClientMessage::Continue { tool: None });
    assert!(matches!(
        out[0],
        ServerMessage::Error {
            code: ErrorCode::NotHeld,
            ..
        }
    ));
    play(&mut playback);
    let out = playback.handle(&ClientMessage::Continue { tool: Some(7) });
    match &out[0] {
        ServerMessage::Error { code, text } => {
            assert_eq!(*code, ErrorCode::BadMessage);
            assert!(text.contains('7'), "{text}");
        }
        other => panic!("{other:?}"),
    }
    // The hold stays.
    assert!(playback.hold().is_some());
}

#[test]
fn c33_a_mount_changes_the_tool_and_says_which_the_program_asked_for() {
    let mut playback = recorded(plan(None, false, &[(2, 3)]));
    playback.begin();
    let out = play(&mut playback);
    assert_eq!(tools(&out), [(S, 1, None), (5 * S, 3, Some(2))]);
    let change = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Tool { .. } => None,
            other => Some(other),
        })
        .find(|m| matches!(m, ServerMessage::Hold { .. }));
    assert!(change.is_none());
}

#[test]
fn c33_the_hold_suggests_the_mounted_tool_and_resuming_continues_after_it() {
    let mut playback = recorded(plan(None, true, &[(2, 3)]));
    playback.begin();
    play(&mut playback);
    playback.handle(&ClientMessage::Continue { tool: None });
    let out = play_on(&mut playback);
    let hold = out
        .iter()
        .find_map(|m| match m {
            ServerMessage::Hold { to, suggested, .. } => {
                Some((to.map(|t| t.0), suggested.map(|t| t.0)))
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(hold, (Some(2), Some(3)));
    let info = playback.hold().unwrap();
    assert_eq!((info.programmed.0, info.suggested.0), (2, 3));
    // A fresh playback of the same run (the server made it with the mount) resumes at the hold.
    let mut fresh = recorded(plan(None, true, &[(2, 3)]));
    fresh.begin();
    let out = fresh.resume_after_hold(info.at);
    assert!(matches!(out[0], ServerMessage::Reset { .. }));
    assert!(matches!(
        out.last().unwrap(),
        ServerMessage::State { playing: true, .. }
    ));
    let rest = play_on(&mut fresh);
    assert_eq!(tools(&rest), [(5 * S, 3, Some(2))]);
}

#[test]
fn c33_the_mount_table_helpers() {
    let mounts = [Mount {
        program: 2,
        tool: 3,
    }];
    assert_eq!(suggested(&mounts, 2), 3);
    assert_eq!(suggested(&mounts, 1), 1);
    let values = machsim_core::job::JobValues::default();
    let with = with_mount(&values, 2, 3);
    assert_eq!(with.mounts, mounts);
    // The program's own number removes the entry, another number replaces it.
    assert!(with_mount(&with, 2, 2).mounts.is_empty());
    assert_eq!(with_mount(&with, 2, 4).mounts[0].tool, 4);
}

#[test]
fn c37_the_rules_of_a_mounted_tool_go_to_the_firmwares_tool_number() {
    let read = |path: &str| {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join(path),
        )
        .unwrap()
    };
    let machine =
        parse_machine("probe-router", &read("config/machines/probe-router.toml")).unwrap();
    let tools = parse_tools("probe-tools", &read("config/tools/probe-tools.toml"))
        .unwrap()
        .tools;
    let (probes, _) = probes_of("probe-router", &machine, Some(Mm(-60.0)));
    let rules = ContactModel::new(&machine.machine, probes, &tools)
        .unwrap()
        .rules();
    // The firmware holds T2 (gauge 37.5) and T1 (gauge 40... setter at -30 for T1) is mounted: T2's lines get T1's.
    let as_t1 = rules.with_tool_as(2, 1);
    let z_of = |rules: &machsim_core::probe::Rules, tool: u32| -> Vec<String> {
        rules
            .text()
            .lines()
            .filter(|line| !line.starts_with("machsim"))
            .filter(|line| line.split_whitespace().nth(1) == Some(&tool.to_string()))
            .map(|line| {
                line.split_whitespace()
                    .skip(2)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    };
    assert_eq!(z_of(&as_t1, 2), z_of(&rules, 1));
    assert_eq!(z_of(&as_t1, 1), z_of(&rules, 1));
    assert_eq!(z_of(&as_t1, 0), z_of(&rules, 0));
    // The same number changes nothing; a tool without rules of its own takes the tool 0 lines.
    assert_eq!(rules.with_tool_as(1, 1), rules);
    assert_eq!(z_of(&rules.with_tool_as(1, 9), 1), z_of(&rules, 0));
    assert_eq!(rules.with_tool_as(0, 1), rules);
}

#[test]
fn c32_confirm_switched_on_mid_run_does_not_hold_at_changes_the_clock_has_passed() {
    let mut playback = recorded(plan(None, false, &[]));
    playback.begin();
    playback.handle(&ClientMessage::Play);
    for _ in 0..100_000 {
        playback.advance(TICK);
        if playback.now() > Ns(5 * S + S / 2) {
            break;
        }
    }
    assert!(playback.now() > Ns(5 * S), "the clock is past both changes");
    playback.handle(&ClientMessage::Pause);
    let mut job = machsim_core::job::JobInfo::default();
    job.values.confirm = true;
    playback.set_job(job, Vec::new());
    let out = play(&mut playback);
    assert!(
        out.iter().all(|m| !matches!(m, ServerMessage::Hold { .. })),
        "{out:?}"
    );
    assert!(out.iter().any(|m| matches!(m, ServerMessage::Ended { .. })));
}

/// The rules of `tool`, as text without the tool number.
fn rule_lines(rules: &machsim_core::probe::Rules, tool: u32) -> Vec<String> {
    rules
        .text()
        .lines()
        .filter(|line| !line.starts_with("machsim"))
        .filter(|line| line.split_whitespace().nth(1) == Some(&tool.to_string()))
        .map(|line| {
            line.split_whitespace()
                .skip(2)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

#[test]
fn c37_mounts_that_name_each_others_numbers_all_read_the_original_rules() {
    let read = |path: &str| {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join(path),
        )
        .unwrap()
    };
    let machine =
        parse_machine("probe-router", &read("config/machines/probe-router.toml")).unwrap();
    let tools = parse_tools("probe-tools", &read("config/tools/probe-tools.toml"))
        .unwrap()
        .tools;
    let (probes, _) = probes_of("probe-router", &machine, Some(Mm(-60.0)));
    let rules = ContactModel::new(&machine.machine, probes, &tools)
        .unwrap()
        .rules();
    assert_ne!(rule_lines(&rules, 1), rule_lines(&rules, 2));
    // The two tools swapped.
    let swapped = rules.with_tools_as(&[(1, 2), (2, 1)]);
    assert_eq!(rule_lines(&swapped, 1), rule_lines(&rules, 2));
    assert_eq!(rule_lines(&swapped, 2), rule_lines(&rules, 1));
    // A chain in the job's order: 1 -> 2, then 3 -> 1: number 3 gets the lines tool 1 had, not those of number 1 now.
    let chain = rules.with_tools_as(&[(1, 2), (3, 1)]);
    assert_eq!(rule_lines(&chain, 1), rule_lines(&rules, 2));
    assert_eq!(rule_lines(&chain, 3), rule_lines(&rules, 1));
    // A single pair is `with_tool_as`.
    assert_eq!(rules.with_tools_as(&[(2, 1)]), rules.with_tool_as(2, 1));
    assert_eq!(rules.with_tools_as(&[]), rules);
}

#[test]
fn c36_a_tool_put_in_by_hand_is_a_change_that_no_mount_touches() {
    use machsim_core::changer::Intervention;
    // The program asks for T1, which is mounted as T3; at the hold the customer puts T1 itself in.
    let mut playback = Playback::live(Machine::generic_3axis())
        .with_cutting(
            Some(Stock::new(StockBox::default_box(), DEFAULT_CELL).unwrap()),
            library(),
        )
        .with_tool_plan(plan(None, false, &[(1, 3)]))
        .with_changer(Changer::Manual {
            change_time: Ns(2 * S),
        });
    playback.begin();
    playback.push(&[tool_changed(S, 1)]).unwrap();
    assert_eq!(playback.tool(), Some(ToolNumber(3)));
    let out = playback.intervene(&Intervention::ByHand(ToolNumber(1)));
    assert_eq!(playback.tool(), Some(ToolNumber(1)));
    // T1 at 1 s took 2 s; the change by hand starts at 3 s and takes 2 s.
    assert_eq!(tools(&out), [(5 * S, 1, None)]);
    assert!(
        out.iter().any(|m| matches!(
            m,
            ServerMessage::ToolChange {
                from: Some(ToolNumber(3)),
                to: ToolNumber(1),
                programmed: None,
                ..
            }
        )),
        "{out:?}"
    );
    // The same tool again is no change.
    assert!(
        playback
            .intervene(&Intervention::ByHand(ToolNumber(1)))
            .is_empty()
    );
}

#[test]
fn c33_a_late_client_sees_the_tool_that_was_mounted_at_each_change() {
    use machsim_core::changer::Intervention;
    // T1 at 1 s and T2 at 5 s; the mount 2 -> 3 was made after the first change.
    let history = events();
    let steps = [(
        3,
        Intervention::Mounts(vec![Mount {
            program: 2,
            tool: 3,
        }]),
    )];
    let early = recorded(plan(None, false, &[]));
    assert_eq!(early.tool_after(&history[..3], &steps), Some(ToolNumber(1)));
    assert_eq!(early.tool_after(&history, &steps), Some(ToolNumber(3)));
    // Without the step the mount table of the client would decide: it has the mount from the start.
    let mounted = recorded(plan(None, false, &[(1, 3), (2, 3)]));
    assert_eq!(mounted.tool_after(&history, &[]), Some(ToolNumber(3)));
    assert_eq!(
        mounted.tool_after(&history[..3], &[(0, Intervention::Mounts(Vec::new()))]),
        Some(ToolNumber(1))
    );
}

#[test]
fn c31_cuts_before_the_first_t_use_the_start_tool() {
    let path = [[20.0, 20.0, 0.0], [20.0, 20.0, -2.0], [60.0, 30.0, -2.0]];
    let mut tools = ToolTable::new();
    tools.insert(ToolNumber(1), Tool::flat(Mm(2.0)).unwrap());
    tools.insert(ToolNumber(3), Tool::flat(Mm(10.0)).unwrap());
    let cut = |events: Vec<FirmwareEvent>, start: Option<u32>| {
        let run = Run::new(Machine::generic_3axis(), events).unwrap();
        let mut playback = Playback::recorded(&run)
            .unwrap()
            .with_cutting(
                Some(Stock::new(StockBox::default_box(), DEFAULT_CELL).unwrap()),
                tools.clone(),
            )
            .with_tool_plan(plan(start, false, &[]))
            .with_changer(Changer::Manual { change_time: Ns(0) });
        playback.begin();
        play(&mut playback);
        playback.stock().unwrap().heights().to_vec()
    };
    // The same path with the tool named by the program, without a `T` event but the start tool 3, and with the default tool.
    let named = cut(polyline_events(&path, 3), None);
    let without_t = polyline_events(&path, 3)
        .into_iter()
        .skip(1)
        .collect::<Vec<_>>();
    let started = cut(without_t.clone(), Some(3));
    let default = cut(without_t, None);
    assert_eq!(
        started, named,
        "the start tool cuts like the program's own T3"
    );
    assert_ne!(default, named, "without a start tool the default tool cuts");
}

#[test]
fn c34_without_a_library_a_tool_outside_one_to_ninety_nine_says_so() {
    let run = Run::new(Machine::generic_3axis(), events()).unwrap();
    let playback = Playback::recorded(&run)
        .unwrap()
        .with_cutting(
            Some(Stock::new(StockBox::default_box(), DEFAULT_CELL).unwrap()),
            ToolTable::new(),
        )
        .with_tool_plan(plan(None, true, &[]))
        .with_changer(Changer::Manual { change_time: Ns(0) });
    assert!(playback.check_tool(1).is_ok());
    assert!(playback.check_tool(99).is_ok());
    for bad in [0, 100] {
        let error = playback.check_tool(bad).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("tool {bad} is not a tool number (1 to 99)")
        );
    }
}
