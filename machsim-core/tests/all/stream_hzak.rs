//! Spec hzak part A in the stream: criterion 5 (a run without a job speaks as format 5 did, apart from the version and
//! the new `Hello` fields) and criterion 6 (every format 6 message round-trips as one line).

use machsim_core::job::{Anchor, JobInfo, JobValues, Mount, OriginPoint, Point, StockValues};
use machsim_core::playback::Playback;
use machsim_core::stream::{
    ClientMessage, ErrorCode, HoldReason, LiveState, ServerMessage, SpeedFactor, decode_client,
    decode_server, encode_client, encode_server,
};
use machsim_core::{ClockRate, FirmwareEvent, Machine, Mm, Ns, Run, ToolNumber, parse_events};

use crate::support::{fixture, step};

fn job() -> JobInfo {
    JobInfo {
        name: Some("pine-sign".to_owned()),
        dirty: true,
        values: JobValues {
            machine: Some("hobby-router".to_owned()),
            tools: Some("hobby-tools".to_owned()),
            material: Some("pine".to_owned()),
            stock: Some(StockValues {
                x: Mm(50.0),
                y: Mm(40.0),
                length: Mm(160.0),
                width: Mm(90.0),
                thickness: Mm(18.0),
                top_z: Mm(-2.0),
            }),
            anchor: Anchor::FrontLeft,
            plate: Some(Point {
                x: Mm(80.0),
                y: Mm(40.0),
            }),
            setter: None,
            start_tool: Some(2),
            confirm: true,
            mounts: vec![Mount {
                program: 2,
                tool: 3,
            }],
        },
        cell: Some(Mm(0.15)),
        origin_point: Some(OriginPoint {
            x: Mm(50.0),
            y: Mm(40.0),
            z: Mm(-2.0),
        }),
    }
}

fn recorded(name: &str) -> Playback {
    let events = parse_events(&fixture(name), ClockRate::GRBLHAL_SIM).unwrap();
    Playback::recorded(&Run::new(Machine::generic_3axis(), events).unwrap()).unwrap()
}

fn hello() -> ServerMessage {
    let mut playback = recorded("stdin-min.events.txt");
    let config = machsim_core::playback::HelloConfig {
        job: job(),
        available: machsim_core::stream::Available {
            laser_machines: Vec::new(),
            jobs: vec!["my-sign".to_owned(), "pine-sign".to_owned()],
            ..machsim_core::stream::Available::default()
        },
        config: machsim_core::stream::ConfigNames {
            job: Some("pine-sign".to_owned()),
            ..machsim_core::stream::ConfigNames::default()
        },
        ..machsim_core::playback::HelloConfig::default()
    };
    playback = playback.with_config(config);
    playback.hello()
}

#[test]
fn c6_every_format_6_message_round_trips_as_one_line() {
    let mut live = hello();
    if let ServerMessage::Hello { live: state, .. } = &mut live {
        *state = Some(LiveState::Held);
    }
    let servers = vec![
        hello(),
        live,
        ServerMessage::Job {
            job: job(),
            jobs: vec!["a".to_owned(), "pine-sign".to_owned()],
        },
        ServerMessage::LiveState {
            at_ns: Ns(5),
            state: LiveState::Setup,
        },
        ServerMessage::Hold {
            at_ns: Ns(9),
            reason: HoldReason::ToolChange,
            from: Some(ToolNumber(1)),
            to: Some(ToolNumber(2)),
            suggested: Some(ToolNumber(3)),
            line: Some(41),
        },
        ServerMessage::Hold {
            at_ns: Ns(9),
            reason: HoldReason::ProgramPause,
            from: None,
            to: None,
            suggested: None,
            line: None,
        },
        ServerMessage::Tool {
            at_ns: Ns(1),
            tool: ToolNumber(3),
            programmed: Some(ToolNumber(2)),
        },
        ServerMessage::ToolChange {
            at_ns: Ns(1),
            from: None,
            to: ToolNumber(3),
            slot: None,
            duration_ns: Ns(0),
            programmed: Some(ToolNumber(2)),
        },
        ServerMessage::Error {
            code: ErrorCode::Job,
            text: "`length` is 0 mm".to_owned(),
        },
        ServerMessage::Error {
            code: ErrorCode::Save,
            text: "no".to_owned(),
        },
        ServerMessage::Error {
            code: ErrorCode::Running,
            text: "stop the run to change the job".to_owned(),
        },
        ServerMessage::Error {
            code: ErrorCode::NotHeld,
            text: "nothing is held".to_owned(),
        },
    ];
    for sent in servers {
        let text = encode_server(&sent);
        assert!(!text.contains('\n'), "{text}");
        assert_eq!(decode_server(1, &text).unwrap(), Some(sent), "{text}");
    }
    let clients = [
        ClientMessage::SetJob { job: job().values },
        ClientMessage::SaveJob {
            name: "my-sign".to_owned(),
        },
        ClientMessage::NewJob,
        ClientMessage::Start,
        ClientMessage::Stop,
        ClientMessage::Continue { tool: None },
        ClientMessage::Continue { tool: Some(3) },
        ClientMessage::Configure {
            machine: None,
            tools: None,
            material: None,
            job: Some("pine-sign".to_owned()),
        },
    ];
    for asked in clients {
        let text = encode_client(&asked);
        assert!(!text.contains('\n'), "{text}");
        assert_eq!(decode_client(1, &text).unwrap(), Some(asked), "{text}");
    }
    assert_eq!(
        encode_client(&ClientMessage::Continue { tool: None }),
        r#"{"t":"Continue"}"#
    );
}

#[test]
fn c6_a_format_5_hello_fails_naming_6_and_5() {
    let line = encode_server(&hello()).replace(r#""format_version":18"#, r#""format_version":5"#);
    let error = decode_server(1, &line).unwrap_err().to_string();
    assert!(
        error.contains("format 5") && error.contains("speaks 18"),
        "{error}"
    );
}

#[test]
fn c5_a_run_without_a_job_says_nothing_new_in_its_messages() {
    for name in ["3axis-fast-a.events.txt.gz", "3axis-lines.events.txt.gz"] {
        let mut playback = recorded(name);
        let hello = encode_server(&playback.hello());
        assert!(
            hello.contains(r#""job":{"name":null,"dirty":false,"#),
            "{hello}"
        );
        assert!(
            !hello.contains(r#""live""#),
            "no `live` for a recorded run: {hello}"
        );
        assert!(
            hello.contains(r#""config":{"machine":null,"tools":null,"material":null,"job":null}"#)
        );
        playback.handle(&ClientMessage::Speed {
            factor: SpeedFactor::Max,
        });
        playback.handle(&ClientMessage::Play);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..400 {
            for message in playback.advance(Ns(1_000_000_000)) {
                let value: serde_json::Value =
                    serde_json::from_str(&encode_server(&message)).unwrap();
                let keys: Vec<&str> = value
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(String::as_str)
                    .collect();
                let expected: Option<&[&str]> = match value["t"].as_str().unwrap() {
                    "Position" => Some(&["t", "at_ns", "x", "y", "z"]),
                    "StockDelta" => Some(&["t", "at_ns", "i0", "j0", "w", "h", "heights_um"]),
                    "Tool" => Some(&["t", "at_ns", "tool"]),
                    "ToolChange" => Some(&["t", "at_ns", "from", "to", "slot", "duration_ns"]),
                    _ => None,
                };
                if let Some(expected) = expected {
                    let mut sorted = keys.clone();
                    sorted.sort_unstable();
                    let mut wanted = expected.to_vec();
                    wanted.sort_unstable();
                    assert_eq!(sorted, wanted, "{name}: {value}");
                    seen.insert(value["t"].as_str().unwrap().to_owned());
                }
            }
        }
        assert!(seen.contains("Position"), "{name}: {seen:?}");
    }
}

const S: u64 = 1_000_000_000;

const FORMAT_5_TYPES: [&str; 4] = ["Position", "StockDelta", "Tool", "ToolChange"];

/// Every `Position`, `StockDelta`, `Tool` and `ToolChange` line of a run played at max speed, one per line.
fn four_types(mut playback: Playback) -> String {
    playback.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Max,
    });
    playback.handle(&ClientMessage::Play);
    let mut out = String::new();
    for _ in 0..400 {
        for message in playback.advance(Ns(1_000_000_000)) {
            let line = encode_server(&message);
            if FORMAT_5_TYPES
                .iter()
                .any(|t| line.starts_with(&format!(r#"{{"t":"{t}""#)))
            {
                out.push_str(&line);
                out.push('\n');
            }
        }
    }
    out
}

fn cutting_stock() -> machsim_core::stock::Stock {
    machsim_core::stock::Stock::new(machsim_core::stock::StockBox::default_box(), Mm(0.5)).unwrap()
}

fn tool_library() -> machsim_core::cut::ToolTable {
    let mut tools = machsim_core::cut::ToolTable::new();
    for number in [1, 2] {
        tools.insert(
            ToolNumber(number),
            machsim_core::stock::Tool::flat(Mm(6.0)).unwrap(),
        );
    }
    tools
}

/// The scenarios the format 5 goldens were recorded from: name of the golden, and the playback.
fn format_5_scenarios() -> Vec<(&'static str, Playback)> {
    let recorded_with = |name: &str| {
        let events = parse_events(&fixture(name), ClockRate::GRBLHAL_SIM).unwrap();
        Playback::recorded(&Run::new(Machine::generic_3axis(), events).unwrap()).unwrap()
    };
    let tool_changed = |at: u64, tool: u32| FirmwareEvent::ToolChanged {
        at: Ns(at),
        tool: ToolNumber(tool),
    };
    let changes = vec![
        tool_changed(0, 1),
        FirmwareEvent::Spindle {
            at: Ns(0),
            on: true,
            ccw: false,
            s: machsim_core::SpindleS::whole(12_000),
        },
        step(S, 0b001, 0),
        tool_changed(5 * S, 2),
        step(7 * S, 0b001, 0),
        step(8 * S, 0b001, 0),
    ];
    vec![
        ("fast-a", recorded_with("stream5-input-fast-a.txt.gz")),
        ("lines", recorded_with("stream5-input-lines.txt.gz")),
        (
            "fast-a-cut",
            recorded_with("stream5-input-fast-a.txt.gz")
                .with_cutting(Some(cutting_stock()), machsim_core::cut::ToolTable::new()),
        ),
        (
            "changer",
            Playback::recorded(&Run::new(Machine::generic_3axis(), changes).unwrap())
                .unwrap()
                .with_cutting(Some(cutting_stock()), tool_library())
                .with_changer(machsim_core::changer::Changer::Manual {
                    change_time: Ns(5 * S),
                }),
        ),
    ]
}

/// Criterion 5 byte for byte: the four message types a run without a job already had are the very lines format 5 sent.
/// The `stream5-*.txt.gz` goldens were written by the code of the commit before stream format 6 (e5168b6), from the
/// scenarios below, with `four_types`. The recordings they were made from are kept as `stream5-input-*.txt.gz`: the
/// fixtures `3axis-fast-a` and `3axis-lines` were recorded again for issue 136, and a golden that follows the new file
/// would compare the code with itself.
#[test]
fn c5_position_stock_delta_tool_and_tool_change_lines_equal_format_5_output() {
    for (name, playback) in format_5_scenarios() {
        let golden = fixture(&format!("stream5-{name}.txt.gz"));
        let now = four_types(playback);
        assert!(
            now == golden,
            "{name}: the lines differ from format 5 (first difference at byte {})",
            now.bytes()
                .zip(golden.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(now.len().min(golden.len()))
        );
        assert!(!golden.is_empty(), "{name}: empty golden");
    }
}
