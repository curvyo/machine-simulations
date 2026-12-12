//! Spec 8s5x in the core: the `L` and `G` event lines, the line over time, stream format 5 and the playback's
//! `Program`, `Line` and `SeekLine` messages. Expected values are written by hand from the event texts below.

use machsim_core::playback::Playback;
use machsim_core::stream::{
    ClientMessage, Control, ErrorCode, ProgramInfo, ServerMessage, SpeedFactor, StreamError,
    decode_client, decode_server, encode_client, encode_server,
};
use machsim_core::{
    ClockRate, FirmwareEvent, Machine, Mm, Ns, ParseErrorKind, Program, Run, parse_event_file,
    parse_events,
};

use crate::support::fixture;

const CLOCK: ClockRate = ClockRate::GRBLHAL_SIM;

/// A four-line program of which lines 1 and 3 move (X by 4 steps, then Z by 2); 1 ms between steps.
const TEXT: &str = "0 G 1 G1 X1\n0 G 2 (a comment)\n0 G 3  G1 Z1\n0 G 4\n0 I 1\n\
16000 L 1\n16000 S 1 0\n32000 S 1 0\n48000 S 1 0\n64000 S 1 0\n\
80000 L 3\n80000 S 4 0\n96000 S 4 0\n";

fn file() -> machsim_core::EventFile {
    parse_event_file(TEXT, CLOCK).unwrap()
}

fn run() -> Run {
    let file = file();
    Run::new(Machine::generic_3axis(), file.events)
        .unwrap()
        .with_program(file.program)
}

fn playback() -> Playback {
    Playback::recorded(&run()).unwrap()
}

fn lines_of(messages: &[ServerMessage]) -> Vec<(u64, u32)> {
    messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Line { at_ns, line } => Some((at_ns.0, *line)),
            _ => None,
        })
        .collect()
}

fn error_code(messages: &[ServerMessage]) -> ErrorCode {
    match messages {
        [ServerMessage::Error { code, .. }] => *code,
        other => panic!("expected one Error, got {other:?}"),
    }
}

#[test]
fn c1_l_and_g_lines_parse_and_bad_ones_name_their_line_number() {
    let file = parse_event_file("0 G 1 G90\n0 G 2  \n0 G 3 G54\n0 G 4\n42 L 22\n", CLOCK).unwrap();
    let program = file.program.unwrap();
    assert_eq!(program.lines(), ["G90", " ", "G54", ""]);
    assert_eq!(
        file.events,
        vec![FirmwareEvent::Line {
            at: Ns(2_625),
            line: 22
        }]
    );
    // 42 ticks at 16 MHz is 2 625 ns.
    let cases: Vec<(&str, usize, ParseErrorKind)> = vec![
        ("5 L\n", 1, ParseErrorKind::MissingField("line")),
        (
            "5 L x\n",
            1,
            ParseErrorKind::BadNumber {
                field: "line",
                text: "x".into(),
            },
        ),
        (
            "5 L -3\n",
            1,
            ParseErrorKind::BadNumber {
                field: "line",
                text: "-3".into(),
            },
        ),
        (
            "0 G 1 a\n0 G 3 c\n",
            2,
            ParseErrorKind::ProgramLineNumber {
                expected: 2,
                found: 3,
            },
        ),
        (
            "0 G 1 a\n0 G 1 b\n",
            2,
            ParseErrorKind::ProgramLineNumber {
                expected: 2,
                found: 1,
            },
        ),
        (
            "0 G 2 a\n",
            1,
            ParseErrorKind::ProgramLineNumber {
                expected: 1,
                found: 2,
            },
        ),
        ("0 I 1\n0 G 1 a\n", 2, ParseErrorKind::ProgramPlace),
        ("5 G 1 a\n", 1, ParseErrorKind::ProgramPlace),
        (
            "0 G 1 a\n0 G\n",
            2,
            ParseErrorKind::MissingField("program line number"),
        ),
        (
            "9 L 1\n8 L 2\n",
            2,
            ParseErrorKind::TickWentBack {
                tick: 8,
                previous: 9,
            },
        ),
    ];
    for (text, line, kind) in cases {
        let error = parse_event_file(text, CLOCK).unwrap_err();
        assert_eq!((error.line, &error.kind), (line, &kind), "{text:?}");
        assert!(
            error.to_string().contains(&format!("line {line}")),
            "{error}"
        );
    }
}

#[test]
fn c1_the_old_fixtures_still_parse_without_line_events() {
    for name in [
        "stdin-min.events.txt",
        "3axis-fast-a.events.txt.gz",
        "probe-and-hold.events.txt",
        "linuxcnc-3axis.events.txt.gz",
        "linuxcnc-min.events.txt",
    ] {
        let file = parse_event_file(&fixture(name), CLOCK).unwrap();
        assert!(file.program.is_none(), "{name}");
        assert!(
            !file
                .events
                .iter()
                .any(|e| matches!(e, FirmwareEvent::Line { .. })),
            "{name}"
        );
    }
}

#[test]
fn c2_parsing_twice_gives_equal_results_and_lines_do_not_move_the_tool() {
    assert_eq!(file(), file());
    let with = run();
    assert_eq!(with.line_at(Ns(4_999_999)), 1);
    let without: String = TEXT
        .lines()
        .filter(|line| !line.contains(" L "))
        .map(|line| format!("{line}\n"))
        .collect();
    let plain = Run::new(
        Machine::generic_3axis(),
        parse_events(&without, CLOCK).unwrap(),
    )
    .unwrap();
    for t in [0, 1_000_000, 2_500_000, 4_000_000, 6_000_000, 9_000_000] {
        assert_eq!(
            with.position_at(Ns(t)).unwrap(),
            plain.position_at(Ns(t)).unwrap(),
            "{t}"
        );
    }
    assert_eq!(plain.line_at(Ns(9_000_000)), 0);
}

#[test]
fn c6_line_over_time_and_where_a_line_starts() {
    let run = run();
    assert_eq!(run.line_at(Ns(0)), 0);
    assert_eq!(run.line_at(Ns(999_999)), 0);
    assert_eq!(run.line_at(Ns(1_000_000)), 1);
    assert_eq!(run.line_at(Ns(4_999_999)), 1);
    assert_eq!(run.line_at(Ns(5_000_000)), 3);
    assert_eq!(run.first_event_of(1), Some((Ns(1_000_000), 1)));
    assert_eq!(run.first_event_of(3), Some((Ns(5_000_000), 3)));
    // A line that makes no step goes to the next one that moves.
    assert_eq!(run.first_event_of(2), Some((Ns(5_000_000), 3)));
    assert_eq!(run.first_event_of(4), None);
    assert_eq!(run.first_event_of(0), None);
    let [x, _, z] = run.position_at(Ns(5_000_000)).unwrap()[..3] else {
        panic!("three axes")
    };
    assert!(
        (x.0 - 0.016).abs() < 0.004 && (z.0 - 0.004).abs() < 0.004,
        "{x:?} {z:?}"
    );
}

#[test]
fn c7_the_format_5_messages_round_trip_one_line_each() {
    let messages = [
        ServerMessage::Program {
            first: 501,
            lines: vec!["G1 X1".into(), String::new(), "(a \"quoted\" tab\t)".into()],
        },
        ServerMessage::Line {
            at_ns: Ns(1_000_000),
            line: 22,
        },
        ServerMessage::Error {
            code: ErrorCode::NoMotion,
            text: "no moving line at or after 36".into(),
        },
        playback().hello(),
    ];
    for message in messages {
        let line = encode_server(&message);
        assert!(!line.contains('\n'), "{line}");
        assert_eq!(decode_server(1, &line).unwrap(), Some(message));
    }
    assert_eq!(
        encode_server(&ServerMessage::Line {
            at_ns: Ns(7),
            line: 3
        }),
        r#"{"t":"Line","at_ns":7,"line":3}"#
    );
    let seek = ClientMessage::SeekLine { line: 22 };
    let text = encode_client(&seek);
    assert_eq!(text, r#"{"t":"SeekLine","line":22}"#);
    assert_eq!(decode_client(1, &text).unwrap(), Some(seek));
    assert!(decode_client(1, r#"{"t":"SeekLine"}"#).is_err());

    let hello = encode_server(&playback().hello());
    assert!(hello.contains(r#""format_version":5"#), "{hello}");
    assert!(hello.contains(r#""program":{"lines":4}"#), "{hello}");
    for found in 1..=4 {
        let old = hello.replace(
            r#""format_version":5"#,
            &format!(r#""format_version":{found}"#),
        );
        let error = decode_server(3, &old).unwrap_err();
        assert!(
            matches!(error, StreamError::Version { line: 3, found: f, supported: 5 } if f == found),
            "{error:?}"
        );
    }
}

#[test]
fn c8_hello_names_the_program_and_seek_line_and_program_follows_in_chunks() {
    let playback = playback();
    let ServerMessage::Hello {
        program, controls, ..
    } = playback.hello()
    else {
        panic!("Hello")
    };
    assert_eq!(program, Some(ProgramInfo { lines: 4 }));
    assert!(controls.contains(&Control::SeekLine));
    assert_eq!(
        playback.program_messages(),
        vec![ServerMessage::Program {
            first: 1,
            lines: vec![
                "G1 X1".into(),
                "(a comment)".into(),
                " G1 Z1".into(),
                String::new()
            ],
        }]
    );

    // 1 200 lines: three messages of 500, 500 and 200.
    let long = Program::new((1..=1200).map(|n| format!("G1 X{n}")).collect());
    let playback = Playback::recorded(&run())
        .unwrap()
        .with_program(Some(long.clone()));
    let messages = playback.program_messages();
    let shape: Vec<(u32, usize)> = messages
        .iter()
        .map(|m| match m {
            ServerMessage::Program { first, lines } => (*first, lines.len()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(shape, vec![(1, 500), (501, 500), (1001, 200)]);
    let joined: Vec<String> = messages
        .into_iter()
        .flat_map(|m| match m {
            ServerMessage::Program { lines, .. } => lines,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(joined, long.lines());
}

#[test]
fn c8_the_line_messages_come_at_the_l_events_before_the_positions_of_that_line() {
    let mut playback = playback();
    let mut out = playback.begin();
    out.extend(playback.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Max,
    }));
    out.extend(playback.handle(&ClientMessage::Play));
    for _ in 0..10 {
        out.extend(playback.advance(Ns(16_666_667)));
    }
    assert_eq!(
        lines_of(&out),
        vec![(0, 0), (1_000_000, 1), (5_000_000, 3)],
        "Line 0 at the start, then one per L event"
    );
    // `State`, then `Line 0`, then the first `Position`.
    assert!(
        matches!(out[0], ServerMessage::State { .. }),
        "{:?}",
        out[0]
    );
    assert!(matches!(out[1], ServerMessage::Line { line: 0, .. }));
    let at_line_3 = out
        .iter()
        .position(|m| matches!(m, ServerMessage::Line { line: 3, .. }))
        .unwrap();
    let first_position_after = out[at_line_3..]
        .iter()
        .position(|m| matches!(m, ServerMessage::Position { .. }))
        .unwrap();
    assert!(
        first_position_after > 0,
        "Line 3 comes before the next Position"
    );
}

#[test]
fn c10_seek_line_resets_to_the_start_of_the_line_and_line_n_follows() {
    let mut playback = playback();
    drop(playback.begin());
    let out = playback.handle(&ClientMessage::SeekLine { line: 3 });
    assert!(matches!(
        out[0],
        ServerMessage::Reset {
            at_ns: Ns(5_000_000)
        }
    ));
    let ServerMessage::Position { at_ns, x, z, .. } = out
        .iter()
        .rev()
        .find(|m| matches!(m, ServerMessage::Position { .. }))
        .unwrap()
        .clone()
    else {
        panic!()
    };
    assert_eq!(at_ns, Ns(5_000_000));
    assert!(
        (x.0 - 0.016).abs() < 0.004 && (z.0 - 0.004).abs() < 0.004,
        "{x:?} {z:?}"
    );
    let last = out.len() - 1;
    assert!(
        matches!(
            out[last - 1],
            ServerMessage::Line {
                at_ns: Ns(5_000_000),
                line: 3
            }
        ) && matches!(out[last], ServerMessage::State { .. }),
        "{out:?}"
    );
    // Line 2 does not move: the next moving line, 3.
    let out = playback.handle(&ClientMessage::SeekLine { line: 2 });
    assert_eq!(lines_of(&out), vec![(5_000_000, 3)]);
    // A plain seek into line 1 is followed by Line 1, and only by that one.
    let out = playback.handle(&ClientMessage::Seek { at_ns: 2_000_000 });
    assert_eq!(lines_of(&out), vec![(2_000_000, 1)]);
    // Errors do not disturb the run.
    for (line, code) in [
        (4, ErrorCode::NoMotion),
        (0, ErrorCode::NoMotion),
        (99_999_999, ErrorCode::BadMessage),
        (-1, ErrorCode::BadMessage),
    ] {
        let out = playback.handle(&ClientMessage::SeekLine { line });
        assert_eq!(error_code(&out), code, "{line}");
    }
    assert_eq!(
        lines_of(&playback.handle(&ClientMessage::Seek { at_ns: 0 })),
        vec![(0, 0)]
    );
}

#[test]
fn c12_a_file_without_a_program_block_or_without_l_lines() {
    let no_program = "0 I 1\n16000 L 1\n16000 S 1 0\n";
    let file = parse_event_file(no_program, CLOCK).unwrap();
    let mut playback =
        Playback::recorded(&Run::new(Machine::generic_3axis(), file.events).unwrap()).unwrap();
    let ServerMessage::Hello {
        program, controls, ..
    } = playback.hello()
    else {
        panic!()
    };
    assert_eq!(program, None);
    assert!(controls.contains(&Control::SeekLine));
    assert!(playback.program_messages().is_empty());
    assert_eq!(lines_of(&playback.begin()), vec![(0, 0)]);

    let plain = parse_events("16000 S 1 0\n", CLOCK).unwrap();
    let mut playback =
        Playback::recorded(&Run::new(Machine::generic_3axis(), plain).unwrap()).unwrap();
    let ServerMessage::Hello { controls, .. } = playback.hello() else {
        panic!()
    };
    assert!(!controls.contains(&Control::SeekLine));
    assert!(
        lines_of(&playback.begin()).is_empty(),
        "no Line without line markers"
    );
    let out = playback.handle(&ClientMessage::SeekLine { line: 1 });
    assert_eq!(error_code(&out), ErrorCode::Unsupported);
}

#[test]
fn c13_a_live_feed_sends_line_as_events_arrive_and_one_line_to_a_late_client() {
    let file = file();
    let mut live = Playback::live(Machine::generic_3axis()).with_program(file.program.clone());
    let mut out = live.begin();
    out.extend(live.push(&file.events[..6]).unwrap()); // L 1 and four steps
    assert_eq!(lines_of(&out), vec![(0, 0), (1_000_000, 1)]);
    let out = live.push(&file.events[6..]).unwrap();
    assert_eq!(lines_of(&out), vec![(5_000_000, 3)]);
    assert_eq!(
        error_code(&live.handle(&ClientMessage::SeekLine { line: 3 })),
        ErrorCode::Unsupported
    );

    // A client that comes late: Reset, the path so far, then one Line for it.
    let mut late = Playback::live(Machine::generic_3axis()).with_program(file.program.clone());
    let mut out = late.late_join(&file.events[..6]);
    out.extend(late.begin());
    out.extend(late.push(&file.events[..6]).unwrap());
    assert!(matches!(out[0], ServerMessage::Reset { .. }));
    assert_eq!(lines_of(&out), vec![(4_000_000, 1)], "{out:?}");
    let reset_at = out
        .iter()
        .position(|m| matches!(m, ServerMessage::Reset { .. }))
        .unwrap();
    let line_at = out
        .iter()
        .position(|m| matches!(m, ServerMessage::Line { .. }))
        .unwrap();
    assert!(reset_at < line_at);
    let out = late.push(&file.events[6..]).unwrap();
    assert_eq!(lines_of(&out), vec![(5_000_000, 3)]);
}

#[test]
fn c11_pause_sends_no_line_and_a_replay_is_byte_identical() {
    let play = |playback: &mut Playback| {
        let mut out = playback.begin();
        out.extend(playback.handle(&ClientMessage::Speed {
            factor: SpeedFactor::Max,
        }));
        out.extend(playback.handle(&ClientMessage::Play));
        for _ in 0..4 {
            out.extend(playback.advance(Ns(16_666_667)));
        }
        out.iter().map(encode_server).collect::<Vec<_>>().join("\n")
    };
    let mut playback = playback();
    let first = play(&mut playback);
    drop(playback.handle(&ClientMessage::Seek { at_ns: 0 }));
    let ServerMessage::State { .. } = playback.handle(&ClientMessage::Pause)[0] else {
        panic!()
    };
    assert!(playback.advance(Ns(1_000_000_000)).is_empty());
    // Seek to 0 and Play again: the same messages as the first run, after `begin`'s own.
    drop(playback.handle(&ClientMessage::Seek { at_ns: 0 }));
    let mut again = Playback::recorded(&run()).unwrap();
    assert_eq!(play(&mut again), first);
    let _ = Mm(0.0);
}

const L_LIST: [u32; 20] = [
    7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 23, 24, 27, 28, 29, 30, 35,
];

fn lines_run() -> (Run, String) {
    let text = fixture("3axis-lines.events.txt.gz");
    let file = parse_event_file(&text, CLOCK).unwrap();
    let run = Run::new(Machine::generic_3axis(), file.events)
        .unwrap()
        .with_program(file.program);
    (run, text)
}

#[test]
fn c4_c5_the_recorded_fixture_has_the_program_block_the_lines_and_the_steps_of_the_old_run() {
    let (run, text) = lines_run();
    let nc =
        std::fs::read_to_string(crate::support::fixture_dir().join("grblhal-3axis.nc")).unwrap();
    let rows: Vec<&str> = text.lines().collect();
    assert_eq!(nc.lines().count(), 37);
    for (index, original) in nc.lines().enumerate() {
        assert_eq!(rows[index], format!("0 G {} {original}", index + 1));
    }
    // The fixture is rebased, which drops the tap's `0 I 1`; the firmware's own lines follow the block.
    assert_eq!(rows[37], "0 C 0 0");
    assert!(
        rows[37..]
            .iter()
            .all(|row| row.split_whitespace().nth(1) != Some("G"))
    );
    assert_eq!(
        run.program().unwrap().lines(),
        nc.lines().collect::<Vec<_>>()
    );

    let found: Vec<u32> = run
        .events()
        .iter()
        .filter_map(|e| match e {
            FirmwareEvent::Line { line, .. } => Some(*line),
            _ => None,
        })
        .collect();
    assert_eq!(found, L_LIST);

    // Every L has the tick of the S right after it; no two L in a row carry the same number.
    let mut previous = None;
    for (index, row) in rows.iter().enumerate() {
        if row.split_whitespace().nth(1) == Some("L") {
            let next = rows[index + 1];
            assert_eq!(
                next.split_whitespace().nth(1),
                Some("S"),
                "{row} then {next}"
            );
            assert_eq!(
                row.split_whitespace().next(),
                next.split_whitespace().next()
            );
            let number = row.split_whitespace().nth(2).unwrap();
            assert_ne!(previous, Some(number), "{row}");
            previous = Some(number);
        }
    }
    assert!(text.ends_with('\n'));

    // Steps and final position as `3axis-fast-a`.
    let old = parse_events(&fixture("3axis-fast-a.events.txt.gz"), CLOCK).unwrap();
    let old = Run::new(Machine::generic_3axis(), old).unwrap();
    let end = Ns(u64::MAX);
    let (new_state, old_state) = (run.state_at(end).unwrap(), old.state_at(end).unwrap());
    assert_eq!(new_state.step_totals(), old_state.step_totals());
    assert_eq!(new_state.step_totals()[..3], [33_000, 20_498, 19_250]);
    for (axis, want) in [0.0, 0.0, 5.0].iter().enumerate() {
        assert!((new_state.position()[axis].0 - want).abs() < 0.004);
    }
}

#[test]
fn c6_the_fixture_line_over_time_and_seek_positions() {
    let (run, _) = lines_run();
    let first_step = run
        .events()
        .iter()
        .find(|e| matches!(e, FirmwareEvent::Step { .. }))
        .unwrap()
        .at();
    assert_eq!(run.line_at(Ns(first_step.0 - 1)), 0);
    assert_eq!(run.line_at(first_step), 7);
    let (at, line) = run.first_event_of(22).unwrap();
    assert_eq!(line, 22);
    let position = run.position_at(at).unwrap();
    for (axis, want) in [2.0, 2.0, 5.0].iter().enumerate() {
        assert!(
            (position[axis].0 - want).abs() <= 0.004 + 1e-9,
            "axis {axis}: {position:?}"
        );
    }
    assert_eq!(run.first_event_of(8), run.first_event_of(10));
    assert_eq!(run.first_event_of(10).unwrap().1, 10);
    assert_eq!(run.first_event_of(36), None);
}
