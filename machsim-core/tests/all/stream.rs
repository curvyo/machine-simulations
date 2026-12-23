//! Spec b9zd criteria 1 and 2: the stream's messages, their one-line JSON encoding and the decode errors.

use machsim_core::stream::{
    AxisTravel, ClientMessage, Control, ErrorCode, MachineInfo, ServerMessage, Source, SpeedFactor,
    StreamError, decode_client, decode_server, encode_client, encode_server,
};
use machsim_core::stream::{ServerDecoder, StockInfo, ToolInfo, ToolShape};
use machsim_core::{Axis, Degrees, Mm, Ns, SpindleS, ToolNumber, Um};

fn every_server_message() -> Vec<ServerMessage> {
    vec![
        ServerMessage::Hello {
            machine_facts: None,
            sender: None,
            run: None,
            controllers: Vec::new(),
            programs: machsim_core::stream::Programs::default(),
            sheet: None,
            library: None,
            job: machsim_core::job::JobInfo::default(),
            live: None,
            format_version: 18,
            source: Source::Recorded,
            machine: MachineInfo {
                kind: machsim_core::MachineKind::Mill,
                laser: None,
                phantom_z: false,
                table: machsim_core::Machine::generic_3axis().table(),
                switches: Vec::new(),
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
            stock: Some(StockInfo {
                x0: Mm(0.0),
                y0: Mm(0.0),
                x1: Mm(100.0),
                y1: Mm(60.0),
                top_z: Mm(0.0),
                bottom_z: Mm(-20.0),
                cell: Mm(0.5),
                nx: 200,
                ny: 120,
            }),
            tools: vec![
                ToolInfo {
                    number: ToolNumber(1),
                    kind: ToolShape::Flat,
                    diameter: Mm(6.0),
                    angle: None,
                    name: None,
                    flutes: None,
                    length: None,
                    gauge_length: Mm(0.0),
                },
                ToolInfo {
                    number: ToolNumber(2),
                    kind: ToolShape::Ball,
                    diameter: Mm(3.175),
                    angle: None,
                    name: None,
                    flutes: None,
                    length: None,
                    gauge_length: Mm(0.0),
                },
                ToolInfo {
                    number: ToolNumber(7),
                    kind: ToolShape::V,
                    diameter: Mm(10.0),
                    angle: Some(Degrees(60.0)),
                    name: None,
                    flutes: None,
                    length: None,
                    gauge_length: Mm(0.0),
                },
            ],
            config: machsim_core::stream::ConfigNames::default(),
            available: machsim_core::stream::Available::default(),
            changer: machsim_core::stream::ChangerInfo::from(
                &machsim_core::changer::Changer::default(),
            ),
            material: None,
            warnings: Vec::new(),
            probes: machsim_core::probe::Probes::default(),
            program: None,
            machine_tools: None,
        },
        ServerMessage::Hello {
            machine_facts: None,
            sender: None,
            run: None,
            controllers: Vec::new(),
            programs: machsim_core::stream::Programs::default(),
            sheet: None,
            library: None,
            job: machsim_core::job::JobInfo::default(),
            live: None,
            format_version: 18,
            source: Source::Live,
            machine: MachineInfo {
                kind: machsim_core::MachineKind::Mill,
                laser: None,
                phantom_z: false,
                table: machsim_core::Machine::generic_3axis().table(),
                switches: Vec::new(),
                name: "m".to_owned(),
                axes: Vec::new(),
            },
            duration_ns: None,
            controls: Vec::new(),
            stock: None,
            tools: Vec::new(),
            config: machsim_core::stream::ConfigNames::default(),
            available: machsim_core::stream::Available::default(),
            changer: machsim_core::stream::ChangerInfo::from(
                &machsim_core::changer::Changer::default(),
            ),
            material: None,
            warnings: Vec::new(),
            probes: machsim_core::probe::Probes::default(),
            program: None,
            machine_tools: None,
        },
        ServerMessage::StockDelta {
            at_ns: Ns(10_000_000),
            i0: 3,
            j0: 4,
            w: 3,
            h: 2,
            heights_um: [0, -1, -2_500, -20_000, 7, 0].map(Um).to_vec(),
        },
        ServerMessage::StockDelta {
            at_ns: Ns(0),
            i0: 0,
            j0: 0,
            w: 0,
            h: 0,
            heights_um: Vec::new(),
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
            s: SpindleS::whole(12_000),
        },
        ServerMessage::Coolant {
            at_ns: Ns(2),
            flood: true,
            mist: false,
        },
        ServerMessage::Tool {
            programmed: None,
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
    let hello = r#"{"t":"Hello","format_version":1,"source":"live","machine":{"name":"m","axes":[]},"controls":[]}"#;
    let error = decode_server(4, hello).unwrap_err();
    assert_eq!(
        error,
        StreamError::Version {
            line: 4,
            found: 1,
            supported: 18
        }
    );
    let text = error.to_string();
    assert!(text.contains("speaks 18") && text.contains('1'), "{text}");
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

#[test]
fn m585_c12_hello_with_stock_and_deltas_on_one_line() {
    let hello = encode_server(&every_server_message()[0]);
    assert!(hello.contains(r#""format_version":18"#), "{hello}");
    assert!(hello.contains(r#""stock":{"x0":0.0,"#), "{hello}");
    assert!(
        hello.contains(r#""kind":"v","diameter":10.0,"angle":60.0"#),
        "{hello}"
    );
    let without = encode_server(&every_server_message()[1]);
    assert!(without.contains(r#""stock":null,"tools":[]"#), "{without}");
    assert_eq!(
        encode_server(&ServerMessage::StockDelta {
            at_ns: Ns(5),
            i0: 1,
            j0: 2,
            w: 2,
            h: 1,
            heights_um: vec![Um(-1000), Um(0)],
        }),
        r#"{"t":"StockDelta","at_ns":5,"i0":1,"j0":2,"w":2,"h":1,"heights_um":[-1000,0]}"#
    );
}

#[test]
fn m585_c12_a_delta_of_the_wrong_length_names_the_line() {
    let line = r#"{"t":"StockDelta","at_ns":5,"i0":1,"j0":2,"w":2,"h":2,"heights_um":[1,2,3]}"#;
    let error = decode_server(9, line).unwrap_err();
    assert!(
        matches!(error, StreamError::Line { line: 9, .. }),
        "{error:?}"
    );
    let text = error.to_string();
    assert!(
        text.contains('9') && text.contains("3 heights") && text.contains('4'),
        "{text}"
    );
}

#[test]
fn m585_c12_a_delta_outside_the_hello_grid_names_the_line() {
    let mut decoder = ServerDecoder::new();
    let inside = r#"{"t":"StockDelta","at_ns":5,"i0":198,"j0":119,"w":2,"h":1,"heights_um":[1,2]}"#;
    let outside =
        r#"{"t":"StockDelta","at_ns":5,"i0":199,"j0":119,"w":2,"h":1,"heights_um":[1,2]}"#;
    // No Hello yet, or a Hello without stock: no delta fits.
    assert!(decoder.decode(1, inside).is_err());
    decoder
        .decode(2, &encode_server(&every_server_message()[1]))
        .unwrap();
    assert!(decoder.decode(3, inside).is_err());
    decoder
        .decode(4, &encode_server(&every_server_message()[0]))
        .unwrap();
    assert!(decoder.decode(5, inside).unwrap().is_some());
    let error = decoder.decode(6, outside).unwrap_err();
    assert!(
        matches!(error, StreamError::Line { line: 6, .. }),
        "{error:?}"
    );
    assert!(error.to_string().contains("200 x 120"), "{error}");
    // The version check is the decoder's too.
    let old = encode_server(&every_server_message()[0])
        .replace(r#""format_version":18"#, r#""format_version":1"#);
    assert!(matches!(
        decoder.decode(7, &old),
        Err(StreamError::Version {
            line: 7,
            found: 1,
            supported: 18
        })
    ));
}

#[test]
fn m585_c12_stock_info_and_tool_info_give_back_the_values() {
    let ServerMessage::Hello { stock, tools, .. } = &every_server_message()[0] else {
        unreachable!()
    };
    let stock = stock.unwrap().flat_stock().unwrap();
    assert_eq!((stock.nx(), stock.ny(), stock.top()), (200, 120, Um(0)));
    let wrong = StockInfo {
        nx: 199,
        ..every_stock()
    };
    assert!(wrong.flat_stock().is_none());
    for info in tools {
        let tool = info.tool().unwrap();
        assert_eq!(ToolInfo::new(info.number, &tool), *info);
    }
}

fn every_stock() -> StockInfo {
    let ServerMessage::Hello { stock, .. } = &every_server_message()[0] else {
        unreachable!()
    };
    stock.unwrap()
}
