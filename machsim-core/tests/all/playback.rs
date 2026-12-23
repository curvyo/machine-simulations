//! Spec b9zd criteria 3 to 10 and 16 for the playback in the core. The fake clock is the list of
//! wall deltas the tests pass in; the server only feeds it real ones.

use machsim_core::playback::Playback;
use machsim_core::stream::{
    ClientMessage, Control, ErrorCode, ServerMessage, Source, SpeedFactor, encode_server,
};
use machsim_core::{
    AxisConfig, AxisMask, ClockRate, FirmwareEvent, Machine, Mm, Ns, Run, StepsPerMm, parse_events,
};

use crate::support::{fixture, step};

const TICK: Ns = Ns(16_666_667);

fn run(name: &str) -> Run {
    let events = parse_events(&fixture(name), ClockRate::GRBLHAL_SIM).unwrap();
    Run::new(Machine::generic_3axis(), events).unwrap()
}

fn send(playback: &mut Playback, message: ClientMessage) -> Vec<ServerMessage> {
    playback.handle(&message)
}

fn max_and_play(playback: &mut Playback) -> Vec<ServerMessage> {
    let mut out = send(
        playback,
        ClientMessage::Speed {
            factor: SpeedFactor::Max,
        },
    );
    out.extend(send(playback, ClientMessage::Play));
    out
}

/// Ticks the playback until `Ended` (at most 100 000 ticks).
fn drain(playback: &mut Playback) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    for _ in 0..100_000 {
        let batch = playback.advance(TICK);
        let done = batch
            .iter()
            .any(|message| matches!(message, ServerMessage::Ended { .. }));
        out.extend(batch);
        if done {
            return out;
        }
    }
    panic!("no Ended");
}

fn positions(messages: &[ServerMessage]) -> Vec<(Ns, [f64; 3])> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Position { at_ns, x, y, z } => Some((*at_ns, [x.0, y.0, z.0])),
            _ => None,
        })
        .collect()
}

fn lines(messages: &[ServerMessage]) -> Vec<String> {
    messages.iter().map(encode_server).collect()
}

#[test]
fn c03_hello_and_the_first_messages_of_a_recorded_run() {
    let run = run("stdin-min.events.txt");
    let mut playback = Playback::recorded(&run).unwrap();
    let ServerMessage::Hello {
        format_version,
        source,
        machine,
        duration_ns,
        controls,
        ..
    } = playback.hello()
    else {
        panic!("not a Hello");
    };
    assert_eq!((format_version, source), (18, Source::Recorded));
    assert_eq!(machine.name, "generic-3axis");
    let travel: Vec<(f64, f64)> = machine.axes.iter().map(|a| (a.min.0, a.max.0)).collect();
    assert_eq!(travel, [(0.0, 300.0), (0.0, 200.0), (-100.0, 0.0)]);
    assert_eq!(duration_ns, Some(run.events().last().unwrap().at()));
    assert_eq!(
        controls,
        [Control::Play, Control::Pause, Control::Speed, Control::Seek]
    );
    assert_eq!(
        playback.begin(),
        vec![
            ServerMessage::State {
                playing: false,
                speed: SpeedFactor::Factor(1.0),
                at_ns: Ns(0)
            },
            ServerMessage::Position {
                at_ns: Ns(0),
                x: Mm(0.0),
                y: Mm(0.0),
                z: Mm(0.0)
            },
        ]
    );
}

#[test]
fn c04_c05_speed_max_streams_the_whole_run_on_a_10_ms_grid() {
    let run = run("3axis-fast-a.events.txt.gz");
    let mut playback = Playback::recorded(&run).unwrap();
    // Tool 1 changes at tick 0 (the recording starts with the change), so it arrives with `begin`.
    let mut out = playback.begin();
    out.extend(max_and_play(&mut playback));
    out.extend(drain(&mut playback));

    let shown = positions(&out);
    let (last_at, last) = shown.last().unwrap();
    for (axis, expected) in last.iter().zip([0.0, 0.0, 5.0]) {
        assert!((axis - expected).abs() <= 0.004, "{last:?}");
    }
    assert_eq!(*last_at, run.events().last().unwrap().at());
    assert!(matches!(out.last(), Some(ServerMessage::Ended { .. })));
    assert_eq!(
        out.iter()
            .filter(|m| matches!(m, ServerMessage::Ended { .. }))
            .count(),
        1
    );
    assert!(matches!(out[out.len() - 2], ServerMessage::Position { .. }));

    // 4: every Position is where the core says the tool is.
    for chunk in shown.iter().step_by(37) {
        let expected = run.position_at(chunk.0).unwrap();
        for (axis, mm) in chunk.1.iter().zip(&expected) {
            assert!((axis - mm.0).abs() <= 0.001, "{chunk:?} vs {expected:?}");
        }
    }
    // 4: Tool 1 then Tool 2, at their event times.
    let tools: Vec<(Ns, u32)> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Tool { at_ns, tool, .. } => Some((*at_ns, tool.0)),
            _ => None,
        })
        .collect();
    let expected: Vec<(Ns, u32)> = run
        .events()
        .iter()
        .filter_map(|e| match e {
            FirmwareEvent::ToolChanged { at, tool } => Some((*at, tool.0)),
            _ => None,
        })
        .collect();
    assert_eq!(tools.iter().map(|t| t.1).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(tools, expected);

    // 5: no two Positions closer than 10 ms except the final one; time never goes back; fewer than steps.
    for pair in shown.windows(2).take(shown.len() - 2) {
        assert!(pair[1].0.0 - pair[0].0.0 >= 10_000_000, "{pair:?}");
    }
    assert!(shown.windows(2).all(|pair| pair[0].0 <= pair[1].0));
    let steps = run
        .events()
        .iter()
        .filter(|e| matches!(e, FirmwareEvent::Step { .. }))
        .count();
    assert!(
        shown.len() < steps,
        "{} positions for {steps} steps",
        shown.len()
    );
    // Spindle and coolant events are sent too.
    assert!(
        out.iter()
            .any(|m| matches!(m, ServerMessage::Spindle { on: true, .. }))
    );
    assert!(
        out.iter()
            .any(|m| matches!(m, ServerMessage::Coolant { flood: true, .. }))
    );
}

/// The first step of stdin-min, in ns (tick 291898128 at 16 MHz).
const FIRST_STEP: u64 = 18_243_633_000;

fn at_first_step(speed: f64) -> Playback {
    let mut playback = Playback::recorded(&run("stdin-min.events.txt")).unwrap();
    playback.begin();
    send(
        &mut playback,
        ClientMessage::Seek {
            at_ns: i64::try_from(FIRST_STEP - 1_000_000).unwrap(),
        },
    );
    send(
        &mut playback,
        ClientMessage::Speed {
            factor: SpeedFactor::Factor(speed),
        },
    );
    send(&mut playback, ClientMessage::Play);
    playback
}

#[test]
fn c06_each_wall_tick_advances_simulated_time_by_the_speed_and_sends_a_position() {
    for speed in [0.1, 1.0, 10.0] {
        let mut playback = at_first_step(speed);
        let mut previous = playback.now();
        let mut total = 0_u64;
        let mut ticks = 0;
        for tick in 0..60 {
            let out = playback.advance(TICK);
            if out.iter().any(|m| matches!(m, ServerMessage::Ended { .. })) {
                break; // the last tick is cut short by the end of the run
            }
            ticks += 1;
            let delta = playback.now().0 - previous.0;
            previous = playback.now();
            total += delta;
            let expected = 16_666_667.0 * speed;
            assert!(
                (delta as f64 - expected).abs() <= 1.0,
                "speed {speed} tick {tick}: advanced {delta} ns"
            );
            assert!(
                !positions(&out).is_empty(),
                "speed {speed} tick {tick} sent no Position"
            );
        }
        let wall = ticks as f64 * 16_666_667.0 * speed;
        assert!((total as f64 - wall).abs() <= 60.0, "{total}");
    }
}

#[test]
fn c07_pause_stops_the_positions_and_play_continues_from_the_same_time() {
    let mut playback = at_first_step(1.0);
    for _ in 0..10 {
        playback.advance(TICK);
    }
    let paused_at = playback.now();
    let state = send(&mut playback, ClientMessage::Pause);
    assert_eq!(
        state,
        vec![ServerMessage::State {
            playing: false,
            speed: SpeedFactor::Factor(1.0),
            at_ns: paused_at
        }]
    );
    for _ in 0..30 {
        assert!(playback.advance(TICK).is_empty());
    }
    assert_eq!(playback.now(), paused_at);
    let state = send(&mut playback, ClientMessage::Play);
    assert!(
        matches!(state[0], ServerMessage::State { playing: true, at_ns, .. } if at_ns == paused_at)
    );
    let out = playback.advance(TICK);
    assert!(positions(&out).iter().all(|p| p.0 > paused_at));
    assert!(!positions(&out).is_empty());
}

#[test]
fn c08_seek_sends_reset_and_the_path_up_to_the_time() {
    let run = run("3axis-fast-a.events.txt.gz");
    let mut playback = Playback::recorded(&run).unwrap();
    playback.begin();
    let t = 30_000_000_000_u64; // 30 s into the run, after the first tool change (at 0 s)
    let out = send(
        &mut playback,
        ClientMessage::Seek {
            at_ns: i64::try_from(t).unwrap(),
        },
    );
    assert_eq!(out[0], ServerMessage::Reset { at_ns: Ns(t) });
    assert!(matches!(out.last(), Some(ServerMessage::State { at_ns, .. }) if *at_ns == Ns(t)));
    let shown = positions(&out);
    assert_eq!(shown[0].0, Ns(0));
    let (last_at, last) = shown.last().unwrap();
    assert_eq!(*last_at, Ns(t));
    for (axis, mm) in last.iter().zip(run.position_at(Ns(t)).unwrap()) {
        assert!((axis - mm.0).abs() <= 0.001);
    }
    for pair in shown.windows(2).take(shown.len() - 2) {
        assert!(pair[1].0.0 - pair[0].0.0 >= 10_000_000, "{pair:?}");
    }
    // The state of the outputs at t is part of the replay: tool 1 is current.
    assert!(out.iter().any(|m| matches!(m, ServerMessage::Tool { .. })));

    let end = run.events().last().unwrap().at();
    let out = send(&mut playback, ClientMessage::Seek { at_ns: i64::MAX });
    assert_eq!(out[0], ServerMessage::Reset { at_ns: end });
    assert_eq!(positions(&out).last().unwrap().0, end);

    for bad in [-1, i64::MIN] {
        let out = send(&mut playback, ClientMessage::Seek { at_ns: bad });
        assert!(matches!(
            out.as_slice(),
            [ServerMessage::Error {
                code: ErrorCode::BadMessage,
                ..
            }]
        ));
    }
    let out = send(
        &mut playback,
        ClientMessage::Speed {
            factor: SpeedFactor::Factor(0.0),
        },
    );
    assert!(matches!(
        out.as_slice(),
        [ServerMessage::Error {
            code: ErrorCode::BadMessage,
            ..
        }]
    ));
}

#[test]
fn c09_the_end_is_sent_once_and_a_replay_is_byte_identical() {
    let mut playback = Playback::recorded(&run("stdin-min.events.txt")).unwrap();
    playback.begin();
    let mut first = max_and_play(&mut playback);
    first.extend(drain(&mut playback));
    assert_eq!(
        first
            .iter()
            .filter(|m| matches!(m, ServerMessage::Ended { .. }))
            .count(),
        1
    );
    // Play after the end does nothing more.
    let again = send(&mut playback, ClientMessage::Play);
    assert!(matches!(
        again.as_slice(),
        [ServerMessage::State { playing: false, .. }]
    ));
    assert!(playback.advance(TICK).is_empty());

    // Seek 0, Play and the same ticks twice: identical bytes.
    let mut again = Playback::recorded(&run("stdin-min.events.txt")).unwrap();
    again.begin();
    again.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Max,
    });
    let mut run_a = send(&mut again, ClientMessage::Seek { at_ns: 0 });
    run_a.extend(send(&mut again, ClientMessage::Play));
    run_a.extend(drain(&mut again));
    let mut run_b = send(&mut again, ClientMessage::Seek { at_ns: 0 });
    run_b.extend(send(&mut again, ClientMessage::Play));
    run_b.extend(drain(&mut again));
    assert_eq!(lines(&run_a), lines(&run_b));
}

#[test]
fn c10_out_of_travel_is_reported_once_per_step_and_the_position_is_not_clamped() {
    let machine = Machine::new(
        "tiny",
        vec![AxisConfig {
            steps_per_mm: StepsPerMm(400.0),
            travel_min: Mm(0.0),
            travel_max: Mm(1.0),
        }],
    )
    .unwrap();
    let events: Vec<FirmwareEvent> = (1..=600).map(|i| step(i * 1_000_000, 1, 0)).collect();
    let mut playback = Playback::recorded(&Run::new(machine, events).unwrap()).unwrap();
    playback.begin();
    let mut out = max_and_play(&mut playback);
    out.extend(drain(&mut playback));
    let reports: Vec<_> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::OutOfTravel {
                at_ns, position, ..
            } => Some((*at_ns, position.0)),
            _ => None,
        })
        .collect();
    assert_eq!(reports.len(), 200, "steps 401..=600 end beyond 1 mm");
    assert_eq!(reports[0].0, Ns(401_000_000));
    assert!((reports[199].1 - 1.5).abs() < 1e-9);
    let (_, last) = *positions(&out).last().unwrap();
    assert!((last[0] - 1.5).abs() < 1e-9, "{last:?}");
}

#[test]
fn c10_an_event_on_an_axis_the_machine_lacks_is_refused() {
    let one = Machine::new(
        "one",
        vec![AxisConfig {
            steps_per_mm: StepsPerMm(100.0),
            travel_min: Mm(0.0),
            travel_max: Mm(10.0),
        }],
    )
    .unwrap();
    let run = Run::new(one, vec![step(1, 0b10, 0)]).unwrap();
    assert!(Playback::recorded(&run).is_err());
    let _ = AxisMask(0);
}

#[test]
fn c16_a_live_playback_refuses_every_control() {
    let mut playback = Playback::live(Machine::generic_3axis());
    let ServerMessage::Hello {
        source,
        duration_ns,
        controls,
        ..
    } = playback.hello()
    else {
        panic!()
    };
    assert_eq!(
        (source, duration_ns, controls),
        (
            Source::Live,
            None,
            vec![Control::Start, Control::Stop] // spec hzak criterion 22: Start and Stop, no clock controls
        )
    );
    for message in [
        ClientMessage::Play,
        ClientMessage::Pause,
        ClientMessage::Speed {
            factor: SpeedFactor::Max,
        },
        ClientMessage::Seek { at_ns: 0 },
    ] {
        let out = send(&mut playback, message);
        assert!(
            matches!(
                out.as_slice(),
                [ServerMessage::Error {
                    code: ErrorCode::Unsupported,
                    ..
                }]
            ),
            "{out:?}"
        );
    }
    assert!(playback.advance(TICK).is_empty());
}

#[test]
fn c17_a_live_feed_sends_positions_as_events_arrive_and_a_late_joiner_gets_the_path() {
    let events = run("stdin-min.events.txt").events().to_vec();
    let mut live = Playback::live(Machine::generic_3axis());
    let mut seen = Vec::new();
    for batch in events.chunks(500) {
        seen.extend(live.push(batch).unwrap());
    }
    let shown = positions(&seen);
    let (_, last) = shown.last().unwrap();
    assert!((last[0] - 0.0).abs() <= 0.004, "{last:?}");
    assert!(shown.len() < events.len() / 2);
    // Out of order and unknown axes are refused without taking anything.
    let before = live.now();
    assert!(live.push(&[step(1, 1, 0)]).is_err());
    assert!(live.push(&[step(u64::MAX, 0b1000_0000, 0)]).is_err());
    assert_eq!(live.now(), before);

    // A late joiner replays the history in one batch: the same last position.
    let mut late = Playback::live(Machine::generic_3axis());
    let replay = late.push(&events).unwrap();
    let replayed = positions(&replay);
    assert_eq!(replayed.last().unwrap().1, shown.last().unwrap().1);
    for pair in replayed.windows(2).take(replayed.len().saturating_sub(2)) {
        assert!(pair[1].0.0 - pair[0].0.0 >= 10_000_000);
    }
    assert!(matches!(
        late.end_live().as_slice(),
        [ServerMessage::Ended { .. }]
    ));
    assert!(late.end_live().is_empty());
}
