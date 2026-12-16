//! Criteria 3, 4, 5, 7, 8, 11 and 13 with a recorded run, over the socket.

use std::time::Duration;

use machsim_core::stream::{ClientMessage, Control, ErrorCode, ServerMessage, Source, SpeedFactor};
use machsim_core::{FirmwareEvent, Mm, Ns};

use crate::support::{Server, positions, run, scratch};

#[test]
fn c03_the_first_messages_are_hello_state_and_the_start_position() {
    let mut server = Server::recorded(&scratch("c03"), "stdin-min.events.txt");
    let mut client = server.connect();
    let events = run("stdin-min.events.txt");
    let ServerMessage::Hello {
        format_version,
        source,
        machine,
        duration_ns,
        controls,
        ..
    } = client.read()
    else {
        panic!("first message is not Hello");
    };
    assert_eq!((format_version, source), (10, Source::Recorded));
    assert_eq!(machine.name, "generic-3axis");
    let travel: Vec<(f64, f64)> = machine.axes.iter().map(|a| (a.min.0, a.max.0)).collect();
    assert_eq!(travel, [(0.0, 300.0), (0.0, 200.0), (-100.0, 0.0)]);
    assert_eq!(duration_ns, Some(events.events().last().unwrap().at()));
    assert_eq!(
        controls,
        [Control::Play, Control::Pause, Control::Speed, Control::Seek]
    );
    assert_eq!(
        client.read(),
        ServerMessage::State {
            playing: false,
            speed: SpeedFactor::Factor(1.0),
            at_ns: Ns(0)
        }
    );
    assert_eq!(
        client.read(),
        ServerMessage::Position {
            at_ns: Ns(0),
            x: Mm(0.0),
            y: Mm(0.0),
            z: Mm(0.0)
        }
    );
    // Paused: nothing else comes.
    assert!(client.read_within(Duration::from_millis(300)).is_none());
}

#[test]
fn c04_c05_speed_max_streams_the_recorded_run_to_its_end() {
    let mut server = Server::recorded(&scratch("c04"), "3axis-fast-a.events.txt.gz");
    let mut client = server.connect();
    let core = run("3axis-fast-a.events.txt.gz");
    client.read(); // Hello
    client.max_and_play();
    let out = client.until_ended();
    let shown = positions(&out);
    let (_, last) = shown.last().unwrap();
    for (axis, expected) in last.iter().zip([0.0, 0.0, 5.0]) {
        assert!((axis - expected).abs() <= 0.004, "{last:?}");
    }
    // `position_at` replays the run from 0 for every call, so only a sample is compared.
    for (at, position) in shown.iter().step_by(shown.len() / 60 + 1) {
        let expected = core.position_at(Ns(*at)).unwrap();
        for (axis, mm) in position.iter().zip(&expected) {
            assert!(
                (axis - mm.0).abs() <= 0.001,
                "at {at}: {position:?} vs {expected:?}"
            );
        }
    }
    let tools: Vec<u32> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Tool { tool, .. } => Some(tool.0),
            _ => None,
        })
        .collect();
    assert_eq!(tools, [1, 2]);
    assert!(shown.windows(2).all(|pair| pair[0].0 <= pair[1].0));
    for pair in shown.windows(2).take(shown.len() - 2) {
        assert!(pair[1].0 - pair[0].0 >= 10_000_000, "{pair:?}");
    }
    let steps = core
        .events()
        .iter()
        .filter(|e| matches!(e, FirmwareEvent::Step { .. }))
        .count();
    assert!(shown.len() < steps);
    assert!(matches!(out[out.len() - 2], ServerMessage::Position { .. }));
}

/// Seeks stdin-min to just before its first step (tick 291898128).
fn near_motion(client: &mut crate::support::Client) {
    client.send(&ClientMessage::Seek {
        at_ns: 18_240_000_000,
    });
    loop {
        if matches!(client.read(), ServerMessage::State { .. }) {
            return;
        }
    }
}

#[test]
fn c07_pause_stops_positions_and_play_continues() {
    let mut server = Server::recorded(&scratch("c07"), "stdin-min.events.txt");
    let mut client = server.connect();
    client.read();
    client.read();
    client.read();
    near_motion(&mut client);
    client.send(&ClientMessage::Play);
    assert!(matches!(
        client.read(),
        ServerMessage::State { playing: true, .. }
    ));
    // Let it move for a while in wall time.
    let mut last = 0;
    for _ in 0..30 {
        if let ServerMessage::Position { at_ns, .. } = client.read() {
            last = at_ns.0;
        }
    }
    client.send(&ClientMessage::Pause);
    let paused_at = loop {
        match client.read() {
            ServerMessage::State {
                playing: false,
                at_ns,
                ..
            } => break at_ns,
            ServerMessage::Position { at_ns, .. } => last = at_ns.0,
            _ => {}
        }
    };
    assert!(last <= paused_at.0);
    assert!(
        client.read_within(Duration::from_millis(500)).is_none(),
        "positions after Pause"
    );
    client.send(&ClientMessage::Play);
    assert!(
        matches!(client.read(), ServerMessage::State { playing: true, at_ns, .. } if at_ns == paused_at)
    );
    loop {
        if let ServerMessage::Position { at_ns, .. } = client.read() {
            assert!(at_ns > paused_at);
            break;
        }
    }
}

#[test]
fn c08_bad_controls_are_errors_and_the_connection_stays() {
    let mut server = Server::recorded(&scratch("c08"), "stdin-min.events.txt");
    let mut client = server.connect();
    for _ in 0..3 {
        client.read();
    }
    client.send(&ClientMessage::Seek { at_ns: -5 });
    assert!(matches!(
        client.read(),
        ServerMessage::Error {
            code: ErrorCode::BadMessage,
            ..
        }
    ));
    client.send_raw(r#"{"t":"Seek"}"#);
    assert!(matches!(
        client.read(),
        ServerMessage::Error {
            code: ErrorCode::BadMessage,
            ..
        }
    ));
    client.send_raw("not json");
    assert!(matches!(
        client.read(),
        ServerMessage::Error {
            code: ErrorCode::BadMessage,
            ..
        }
    ));
    client.send_raw("");
    client.send(&ClientMessage::Seek {
        at_ns: 22_000_000_000,
    });
    assert!(matches!(client.read(), ServerMessage::Reset { at_ns } if at_ns == Ns(22_000_000_000)));
}

#[test]
fn c11_a_second_client_is_told_busy_and_the_first_is_undisturbed() {
    let mut server = Server::recorded(&scratch("c11"), "stdin-min.events.txt");
    let mut first = server.connect();
    for _ in 0..3 {
        first.read();
    }
    let mut second = server.connect();
    assert!(matches!(
        second.read(),
        ServerMessage::Error {
            code: ErrorCode::Busy,
            ..
        }
    ));
    assert!(second.try_read().is_none(), "the busy client is closed");
    first.send(&ClientMessage::Pause);
    assert!(matches!(first.read(), ServerMessage::State { .. }));

    // After the first leaves, a new client gets Hello and a run paused at 0.
    first.send(&ClientMessage::Seek {
        at_ns: 20_000_000_000,
    });
    drop(first);
    let mut third = loop {
        let mut client = server.connect();
        match client.read() {
            ServerMessage::Hello { .. } => break client,
            ServerMessage::Error {
                code: ErrorCode::Busy,
                ..
            } => {
                std::thread::sleep(Duration::from_millis(50));
            }
            other => panic!("{other:?}"),
        }
    };
    assert!(
        matches!(third.read(), ServerMessage::State { playing: false, at_ns, .. } if at_ns == Ns(0))
    );
}

#[test]
fn c13_streaming_the_long_fixture_at_max_takes_under_two_cpu_seconds() {
    let mut server = Server::recorded(&scratch("c13"), "3axis-fast-a.events.txt.gz");
    let mut client = server.connect();
    client.read();
    client.max_and_play();
    client.until_ended();
    let cpu = server.cpu_seconds();
    assert!(
        cpu <= 2.0,
        "{cpu} s of CPU time (process, includes reading the file)"
    );
}
