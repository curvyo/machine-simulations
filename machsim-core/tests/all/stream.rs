//! Spec b9zd criteria 1 and 2: the stream's messages, their one-line JSON encoding and the decode errors.

use machsim_core::stream::{
    AxisTravel, ClientMessage, Control, ErrorCode, MachineInfo, ServerMessage, Source, SpeedFactor,
    StreamError, decode_client, decode_server, encode_client, encode_server,
};
use machsim_core::{Axis, Mm, Ns, Rpm, ToolNumber};

fn every_server_message() -> Vec<ServerMessage> {
    vec![
        ServerMessage::Hello {
            format_version: 1,
            source: Source::Recorded,
            machine: MachineInfo {
                name: "generic-3axis".to_owned(),
                axes: vec![
                    AxisTravel {
                        min: Mm(0.0),
                        max: Mm(300.0),
                    },
                    AxisTravel {
                        min: Mm(-100.0),
                        max: Mm(0.1),
                    },
                ],
            },
            duration_ns: Some(Ns(16_869_819_941)),
            controls: vec![Control::Play, Control::Pause, Control::Speed, Control::Seek],
        },
        ServerMessage::Hello {
            format_version: 1,
            source: Source::Live,
            machine: MachineInfo {
                name: "m".to_owned(),
                axes: Vec::new(),
            },
            duration_ns: None,
            controls: Vec::new(),
        },
        ServerMessage::Position {
            at_ns: Ns(10_000_000),
            x: Mm(0.1 + 0.2),
            y: Mm(-5.004),
            z: Mm(1.0 / 3.0),
        },
        ServerMessage::Reset { at_ns: Ns(42) },
        ServerMessage::Spindle {
            at_ns: Ns(1),
            on: true,
            ccw: true,
            rpm: Rpm(12_000),
        },
        ServerMessage::Coolant {
            at_ns: Ns(2),
            flood: true,
            mist: false,
        },
        ServerMessage::Tool {
            at_ns: Ns(3),
            tool: ToolNumber(2),
        },
        ServerMessage::OutOfTravel {
            at_ns: Ns(4),
            axis: Axis(1),
            position: Mm(200.004),
        },
        ServerMessage::State {
            playing: true,
            speed: SpeedFactor::Factor(0.1),
            at_ns: Ns(0),
        },
        ServerMessage::State {
            playing: false,
            speed: SpeedFactor::Max,
            at_ns: Ns(9),
        },
        ServerMessage::Ended { at_ns: Ns(99) },
        ServerMessage::Error {
            code: ErrorCode::Busy,
            text: "line one\nline \"two\"".to_owned(),
        },
        ServerMessage::Error {
            code: ErrorCode::Unsupported,
            text: String::new(),
        },
        ServerMessage::Error {
            code: ErrorCode::BadMessage,
            text: "x".to_owned(),
        },
        ServerMessage::Error {
            code: ErrorCode::Failed,
            text: "firmware exited".to_owned(),
        },
    ]
}

#[test]
fn c01_every_server_message_round_trips_on_one_line() {
    for message in every_server_message() {
        let line = encode_server(&message);
        assert!(!line.contains('\n') && !line.contains('\r'), "{line}");
        assert_eq!(decode_server(1, &line).unwrap(), Some(message), "{line}");
    }
}

#[test]
fn c01_every_client_message_round_trips_on_one_line() {
    let messages = [
        ClientMessage::Play,
        ClientMessage::Pause,
        ClientMessage::Speed {
            factor: SpeedFactor::Factor(2.5),
        },
        ClientMessage::Speed {
            factor: SpeedFactor::Max,
        },
        ClientMessage::Seek {
            at_ns: 1_500_000_000,
        },
        ClientMessage::Seek { at_ns: -1 },
    ];
    for message in messages {
        let line = encode_client(&message);
        assert!(!line.contains('\n'), "{line}");
        assert_eq!(decode_client(1, &line).unwrap(), Some(message), "{line}");
    }
}

#[test]
fn c01_the_wire_form_is_the_documented_one() {
    assert_eq!(
        encode_server(&ServerMessage::Position {
            at_ns: Ns(10),
            x: Mm(1.5),
            y: Mm(0.0),
            z: Mm(-5.0)
        }),
        r#"{"t":"Position","at_ns":10,"x":1.5,"y":0.0,"z":-5.0}"#
    );
    assert_eq!(
        encode_client(&ClientMessage::Speed {
            factor: SpeedFactor::Max
        }),
        r#"{"t":"Speed","factor":"max"}"#
    );
    assert_eq!(encode_client(&ClientMessage::Play), r#"{"t":"Play"}"#);
}

#[test]
fn c02_bad_lines_are_errors_that_name_the_line() {
    for (text, why) in [
        ("not json", "not JSON"),
        (r#"{"t":"Nope"}"#, "unknown type"),
        (r#"{"x":1}"#, "no type"),
        (
            r#"{"t":"Position","at_ns":1,"x":0.0,"z":0.0}"#,
            "missing field y",
        ),
        (
            r#"{"t":"Position","at_ns":-1,"x":0,"y":0,"z":0}"#,
            "negative time",
        ),
        (
            r#"{"t":"State","playing":true,"speed":"fast","at_ns":0}"#,
            "bad speed",
        ),
    ] {
        match decode_server(7, text) {
            Err(StreamError::Line { line: 7, .. }) => {}
            other => panic!("{why}: {other:?}"),
        }
        assert!(
            decode_server(7, text)
                .unwrap_err()
                .to_string()
                .contains('7')
        );
    }
    assert!(matches!(
        decode_client(3, r#"{"t":"Seek"}"#),
        Err(StreamError::Line { line: 3, .. })
    ));
    assert!(matches!(
        decode_client(3, r#"{"t":"Speed","factor":"warp"}"#),
        Err(StreamError::Line { line: 3, .. })
    ));
}

#[test]
fn c02_a_hello_of_another_format_names_both_versions() {
    let hello = r#"{"t":"Hello","format_version":2,"source":"live","machine":{"name":"m","axes":[]},"controls":[]}"#;
    let error = decode_server(4, hello).unwrap_err();
    assert_eq!(
        error,
        StreamError::Version {
            line: 4,
            found: 2,
            supported: 1
        }
    );
    let text = error.to_string();
    assert!(
        text.contains('4') && text.contains('2') && text.contains('1'),
        "{text}"
    );
}

#[test]
fn c02_blank_lines_are_ignored_and_never_panic() {
    assert_eq!(decode_server(1, "").unwrap(), None);
    assert_eq!(decode_server(2, "   \t").unwrap(), None);
    assert_eq!(decode_client(1, "\r").unwrap(), None);
    for text in ["{", "}", "[]", "null", "\"", "{\"t\":1}", "\u{0}"] {
        assert!(decode_server(1, text).is_err(), "{text:?}");
    }
}
