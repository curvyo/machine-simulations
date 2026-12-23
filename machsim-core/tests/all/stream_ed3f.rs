//! Spec ed3f criterion 14: every message of stream format 3 round-trips as one line; a `Hello` of format 1 or 2 fails
//! naming both versions.

use machsim_core::changer::{ChangerKind, Rack, Slot};
use machsim_core::stream::{
    Available, AxisTravel, ChangerInfo, ClientMessage, ConfigNames, Control, ErrorCode,
    MachineInfo, MaterialInfo, ServerMessage, Source, StreamError, ToolInfo, ToolShape,
    WarningCode, WarningLine, decode_client, decode_server, encode_client, encode_server,
};
use machsim_core::{Mm, Ns, ToolNumber};

fn full_hello(format_version: u32) -> ServerMessage {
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
        format_version,
        source: Source::Recorded,
        machine: MachineInfo {
            kind: machsim_core::MachineKind::Mill,
            laser: None,
            phantom_z: false,
            table: machsim_core::Machine::generic_3axis().table(),
            switches: Vec::new(),
            name: "ATC router".to_owned(),
            axes: vec![AxisTravel {
                min: Mm(0.0),
                max: Mm(600.0),
            }],
        },
        duration_ns: Some(Ns(32_869_819_941)),
        controls: vec![Control::Play, Control::Seek],
        stock: None,
        tools: vec![ToolInfo {
            number: ToolNumber(1),
            kind: ToolShape::Flat,
            diameter: Mm(6.0),
            angle: None,
            name: Some("Flat end mill 6 mm".to_owned()),
            flutes: Some(3),
            length: Some(Mm(25.0)),
            gauge_length: Mm(0.0),
        }],
        config: ConfigNames {
            job: None,
            machine: Some("atc-router".to_owned()),
            tools: Some("atc-tools".to_owned()),
            material: None,
        },
        available: Available {
            laser_machines: Vec::new(),
            jobs: Vec::new(),
            scenarios: Vec::new(),
            machines: vec!["atc-router".to_owned(), "hobby-router".to_owned()],
            tools: vec!["atc-tools".to_owned()],
            materials: Vec::new(),
            machine_tools: Vec::new(),
        },
        changer: ChangerInfo {
            kind: ChangerKind::Magazine,
            change_time_ns: Ns(8_000_000_000),
            slots: vec![Slot {
                slot: 1,
                tool: ToolNumber(1),
            }],
            rack: Some(Rack {
                x: Mm(150.0),
                y: Mm(380.0),
                z: Mm(-40.0),
                pitch: Mm(50.0),
            }),
        },
        material: Some(MaterialInfo {
            name: "Acrylic".to_owned(),
            color: "#9fd3e6".to_owned(),
        }),
        warnings: vec![WarningLine {
            code: WarningCode::UnknownSlotTool,
            text: "atc-router.toml: slot 6 holds tool 9, which the tool library does not contain"
                .to_owned(),
        }],
        probes: machsim_core::probe::Probes::default(),
        program: None,
        machine_tools: None,
    }
}

#[test]
fn c14_every_new_server_message_round_trips_as_one_line() {
    let messages = vec![
        full_hello(18),
        ServerMessage::ToolChange {
            programmed: None,
            at_ns: Ns(10),
            from: Some(ToolNumber(1)),
            to: ToolNumber(3),
            slot: Some(3),
            duration_ns: Ns(8_000_000_000),
        },
        ServerMessage::ToolChange {
            programmed: None,
            at_ns: Ns(0),
            from: None,
            to: ToolNumber(7),
            slot: None,
            duration_ns: Ns(1),
        },
        ServerMessage::Warning {
            at_ns: Ns(5),
            code: WarningCode::UnknownTool,
            text: "tool 7".to_owned(),
        },
        ServerMessage::Warning {
            at_ns: Ns(6),
            code: WarningCode::NotInMagazine,
            text: "tool 5".to_owned(),
        },
        ServerMessage::Error {
            code: ErrorCode::Config,
            text: "config/materials/pine.toml:11:8: `cell` is 6 mm; allowed: 0.05 to 5 mm"
                .to_owned(),
        },
    ];
    for message in messages {
        let line = encode_server(&message);
        assert!(!line.contains('\n'), "{line}");
        assert_eq!(decode_server(1, &line).unwrap(), Some(message), "{line}");
    }
    let hello = encode_server(&full_hello(18));
    for field in [
        r#""config":"#,
        r#""available":"#,
        r#""changer":"#,
        r#""warnings":"#,
        r#""kind":"magazine""#,
    ] {
        assert!(hello.contains(field), "{field} in {hello}");
    }
    assert!(
        encode_server(&ServerMessage::Error {
            code: ErrorCode::Config,
            text: String::new()
        })
        .contains(r#""code":"config""#)
    );
}

#[test]
fn c14_configure_and_reload_round_trip_as_one_line() {
    let messages = vec![
        ClientMessage::Configure {
            job: None,
            machine: Some("atc-router".to_owned()),
            tools: Some("atc-tools".to_owned()),
            material: Some("acrylic".to_owned()),
        },
        ClientMessage::Configure {
            job: None,
            machine: Some("hobby-router".to_owned()),
            tools: None,
            material: None,
        },
        ClientMessage::Reload,
    ];
    for message in messages {
        let line = encode_client(&message);
        assert!(!line.contains('\n'), "{line}");
        assert_eq!(decode_client(1, &line).unwrap(), Some(message), "{line}");
    }
    assert_eq!(
        decode_client(1, r#"{"t":"Configure","machine":"atc-router"}"#).unwrap(),
        Some(ClientMessage::Configure {
            job: None,
            machine: Some("atc-router".to_owned()),
            tools: None,
            material: None
        })
    );
    assert_eq!(encode_client(&ClientMessage::Reload), r#"{"t":"Reload"}"#);
}

#[test]
fn c14_a_hello_of_format_1_or_2_fails_naming_both_versions() {
    for found in [1, 2] {
        let line = encode_server(&full_hello(found));
        let error = decode_server(3, &line).unwrap_err();
        assert_eq!(
            error,
            StreamError::Version {
                line: 3,
                found,
                supported: 18
            }
        );
        // A format-2 server's Hello lacks the new fields; the version is still the message.
        let old = format!(
            r#"{{"t":"Hello","format_version":{found},"source":"live","machine":{{"name":"m","axes":[]}},"controls":[],"stock":null,"tools":[]}}"#
        );
        let text = decode_server(1, &old).unwrap_err().to_string();
        assert!(
            text.contains(&format!("format {found}")) && text.contains("speaks 18"),
            "{text}"
        );
    }
}
