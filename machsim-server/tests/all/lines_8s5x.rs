//! Spec 8s5x part A criteria 8 to 13 on the server: the program, the `Line` messages and `SeekLine` over the socket.
//! Expected values come from the spec and the fixture's own `L` lines, never from the code under test.

use std::time::Duration;

use machsim_core::stream::{ClientMessage, Control, ErrorCode, ServerMessage, encode_server};
use machsim_core::{ClockRate, FirmwareEvent, Machine, Ns, Run, parse_event_file};

use crate::support::{Client, Server, fixture, run, scratch, stand_in};

const L_LIST: [u32; 20] = [
    7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 23, 24, 27, 28, 29, 30, 35,
];
/// What the stand-in can draw of the spike program: it moves on `G0` and `G1` only.
const STAND_IN_LIST: [u32; 16] = [
    7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 27, 28, 30, 35,
];

fn lines(messages: &[ServerMessage]) -> Vec<(u64, u32)> {
    messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Line { at_ns, line } => Some((at_ns.0, *line)),
            _ => None,
        })
        .collect()
}

/// Reads up to and including the first `Position`.
fn start(client: &mut Client) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    loop {
        let message = client.read();
        let done = matches!(message, ServerMessage::Position { .. });
        out.push(message);
        if done {
            return out;
        }
    }
}

/// Reads up to and including the next `State`.
fn until_state(client: &mut Client) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    loop {
        let message = client.read();
        let done = matches!(message, ServerMessage::State { .. });
        out.push(message);
        if done {
            return out;
        }
    }
}

fn error_code(messages: &[ServerMessage]) -> ErrorCode {
    match messages {
        [ServerMessage::Error { code, .. }] => *code,
        other => panic!("expected one Error, got {other:?}"),
    }
}

fn lines_run() -> Run {
    run("3axis-lines.events.txt.gz")
}

fn near(position: [f64; 3], want: [f64; 3]) -> bool {
    position
        .iter()
        .zip(want)
        .all(|(a, b)| (a - b).abs() <= 0.004 + 1e-9)
}

#[test]
fn c8_hello_program_state_line_zero_then_the_lines_in_order_before_their_positions() {
    let mut server = Server::recorded(&scratch("8s5x-c8"), "3axis-lines.events.txt.gz");
    let mut client = server.connect();
    let ServerMessage::Hello {
        format_version,
        program,
        controls,
        ..
    } = client.read()
    else {
        panic!("Hello first")
    };
    assert_eq!(format_version, 17);
    assert_eq!(program.unwrap().lines, 37);
    assert!(controls.contains(&Control::SeekLine));
    let nc = std::fs::read_to_string(fixture("grblhal-3axis.nc")).unwrap();
    let ServerMessage::Program { first, lines: text } = client.read() else {
        panic!("Program after Hello")
    };
    assert_eq!(first, 1);
    assert_eq!(text, nc.lines().collect::<Vec<_>>());
    assert!(matches!(client.read(), ServerMessage::State { .. }));
    assert!(matches!(
        client.read(),
        ServerMessage::Line {
            at_ns: Ns(0),
            line: 0
        }
    ));
    drop(start(&mut client));

    client.max_and_play();
    let out = client.until_ended();
    let seen = lines(&out);
    assert_eq!(seen.iter().map(|l| l.1).collect::<Vec<_>>(), L_LIST);
    let core = lines_run();
    for (index, (at, line)) in seen.iter().enumerate() {
        assert_eq!(Some((Ns(*at), *line)), core.first_event_of(*line), "{line}");
        let at_line = out
            .iter()
            .position(|m| matches!(m, ServerMessage::Line { line: l, .. } if l == line))
            .unwrap();
        // No Position at or after the start of the line comes before its Line message.
        assert!(
            out[..at_line].iter().all(|m| match m {
                ServerMessage::Position { at_ns, .. } => at_ns.0 < *at,
                _ => true,
            }),
            "line {line} (#{index})"
        );
    }
    for message in &out {
        if let ServerMessage::Position { at_ns, x, y, z } = message {
            let want = core.position_at(*at_ns).unwrap();
            assert!(near([x.0, y.0, z.0], [want[0].0, want[1].0, want[2].0]));
        }
    }
}

/// An event file of `count` program lines and a few steps on lines 1 and `count`.
fn long_program_file(dir: &std::path::Path, count: usize) -> std::path::PathBuf {
    let block: Vec<String> = (1..=count).map(|n| format!("0 G {n} G1 X{n}")).collect();
    let mut text = block.join("\n") + "\n";
    text.push_str("0 L 0\n16000 L 1\n16000 S 1 0\n32000 L 2\n32000 S 1 0\n");
    let path = dir.join("long.events.txt");
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn c9_a_program_of_1200_lines_arrives_in_three_messages() {
    let dir = scratch("8s5x-c9");
    let path = long_program_file(&dir, 1200);
    let mut server = Server::start(&dir, &["--events", path.to_str().unwrap()]);
    let mut client = server.connect();
    let ServerMessage::Hello { program, .. } = client.read() else {
        panic!()
    };
    assert_eq!(program.unwrap().lines, 1200);
    let mut joined = Vec::new();
    let mut shape = Vec::new();
    for _ in 0..3 {
        let ServerMessage::Program { first, lines } = client.read() else {
            panic!("three Program messages")
        };
        shape.push((first, lines.len()));
        joined.extend(lines);
    }
    assert_eq!(shape, [(1, 500), (501, 500), (1001, 200)]);
    let expected: Vec<String> = (1..=1200).map(|n| format!("G1 X{n}")).collect();
    assert_eq!(joined, expected);
    assert!(matches!(client.read(), ServerMessage::State { .. }));
}

#[test]
fn c10_seek_line_resets_to_the_line_and_errors_leave_the_run_alone() {
    let core = lines_run();
    let mut server = Server::recorded(&scratch("8s5x-c10"), "3axis-lines.events.txt.gz");
    let mut client = server.connect();
    drop(client.read());
    drop(client.read());
    drop(start(&mut client));

    client.send(&ClientMessage::SeekLine { line: 22 });
    let out = until_state(&mut client);
    let (at, _) = core.first_event_of(22).unwrap();
    assert!(matches!(out[0], ServerMessage::Reset { at_ns } if at_ns == at));
    let last = positions_of(&out).pop().unwrap();
    assert_eq!(last.0, at.0);
    assert!(near(last.1, [2.0, 2.0, 5.0]), "{last:?}");
    assert_eq!(lines(&out), vec![(at.0, 22)]);
    let n = out.len();
    assert!(
        matches!(out[n - 2], ServerMessage::Line { line: 22, .. }),
        "Line 22 last before State"
    );

    // Line 8 makes no step: the next line that moves, 10.
    client.send(&ClientMessage::SeekLine { line: 8 });
    let out = until_state(&mut client);
    assert_eq!(
        lines(&out),
        vec![(core.first_event_of(10).unwrap().0.0, 10)]
    );

    for (line, code) in [
        (36, ErrorCode::NoMotion),
        (0, ErrorCode::NoMotion),
        (99_999_999, ErrorCode::BadMessage),
        (-5, ErrorCode::BadMessage),
    ] {
        client.send(&ClientMessage::SeekLine { line });
        assert_eq!(error_code(&[client.read()]), code, "{line}");
    }
    client.send_raw(r#"{"t":"SeekLine"}"#);
    assert_eq!(error_code(&[client.read()]), ErrorCode::BadMessage);
    // The run is not disturbed: a plain seek into line 24 (between the first L 24 and L 27) is followed by Line 24.
    let (from, _) = core.first_event_of(24).unwrap();
    let (to, _) = core.first_event_of(27).unwrap();
    let middle = u64::midpoint(from.0, to.0);
    client.send(&ClientMessage::Seek {
        at_ns: i64::try_from(middle).unwrap(),
    });
    let out = until_state(&mut client);
    assert_eq!(lines(&out), vec![(middle, 24)]);
}

fn positions_of(messages: &[ServerMessage]) -> Vec<(u64, [f64; 3])> {
    crate::support::positions(messages)
}

#[test]
fn c11_pause_stops_the_line_messages_and_a_replay_is_byte_identical() {
    let core = lines_run();
    let mut server = Server::recorded(&scratch("8s5x-c11"), "3axis-lines.events.txt.gz");
    let mut client = server.connect();
    drop(client.read());
    drop(client.read());
    drop(start(&mut client));
    client.max_and_play();
    let first: Vec<String> = client.until_ended().iter().map(encode_server).collect();

    client.send(&ClientMessage::Seek { at_ns: 0 });
    drop(until_state(&mut client));
    client.max_and_play();
    let second: Vec<String> = client.until_ended().iter().map(encode_server).collect();
    assert_eq!(first, second, "a replay from 0 is byte-identical");

    // Pause in the middle of line 29: no Line follows until Play.
    let (from, _) = core.first_event_of(29).unwrap();
    let (to, _) = core.first_event_of(30).unwrap();
    client.send(&ClientMessage::Seek {
        at_ns: i64::try_from(u64::midpoint(from.0, to.0)).unwrap(),
    });
    drop(until_state(&mut client));
    client.send(&ClientMessage::Pause);
    drop(client.read());
    assert!(client.read_within(Duration::from_millis(400)).is_none());
    client.send(&ClientMessage::Play);
    let rest = client.until_ended();
    assert_eq!(
        lines(&rest).iter().map(|l| l.1).collect::<Vec<_>>(),
        [30, 35]
    );
}

/// The fixture's text with `drop` lines removed, written as an event file.
fn rewritten(dir: &std::path::Path, keep: impl Fn(&str) -> bool) -> std::path::PathBuf {
    let text = {
        let mut text = String::new();
        std::io::Read::read_to_string(
            &mut flate2::read::GzDecoder::new(
                std::fs::File::open(fixture("3axis-lines.events.txt.gz")).unwrap(),
            ),
            &mut text,
        )
        .unwrap();
        text
    };
    let kept: Vec<&str> = text.lines().filter(|line| keep(line)).collect();
    let kept = kept.join("\n") + "\n";
    let path = dir.join("rewritten.events.txt");
    std::fs::write(&path, kept).unwrap();
    path
}

#[test]
fn c12_l_lines_without_a_program_block_and_a_file_without_any_l() {
    let dir = scratch("8s5x-c12a");
    let path = rewritten(&dir, |line| line.split_whitespace().nth(1) != Some("G"));
    let mut server = Server::start(&dir, &["--events", path.to_str().unwrap()]);
    let mut client = server.connect();
    let ServerMessage::Hello {
        program, controls, ..
    } = client.read()
    else {
        panic!()
    };
    assert!(program.is_none());
    assert!(controls.contains(&Control::SeekLine));
    let out = start(&mut client);
    assert!(
        out.iter()
            .all(|m| !matches!(m, ServerMessage::Program { .. }))
    );
    client.max_and_play();
    let seen = lines(&client.until_ended());
    assert_eq!(seen.iter().map(|l| l.1).collect::<Vec<_>>(), L_LIST);
    drop(server);

    let dir = scratch("8s5x-c12b");
    let path = rewritten(&dir, |line| {
        !matches!(line.split_whitespace().nth(1), Some("G" | "L"))
    });
    let mut server = Server::start(&dir, &["--events", path.to_str().unwrap()]);
    let mut client = server.connect();
    let ServerMessage::Hello {
        program, controls, ..
    } = client.read()
    else {
        panic!()
    };
    assert!(program.is_none() && !controls.contains(&Control::SeekLine));
    drop(start(&mut client));
    client.send(&ClientMessage::SeekLine { line: 22 });
    assert_eq!(error_code(&[client.read()]), ErrorCode::Unsupported);
    client.max_and_play();
    let out = client.until_ended();
    assert!(lines(&out).is_empty());
    let want = run("3axis-fast-a.events.txt.gz");
    let last = positions_of(&out).pop().unwrap();
    let end = want.final_state().unwrap().position();
    assert!(near(last.1, [end[0].0, end[1].0, end[2].0]));
}

#[test]
fn c13_a_live_run_sends_the_program_and_the_lines_as_they_arrive() {
    let mut server = Server::live(&scratch("8s5x-c13"), "grblhal-3axis.nc", &stand_in());
    let mut client = server.connect();
    let ServerMessage::Hello {
        program, controls, ..
    } = client.read()
    else {
        panic!()
    };
    assert_eq!(program.unwrap().lines, 37);
    assert!(
        !controls.contains(&Control::SeekLine),
        "no SeekLine in a live run"
    );
    let ServerMessage::Program { first, lines: text } = client.read() else {
        panic!("Program after Hello")
    };
    assert_eq!((first, text.len()), (1, 37));
    client.send(&ClientMessage::Start);
    client.send(&ClientMessage::SeekLine { line: 7 });
    let out = client.until_ended();
    let seen: Vec<u32> = lines(&out).iter().map(|l| l.1).collect();
    // The stand-in replays the program it can draw; the first line comes with the first step.
    assert_eq!(seen, [&[0][..], &STAND_IN_LIST[..]].concat());
    assert!(out.iter().any(|m| matches!(
        m,
        ServerMessage::Error {
            code: ErrorCode::Unsupported,
            ..
        }
    )));
}

#[test]
fn c13_a_late_live_client_gets_reset_the_path_so_far_and_one_line_for_it() {
    let mut server = Server::live(&scratch("8s5x-c13-late"), "grblhal-3axis.nc", &stand_in());
    server.start_run();
    std::thread::sleep(Duration::from_secs(1));
    let end = std::time::Instant::now() + Duration::from_secs(60);
    let (mut client, mut seen) = loop {
        assert!(std::time::Instant::now() < end, "the run never had events");
        let mut client = server.connect();
        if matches!(client.read(), ServerMessage::Hello { .. })
            && matches!(client.read(), ServerMessage::Program { .. })
            && matches!(client.read(), ServerMessage::Reset { .. })
        {
            let mut first = Vec::new();
            // The path so far, then the one Line for it.
            loop {
                let message = client.read();
                let is_line = matches!(message, ServerMessage::Line { .. });
                first.push(message);
                if is_line || matches!(first.last(), Some(ServerMessage::Ended { .. })) {
                    break;
                }
            }
            break (client, first);
        }
        drop(client);
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(
        seen.iter()
            .any(|m| matches!(m, ServerMessage::Position { .. })),
        "the path so far comes before the Line"
    );
    seen.extend(client.until_ended());
    let numbers: Vec<u32> = lines(&seen).iter().map(|l| l.1).collect();
    // One Line for the history, then the live ones: a suffix of the list, in order.
    let from = STAND_IN_LIST
        .iter()
        .position(|n| *n == numbers[0])
        .unwrap_or(0);
    assert_eq!(
        numbers[1..],
        STAND_IN_LIST[from.min(STAND_IN_LIST.len())..][..numbers.len() - 1].to_vec()[..],
        "{numbers:?}"
    );
}

#[test]
fn c10_the_events_of_the_fixture_have_a_moving_line_for_every_seek() {
    // Guards the test data: the core's own table of line starts.
    let core = lines_run();
    let file = parse_event_file(
        &{
            let mut text = String::new();
            std::io::Read::read_to_string(
                &mut flate2::read::GzDecoder::new(
                    std::fs::File::open(fixture("3axis-lines.events.txt.gz")).unwrap(),
                ),
                &mut text,
            )
            .unwrap();
            text
        },
        ClockRate::GRBLHAL_SIM,
    )
    .unwrap();
    let again = Run::new(Machine::generic_3axis(), file.events.clone()).unwrap();
    assert_eq!(core.first_event_of(22), again.first_event_of(22));
    assert!(
        file.events
            .iter()
            .any(|e| matches!(e, FirmwareEvent::Line { line: 35, .. }))
    );
}
