//! Spec s9ke part B criteria 14 and 19 (the shape half), spec 2vw2 part B criteria 25 and 27 (the shape half) and the
//! recent setups file of criterion 34 (and 2vw2 criterion 30): the format 9 messages round-trip as one line each, a
//! format 8 `Hello` fails naming both numbers, `Open` parts that do not go together are refused with the field named.

use machsim_core::Machine;
use machsim_core::open::{OpenField, Play, check_shape};
use machsim_core::playback::{HelloConfig, Playback};
use machsim_core::recent::{RECENT_MAX, RecentSetup, parse, remember, write};
use machsim_core::stream::{
    ClientMessage, ControllerId, ControllerInfo, ErrorCode, Pace, PaceKind, Programs, RunInfo,
    SenderRequest, ServerMessage, Source, decode_client, decode_server, encode_client,
    encode_server,
};

fn round_trip_server(message: &ServerMessage) -> String {
    let line = encode_server(message);
    assert!(!line.contains('\n'), "{line}");
    assert_eq!(&decode_server(1, &line).unwrap().unwrap(), message);
    line
}

fn round_trip_client(message: &ClientMessage) -> String {
    let line = encode_client(message);
    assert!(!line.contains('\n'), "{line}");
    assert_eq!(&decode_client(1, &line).unwrap().unwrap(), message);
    line
}

fn controllers() -> Vec<ControllerInfo> {
    ControllerId::ALL
        .into_iter()
        .map(|name| {
            ControllerInfo::of(
                name,
                if name == ControllerId::Grblhal {
                    Ok(())
                } else {
                    Err(format!(
                        "{} not found at x; build it with scripts/build_{}.sh",
                        name.label(),
                        name.name()
                    ))
                },
            )
        })
        .collect()
}

#[test]
fn c14_the_idle_hello_has_source_none_run_null_controllers_and_programs() {
    let config = HelloConfig {
        controllers: controllers(),
        programs: Programs::of_names(
            [
                "plate-at-job.nc",
                "m0-change.nc",
                "notes.txt",
                "a.events.txt.gz",
            ]
            .map(String::from),
        ),
        ..HelloConfig::default()
    };
    let hello = Playback::idle(Machine::generic_3axis())
        .with_config(config)
        .hello();
    let line = round_trip_server(&hello);
    assert!(line.contains(r#""source":"none""#), "{line}");
    assert!(line.contains(r#""controls":[]"#), "{line}");
    assert!(line.contains(r#""run":null"#), "{line}");
    assert!(
        line.contains(r#""programs":{"gcode":["m0-change.nc","plate-at-job.nc"],"recordings":["a.events.txt.gz"]}"#),
        "{line}"
    );
    let ServerMessage::Hello {
        source,
        controllers,
        run,
        ..
    } = hello
    else {
        panic!()
    };
    assert_eq!((source, run), (Source::None, None));
    assert_eq!(
        controllers
            .iter()
            .map(|c| (c.name.name(), c.available, c.pace, c.setup, c.sender))
            .collect::<Vec<_>>(),
        [
            ("grblhal", true, PaceKind::Free, true, true),
            ("linuxcnc", false, PaceKind::RealTimeOnly, false, false),
            ("fluidnc", false, PaceKind::FastOnly, false, true),
            ("g2core", false, PaceKind::FastOnly, false, false),
        ]
    );
}

#[test]
fn c14_a_hello_with_a_run_and_open_and_error_open_round_trip() {
    let config = HelloConfig {
        run: Some(RunInfo {
            source: Source::Live,
            controller: Some(ControllerId::Grblhal),
            program: Some("plate-at-job.nc".to_owned()),
            recording: None,
            pace: Pace::RealTime,
            sender: None,
        }),
        ..HelloConfig::default()
    };
    let hello = Playback::live(Machine::generic_3axis())
        .with_config(config)
        .hello();
    let line = round_trip_server(&hello);
    assert!(
        line.contains(r#""run":{"source":"live","controller":"grblhal","program":"plate-at-job.nc","recording":null,"pace":"real_time","sender":null}"#),
        "{line}"
    );
    let open = ClientMessage::Open {
        machine: "db:sienci-longmill-mk2-30x30".to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: Some("plate-at-job.nc".to_owned()),
        recording: None,
        sender: None,
        pace: Some(Pace::Fast),
        job: Some("probe-demo".to_owned()),
        tools: None,
    };
    assert_eq!(
        round_trip_client(&open),
        r#"{"t":"Open","machine":"db:sienci-longmill-mk2-30x30","controller":"grblhal","program":"plate-at-job.nc","pace":"fast","job":"probe-demo"}"#
    );
    round_trip_client(&ClientMessage::Open {
        machine: "atc-router".to_owned(),
        controller: None,
        program: None,
        recording: Some("3axis-lines.events.txt.gz".to_owned()),
        sender: None,
        pace: None,
        job: None,
        tools: None,
    });
    round_trip_client(&ClientMessage::Open {
        machine: "probe-router".to_owned(),
        controller: Some(ControllerId::Fluidnc),
        program: None,
        recording: None,
        sender: Some(SenderRequest {
            tcp: Some("127.0.0.1:0".to_owned()),
            pty: true,
            open_to_network: false,
        }),
        pace: None,
        job: None,
        tools: None,
    });
    let error = round_trip_server(&ServerMessage::Error {
        code: ErrorCode::Open,
        text: "controller: fluidnc is not available".to_owned(),
    });
    assert_eq!(
        error,
        r#"{"t":"Error","code":"open","text":"controller: fluidnc is not available"}"#
    );
}

#[test]
fn c14_a_format_8_hello_fails_naming_both_numbers() {
    let hello = Playback::idle(Machine::generic_3axis()).hello();
    let line = encode_server(&hello).replace(r#""format_version":18"#, r#""format_version":8"#);
    let error = decode_server(1, &line).unwrap_err().to_string();
    assert!(
        error.contains("format 8") && error.contains("speaks 18"),
        "{error}"
    );
}

/// One refused request: controller, program, recording, sender and the start of the error.
type Refused<'a> = (
    Option<ControllerId>,
    Option<&'a str>,
    Option<&'a str>,
    Option<&'a SenderRequest>,
    &'a str,
);

#[test]
fn c19_open_parts_that_do_not_go_together_name_their_field() {
    let sender = SenderRequest::default();
    let cases: [Refused<'_>; 8] = [
        (
            Some(ControllerId::Grblhal),
            Some("a.nc"),
            Some("r.events.txt"),
            None,
            "program: ",
        ),
        (Some(ControllerId::Grblhal), None, None, None, "program: "),
        (None, Some("a.nc"), None, None, "controller: "),
        (
            Some(ControllerId::Grblhal),
            None,
            Some("r.events.txt"),
            None,
            "controller: ",
        ),
        (
            Some(ControllerId::Grblhal),
            Some("a.nc"),
            None,
            Some(&sender),
            "sender: ",
        ),
        (
            Some(ControllerId::Linuxcnc),
            None,
            None,
            Some(&sender),
            "controller: ",
        ),
        (
            Some(ControllerId::G2core),
            None,
            None,
            Some(&sender),
            "controller: ",
        ),
        (None, None, None, Some(&sender), "controller: "),
    ];
    for (controller, program, recording, sender, start) in cases {
        let error =
            check_shape("hobby-router", controller, program, recording, sender).unwrap_err();
        assert!(error.starts_with(start), "{error}");
        let field = OpenField::of_text(&error).unwrap();
        assert_eq!(format!("{}: ", field.name()), start);
    }
    assert!(
        check_shape("", None, None, Some("r.events.txt"), None)
            .unwrap_err()
            .starts_with("machine: ")
    );
}

#[test]
fn c19_the_three_valid_shapes_are_a_program_a_recording_and_a_sender() {
    let sender = SenderRequest::default();
    let shape = |controller, program, recording, sender| {
        check_shape("hobby-router", controller, program, recording, sender)
    };
    assert_eq!(
        shape(Some(ControllerId::Linuxcnc), Some("a.nc"), None, None),
        Ok(Play::Program)
    );
    assert_eq!(
        shape(None, None, Some("r.events.txt"), None),
        Ok(Play::Recording)
    );
    assert_eq!(
        shape(Some(ControllerId::Fluidnc), None, None, Some(&sender)),
        Ok(Play::Sender)
    );
}

fn setup(machine: &str, program: &str, at: i64) -> RecentSetup {
    RecentSetup {
        machine: machine.to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: Some(program.to_owned()),
        recording: None,
        sender: None,
        job: None,
        pace: Pace::RealTime,
        at,
    }
}

#[test]
fn c34_the_recent_file_round_trips_newest_first_and_keeps_the_sender_request() {
    let mut sender_setup = setup("probe-router", "x", 3);
    sender_setup.program = None;
    sender_setup.sender = Some(SenderRequest {
        tcp: Some("127.0.0.1:5000".to_owned()),
        pty: true,
        open_to_network: false,
    });
    let mut recording = setup("atc-router", "", 2);
    recording.controller = None;
    recording.program = None;
    recording.recording = Some("3axis-lines.events.txt.gz".to_owned());
    recording.job = Some("pine-sign".to_owned());
    recording.pace = Pace::Fast;
    let list = vec![
        sender_setup,
        recording,
        setup("LongMill \"quoted\"", "p.nc", 1),
    ];
    let text = write(&list);
    assert!(
        text.contains(
            r#"sender = { tcp = "127.0.0.1:5000", pty = true, open_to_network = false }"#
        ),
        "{text}"
    );
    assert_eq!(parse(&text), list);
}

#[test]
fn c34_an_equal_setup_moves_to_the_top_and_at_most_eight_stay() {
    let mut list = Vec::new();
    for n in 0..10 {
        list = remember(&list, setup(&format!("m{n}"), "a.nc", n));
    }
    assert_eq!(list.len(), RECENT_MAX);
    assert_eq!(list[0].machine, "m9");
    list = remember(&list, setup("m5", "a.nc", 99));
    assert_eq!(list.len(), RECENT_MAX);
    assert_eq!(
        list.iter()
            .map(|s| s.machine.as_str())
            .take(3)
            .collect::<Vec<_>>(),
        ["m5", "m9", "m8"]
    );
    assert_eq!(list.iter().filter(|s| s.machine == "m5").count(), 1);
}

#[test]
fn c34_an_unreadable_file_is_an_empty_list() {
    assert!(parse("this is [not toml").is_empty());
    assert!(parse("[[setup]]\nmachine = 3\n").is_empty());
    assert!(parse("").is_empty());
}
