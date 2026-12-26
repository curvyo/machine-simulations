//! Spec s9ke part B, the server half: the idle server (criteria 13, 21), `Hello.controllers` and `Hello.programs` (15, 16, and
//! 2vw2 25), and `Open` (17 to 20, 22, 23, and 2vw2 26 and 27). The firmware is the stand-in; the recorded runs are the
//! shipped examples of `config/programs/`.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use machsim_core::stream::{
    ClientMessage, ControllerId, ErrorCode, LiveState, Pace, PaceKind, SenderRequest,
    ServerMessage, Source,
};

use crate::support::{Client, Server, fixture, root, scratch, stand_in};

fn config() -> String {
    root().join("config").display().to_string()
}

/// An idle server with the stand-in as grblHAL (its `--firmware`), on the shipped config.
fn idle(name: &str) -> Server {
    idle_in(&scratch(name), &config())
}

fn idle_in(dir: &Path, config: &str) -> Server {
    let firmware = stand_in();
    Server::start(
        dir,
        &["--config", config, "--firmware", firmware.to_str().unwrap()],
    )
}

fn open_recording(machine: &str, name: &str) -> ClientMessage {
    ClientMessage::Open {
        machine: machine.to_owned(),
        controller: None,
        program: None,
        recording: Some(name.to_owned()),
        sender: None,
        pace: None,
        job: None,
        tools: None,
    }
}

fn open_program(machine: &str, program: &str, job: Option<&str>) -> ClientMessage {
    ClientMessage::Open {
        machine: machine.to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: Some(program.to_owned()),
        recording: None,
        sender: None,
        pace: None,
        job: job.map(str::to_owned),
        tools: None,
    }
}

/// The messages up to and including the first for which `done` is true.
fn until(client: &mut Client, done: impl Fn(&ServerMessage) -> bool) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    loop {
        let message = client.read();
        let end = done(&message);
        out.push(message);
        if end {
            return out;
        }
    }
}

/// The messages from the next `Hello` up to and including the `State` that follows it (what a recorded setup sends); the
/// messages before the `Hello` (what an earlier setup left unread) are dropped.
fn recorded_setup(client: &mut Client) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    loop {
        let message = client.read();
        if out.is_empty() && !matches!(message, ServerMessage::Hello { .. }) {
            continue;
        }
        let end = matches!(message, ServerMessage::State { .. });
        out.push(message);
        if end {
            return out;
        }
    }
}

fn is_error(message: &ServerMessage) -> bool {
    matches!(message, ServerMessage::Error { .. })
}

fn error_of(message: &ServerMessage) -> (ErrorCode, String) {
    match message {
        ServerMessage::Error { code, text } => (*code, text.clone()),
        other => panic!("not an error: {other:?}"),
    }
}

fn live_state(state: LiveState) -> impl Fn(&ServerMessage) -> bool {
    move |message| matches!(message, ServerMessage::LiveState { state: s, .. } if *s == state)
}

/// The processes that are children of the server (the stand-in, when a firmware runs).
fn children(server: &Server) -> usize {
    let out = Command::new("pgrep")
        .args(["-P", &server.child.id().to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).lines().count()
}

fn wait_children(server: &Server, wanted: usize, seconds: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        if children(server) == wanted {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    children(server) == wanted
}

#[test]
fn c13_an_idle_server_says_source_none_and_has_no_controls_then_sends_the_catalog() {
    let mut server = idle("s9-idle");
    let mut client = server.connect();
    client.keep_catalog();
    let ServerMessage::Hello {
        source,
        run,
        controls,
        available,
        controllers,
        programs,
        ..
    } = client.read()
    else {
        panic!("no Hello first");
    };
    assert_eq!(source, Source::None);
    assert_eq!(run, None);
    assert!(controls.is_empty());
    assert_eq!(
        available.machines,
        [
            "atc-router",
            "diode-laser-10w",
            "diode-laser-curve",
            "hobby-router",
            "limits-router",
            "limits-setter-router",
            "probe-router",
            "volksfraese-vf1"
        ]
    );
    assert_eq!(
        controllers.iter().map(|c| c.name).collect::<Vec<_>>(),
        ControllerId::ALL
    );
    assert_eq!(
        programs.gcode,
        [
            "grblhal-3axis.nc",
            "laser-engrave-cut.nc",
            "laser-square.nc",
            "m0-change.nc",
            "plate-at-job.nc"
        ]
    );
    assert!(matches!(client.read(), ServerMessage::Catalog { .. }));
}

#[test]
fn c13_play_seek_and_start_answer_unsupported_and_configure_works_without_a_restart() {
    let mut server = idle("s9-idle-ctl");
    let mut client = server.connect();
    client.read();
    for message in [
        ClientMessage::Play,
        ClientMessage::Seek { at_ns: 0 },
        ClientMessage::Start,
    ] {
        client.send(&message);
        let (code, _) = error_of(&client.read());
        assert_eq!(code, ErrorCode::Unsupported, "{message:?}");
    }
    client.send(&ClientMessage::Configure {
        machine: Some("atc-router".to_owned()),
        tools: None,
        material: None,
        job: None,
    });
    let ServerMessage::Hello { config, source, .. } = client.read() else {
        panic!("Configure gives a Hello");
    };
    assert_eq!(
        (config.machine.as_deref(), source),
        (Some("atc-router"), Source::None)
    );
    client.send(&ClientMessage::Play);
    assert_eq!(error_of(&client.read()).0, ErrorCode::Unsupported);
}

#[test]
fn c15_hello_lists_the_four_controllers_in_order_with_their_pace_and_setup() {
    let mut server = idle("s9-ctrl");
    let mut client = server.connect();
    let ServerMessage::Hello { controllers, .. } = client.read() else {
        panic!()
    };
    // The stand-in is the grblHAL program of this server.
    assert!(controllers[0].available && controllers[0].reason.is_none());
    let facts: Vec<_> = controllers
        .iter()
        .map(|c| (c.name.name(), c.pace, c.setup, c.sender))
        .collect();
    assert_eq!(
        facts,
        [
            ("grblhal", PaceKind::Free, true, true),
            ("linuxcnc", PaceKind::RealTimeOnly, false, false),
            ("fluidnc", PaceKind::FastOnly, false, true),
            ("g2core", PaceKind::FastOnly, false, false),
        ]
    );
    for controller in &controllers {
        assert_eq!(controller.available, controller.reason.is_none());
    }
}

#[test]
fn c15_a_controller_that_is_not_built_has_a_reason_with_the_path_and_the_build_script() {
    let dir = scratch("s9-nofw");
    let mut server = Server::start(
        &dir,
        &[
            "--config",
            &config(),
            "--controller",
            "fluidnc",
            "--firmware",
            "/nonexistent/fluidnc-program",
        ],
    );
    let mut client = server.connect();
    let ServerMessage::Hello { controllers, .. } = client.read() else {
        panic!()
    };
    let fluidnc = &controllers[2];
    assert!(!fluidnc.available);
    let reason = fluidnc.reason.as_deref().unwrap();
    assert!(
        reason.contains("/nonexistent/fluidnc-program")
            && reason.contains("scripts/build_fluidnc.sh"),
        "{reason}"
    );
    client.send(&ClientMessage::Open {
        machine: "hobby-router".to_owned(),
        controller: Some(ControllerId::Fluidnc),
        program: Some("grblhal-3axis.nc".to_owned()),
        recording: None,
        sender: None,
        pace: None,
        job: None,
        tools: None,
    });
    let (code, text) = error_of(&client.read());
    assert_eq!(code, ErrorCode::Open);
    assert!(
        text.starts_with("controller: ") && text.contains("scripts/build_fluidnc.sh"),
        "{text}"
    );
}

#[test]
fn c16_the_programs_are_the_files_of_the_folder_without_subfolders_and_notes() {
    let dir = scratch("s9-progs");
    let config = dir.join("cfg");
    let programs = config.join("programs");
    std::fs::create_dir_all(programs.join("sub")).unwrap();
    for name in [
        "b.nc",
        "a.ngc",
        "c.gcode",
        "d.tap",
        "notes.txt",
        "sub/e.nc",
        "r2.events.txt.gz",
        "r1.events.txt",
    ] {
        std::fs::write(programs.join(name), "x").unwrap();
    }
    let mut server = idle_in(&dir, config.to_str().unwrap());
    let mut client = server.connect();
    let ServerMessage::Hello { programs, .. } = client.read() else {
        panic!()
    };
    assert_eq!(programs.gcode, ["a.ngc", "b.nc", "c.gcode", "d.tap"]);
    assert_eq!(programs.recordings, ["r1.events.txt", "r2.events.txt.gz"]);
    drop(client);
    drop(server);

    let dir = scratch("s9-noprogs");
    std::fs::create_dir_all(dir.join("cfg")).unwrap();
    let mut server = idle_in(&dir, dir.join("cfg").to_str().unwrap());
    let ServerMessage::Hello { programs, .. } = server.connect().read() else {
        panic!()
    };
    assert!(programs.gcode.is_empty() && programs.recordings.is_empty());
}

#[test]
fn c16_the_shipped_programs_folder_lists_the_examples() {
    let mut server = idle("s9-shipped");
    let ServerMessage::Hello { programs, .. } = server.connect().read() else {
        panic!()
    };
    assert_eq!(
        programs.gcode,
        [
            "grblhal-3axis.nc",
            "laser-engrave-cut.nc",
            "laser-square.nc",
            "m0-change.nc",
            "plate-at-job.nc"
        ]
    );
    assert_eq!(
        programs.recordings,
        ["3axis-fast-a.events.txt.gz", "3axis-lines.events.txt.gz"]
    );
}

/// What a client of `--events config/programs/3axis-lines.events.txt.gz --machine atc-router` gets.
fn reference_lines() -> Vec<String> {
    let dir = scratch("s9-ref");
    let events = root().join("config/programs/3axis-lines.events.txt.gz");
    let mut server = Server::start(
        &dir,
        &[
            "--config",
            &config(),
            "--machine",
            "atc-router",
            "--events",
            events.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    let mut lines = Vec::new();
    let first = client.read();
    lines.push(neutral(&first));
    let state = until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    lines.extend(state.iter().map(machsim_core::stream::encode_server));
    client.max_and_play();
    let rest = client.until_ended();
    lines.extend(rest.iter().map(machsim_core::stream::encode_server));
    lines
}

/// The `Hello` without what differs by design: `run` (the file as given), the controls of nothing, and `controllers`
/// (the idle server of these tests has the stand-in as its grblHAL, the reference server has what is built, which on
/// the CI runner is nothing).
fn neutral(message: &ServerMessage) -> String {
    let mut message = message.clone();
    if let ServerMessage::Hello {
        run, controllers, ..
    } = &mut message
    {
        *run = None;
        controllers.clear();
    }
    machsim_core::stream::encode_server(&message)
}

#[test]
fn c17_open_a_recording_gives_hello_and_the_run_of_a_server_started_with_the_flags() {
    let mut server = idle("s9-open-rec");
    let mut client = server.connect();
    client.read();
    client.send(&open_recording("atc-router", "3axis-lines.events.txt.gz"));
    let setup = recorded_setup(&mut client);
    let first = setup[0].clone();
    let ServerMessage::Hello {
        source,
        run,
        config,
        ..
    } = &first
    else {
        panic!("Open answers with Hello: {first:?}");
    };
    assert_eq!(*source, Source::Recorded);
    let run = run.clone().unwrap();
    assert_eq!(run.recording.as_deref(), Some("3axis-lines.events.txt.gz"));
    assert_eq!(config.machine.as_deref(), Some("atc-router"));
    let mut lines = vec![neutral(&first)];
    let state = &setup[1..];
    assert!(
        matches!(state.last(), Some(ServerMessage::State { playing: false, at_ns, .. }) if at_ns.0 == 0),
        "paused at 0: {state:?}"
    );
    lines.extend(state.iter().map(machsim_core::stream::encode_server));
    client.max_and_play();
    lines.extend(
        client
            .until_ended()
            .iter()
            .map(machsim_core::stream::encode_server),
    );
    assert_eq!(lines, reference_lines());
}

#[test]
fn c18_open_a_program_is_a_live_setup_without_a_firmware_until_start() {
    let mut server = idle("s9-open-prog");
    let mut client = server.connect();
    client.read();
    client.send(&open_program(
        "probe-router",
        "plate-at-job.nc",
        Some("probe-demo"),
    ));
    let out = until(&mut client, live_state(LiveState::Setup));
    let ServerMessage::Hello {
        source,
        run,
        live,
        job,
        ..
    } = &out[0]
    else {
        panic!("{out:?}");
    };
    assert_eq!(*source, Source::Live);
    assert_eq!(*live, Some(LiveState::Setup));
    assert_eq!(job.name.as_deref(), Some("probe-demo"));
    let run = run.clone().unwrap();
    assert_eq!(
        (run.controller, run.program.as_deref(), run.pace),
        (
            Some(ControllerId::Grblhal),
            Some("plate-at-job.nc"),
            Pace::RealTime
        )
    );
    assert_eq!(children(&server), 0, "no firmware before Start");
    client.send(&ClientMessage::Start);
    let started = until(&mut client, live_state(LiveState::Running));
    assert!(
        started
            .iter()
            .any(|m| matches!(m, ServerMessage::Reset { .. })),
        "{started:?}"
    );
    assert!(
        wait_children(&server, 1, 10),
        "the firmware runs after Start"
    );
}

fn expect_refused(client: &mut Client, message: &ClientMessage, field: &str) -> String {
    client.send(message);
    let out = until(client, is_error);
    let (code, text) = error_of(out.last().unwrap());
    assert_eq!(code, ErrorCode::Open, "{message:?}: {text}");
    assert!(
        text.starts_with(&format!("{field}: ")),
        "{message:?}: {text}"
    );
    text
}

#[test]
fn c19_a_refused_open_names_the_field_and_changes_nothing() {
    let mut server = idle("s9-refuse");
    let mut client = server.connect();
    client.read();
    client.send(&open_recording("hobby-router", "3axis-lines.events.txt.gz"));
    recorded_setup(&mut client);
    let rec = |machine: &str, name: &str| open_recording(machine, name);
    let both = ClientMessage::Open {
        machine: "hobby-router".to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: Some("grblhal-3axis.nc".to_owned()),
        recording: Some("3axis-lines.events.txt.gz".to_owned()),
        sender: None,
        pace: None,
        job: None,
        tools: None,
    };
    let neither = ClientMessage::Open {
        machine: "hobby-router".to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: None,
        recording: None,
        sender: None,
        pace: None,
        job: None,
        tools: None,
    };
    let mut no_controller = open_program("hobby-router", "grblhal-3axis.nc", None);
    if let ClientMessage::Open { controller, .. } = &mut no_controller {
        *controller = None;
    }
    let mut with_controller = rec("hobby-router", "3axis-lines.events.txt.gz");
    if let ClientMessage::Open { controller, .. } = &mut with_controller {
        *controller = Some(ControllerId::Grblhal);
    }
    expect_refused(
        &mut client,
        &rec("nothing-here", "3axis-lines.events.txt.gz"),
        "machine",
    );
    let text = expect_refused(
        &mut client,
        &rec("db:nothing-here", "3axis-lines.events.txt.gz"),
        "machine",
    );
    assert!(
        text.contains("is not in the machine database snapshot"),
        "{text}"
    );
    expect_refused(
        &mut client,
        &open_program("hobby-router", "missing.nc", None),
        "program",
    );
    expect_refused(&mut client, &both, "program");
    expect_refused(&mut client, &neither, "program");
    expect_refused(&mut client, &no_controller, "controller");
    expect_refused(&mut client, &with_controller, "controller");
    expect_refused(
        &mut client,
        &open_program("hobby-router", "sub/x.nc", None),
        "program",
    );
    expect_refused(
        &mut client,
        &rec("hobby-router", "missing.events.txt"),
        "recording",
    );
    // The old run is unchanged: the next Play gives its stream.
    client.max_and_play();
    let out = client.until_ended();
    let seen = crate::support::positions(&out);
    let wanted = crate::support::run("3axis-lines.events.txt.gz");
    assert!(!seen.is_empty());
    assert_eq!(
        seen.last().unwrap().0,
        wanted.events().last().unwrap().at().0
    );
}

#[test]
fn c19_a_setter_needs_grblhal() {
    let mut server = idle("s9-setter");
    let mut client = server.connect();
    client.read();
    let mut message = open_program("probe-router", "grblhal-3axis.nc", None);
    if let ClientMessage::Open { controller, .. } = &mut message {
        *controller = Some(ControllerId::Linuxcnc);
    }
    let text = expect_refused(&mut client, &message, "controller");
    assert!(!text.is_empty());
}

#[test]
fn c20_open_refuses_while_the_run_runs_and_ends_the_old_firmware_after_a_valid_open() {
    let mut server = idle("s9-running");
    let mut client = server.connect();
    client.read();
    client.send(&open_program(
        "hobby-router",
        fixture("long-wait.nc").to_str().unwrap(),
        None,
    ));
    until(&mut client, live_state(LiveState::Setup));
    client.send(&ClientMessage::Start);
    until(&mut client, live_state(LiveState::Running));
    assert!(wait_children(&server, 1, 10));
    client.send(&open_recording("hobby-router", "3axis-lines.events.txt.gz"));
    let out = until(&mut client, is_error);
    let (code, text) = error_of(out.last().unwrap());
    assert_eq!(code, ErrorCode::Running, "{text}");
    assert_eq!(text, "stop the run to change the setup");
    assert_eq!(children(&server), 1, "the run goes on");
    client.send(&ClientMessage::Stop);
    until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    client.send(&open_recording("hobby-router", "3axis-lines.events.txt.gz"));
    let out = recorded_setup(&mut client);
    assert!(
        matches!(
            out[0],
            ServerMessage::Hello {
                source: Source::Recorded,
                ..
            }
        ),
        "{out:?}"
    );
    assert!(
        wait_children(&server, 0, 5),
        "the old firmware is gone within 5 s"
    );
}

#[test]
fn c21_an_idle_server_survives_a_firmware_that_dies_and_says_so() {
    let mut server = idle("s9-dies");
    let mut client = server.connect();
    client.read();
    client.send(&open_program(
        "hobby-router",
        fixture("dies-late.nc").to_str().unwrap(),
        None,
    ));
    until(&mut client, live_state(LiveState::Setup));
    client.send(&ClientMessage::Start);
    let out = until(&mut client, is_error);
    assert_eq!(
        error_of(out.last().unwrap()).0,
        ErrorCode::Failed,
        "{out:?}"
    );
    let ServerMessage::Hello { source, run, .. } = client.read() else {
        panic!("a Hello follows the Error");
    };
    assert_eq!((source, run), (Source::None, None));
    assert!(
        server.child.try_wait().unwrap().is_none(),
        "the server keeps running"
    );
    client.send(&open_recording("hobby-router", "3axis-lines.events.txt.gz"));
    assert!(matches!(
        recorded_setup(&mut client)[0],
        ServerMessage::Hello {
            source: Source::Recorded,
            ..
        }
    ));
}

#[test]
fn c21_a_server_started_with_live_exits_as_before() {
    let dir = scratch("s9-dies-live");
    let mut server = Server::live(&dir, "dies-late.nc", &stand_in());
    let mut client = server.connect();
    client.read();
    client.send(&ClientMessage::Start);
    let out = until(&mut client, is_error);
    assert_eq!(error_of(out.last().unwrap()).0, ErrorCode::Failed);
    let (status, _) = server.wait(20);
    assert!(!status.success());
}

fn edited_stock(hello: &ServerMessage) -> machsim_core::job::JobValues {
    let ServerMessage::Hello { job, .. } = hello else {
        panic!()
    };
    let mut values = job.values.clone();
    let stock = values.stock.as_mut().unwrap();
    stock.x = machsim_core::Mm(stock.x.0 + 11.0);
    values
}

#[test]
fn c22_open_without_a_job_keeps_the_edited_job_and_with_a_job_loads_it() {
    let mut server = idle("s9-job");
    let mut client = server.connect();
    client.read();
    client.send(&open_recording("hobby-router", "3axis-lines.events.txt.gz"));
    let first = recorded_setup(&mut client).remove(0);
    let values = edited_stock(&first);
    client.send(&ClientMessage::SetJob {
        job: values.clone(),
    });
    let out = recorded_setup(&mut client);
    let ServerMessage::Hello { job, .. } = &out[0] else {
        panic!("{out:?}");
    };
    assert!(job.dirty);
    client.send(&open_recording("atc-router", "3axis-lines.events.txt.gz"));
    let out = recorded_setup(&mut client);
    let ServerMessage::Hello { job, config, .. } = &out[0] else {
        panic!("{out:?}");
    };
    assert_eq!(config.machine.as_deref(), Some("atc-router"));
    assert!(
        job.dirty,
        "the edited job is kept and applied to the new setup"
    );
    assert_eq!(
        job.values.stock.as_ref().unwrap().x,
        values.stock.as_ref().unwrap().x
    );
    client.send(&ClientMessage::Open {
        machine: "hobby-router".to_owned(),
        controller: None,
        program: None,
        recording: Some("3axis-lines.events.txt.gz".to_owned()),
        sender: None,
        pace: None,
        job: Some("pine-sign".to_owned()),
        tools: None,
    });
    let out = recorded_setup(&mut client);
    let ServerMessage::Hello { job, .. } = &out[0] else {
        panic!("{out:?}");
    };
    assert_eq!((job.name.as_deref(), job.dirty), (Some("pine-sign"), false));
}

#[test]
fn c23_open_a_catalog_machine_names_it_in_config_and_maps_it() {
    let mut server = idle("s9-db");
    let mut client = server.connect();
    client.read();
    client.send(&open_recording(
        "db:sienci-longmill-mk2-30x30",
        "3axis-lines.events.txt.gz",
    ));
    let ServerMessage::Hello {
        config,
        machine,
        machine_facts,
        ..
    } = recorded_setup(&mut client).remove(0)
    else {
        panic!()
    };
    assert_eq!(
        config.machine.as_deref(),
        Some("db:sienci-longmill-mk2-30x30")
    );
    assert_eq!(
        (machine.axes[0].max.0, machine.axes[1].max.0),
        (810.0, 855.0)
    );
    assert!(machine_facts.is_some());
}

#[test]
fn s2vw2_c26_open_a_sender_starts_the_controller_and_binds_the_address() {
    let mut server = idle("s9-sender");
    let mut client = server.connect();
    client.read();
    let request = SenderRequest {
        tcp: Some("127.0.0.1:0".to_owned()),
        pty: false,
        open_to_network: false,
    };
    client.send(&ClientMessage::Open {
        machine: "probe-router".to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: None,
        recording: None,
        sender: Some(request.clone()),
        pace: None,
        job: Some("probe-demo".to_owned()),
        tools: None,
    });
    let out = until(&mut client, live_state(LiveState::Setup));
    let ServerMessage::Hello {
        run,
        sender,
        source,
        ..
    } = &out[0]
    else {
        panic!("{out:?}");
    };
    assert_eq!(*source, Source::Live);
    let run = run.clone().unwrap();
    assert_eq!(
        (run.sender, run.program, run.recording),
        (Some(request), None, None)
    );
    let sender = sender.clone().unwrap();
    assert!(sender.tcp.is_some_and(|tcp| tcp.starts_with("127.0.0.1:")));
    assert!(
        wait_children(&server, 1, 10),
        "the controller is on without Start"
    );
}

#[test]
fn s2vw2_c27_a_sender_request_that_cannot_be_served_is_refused_with_its_field() {
    let mut server = idle("s9-sender-bad");
    let mut client = server.connect();
    client.read();
    let sender = |tcp: &str, open: bool| ClientMessage::Open {
        machine: "hobby-router".to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: None,
        recording: None,
        sender: Some(SenderRequest {
            tcp: Some(tcp.to_owned()),
            pty: false,
            open_to_network: open,
        }),
        pace: None,
        job: None,
        tools: None,
    };
    let text = expect_refused(&mut client, &sender("0.0.0.0:0", false), "sender");
    assert!(text.contains("not a loopback address"), "{text}");
    expect_refused(&mut client, &sender("nonsense", false), "sender");
    // A taken port.
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let text = expect_refused(
        &mut client,
        &sender(&format!("127.0.0.1:{port}"), false),
        "sender",
    );
    assert!(text.contains("taken"), "{text}");
    let mut with_program = sender("127.0.0.1:0", false);
    if let ClientMessage::Open { program, .. } = &mut with_program {
        *program = Some("grblhal-3axis.nc".to_owned());
    }
    expect_refused(&mut client, &with_program, "sender");
    let mut linuxcnc = sender("127.0.0.1:0", false);
    if let ClientMessage::Open { controller, .. } = &mut linuxcnc {
        *controller = Some(ControllerId::Linuxcnc);
    }
    expect_refused(&mut client, &linuxcnc, "controller");
    let mut missing = sender("127.0.0.1:0", false);
    if let ClientMessage::Open { controller, .. } = &mut missing {
        *controller = None;
    }
    expect_refused(&mut client, &missing, "controller");
    // The idle server is unchanged: nothing runs.
    assert_eq!(children(&server), 0);
}

#[test]
fn z7h6_a_catalog_machine_runs_on_another_controller_than_its_own() {
    // Frage z7h6, answer A: the AltMill (grblhal) on LinuxCNC; the twelve `$` lines go to grblHAL only.
    let dir = scratch("s9-z7h6");
    let firmware = root().join("tests/stand-in/linuxcnc/linuxcnc-env.sh");
    let mut server = Server::start(
        &dir,
        &[
            "--config",
            &config(),
            "--controller",
            "linuxcnc",
            "--firmware",
            firmware.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    client.read();
    client.send(&ClientMessage::Open {
        machine: "db:sienci-altmill-4x8".to_owned(),
        controller: Some(ControllerId::Linuxcnc),
        program: Some("grblhal-3axis.nc".to_owned()),
        recording: None,
        sender: None,
        pace: None,
        job: None,
        tools: None,
    });
    let out = until(&mut client, live_state(LiveState::Setup));
    let ServerMessage::Hello {
        source,
        run,
        config,
        ..
    } = &out[0]
    else {
        panic!("{out:?}");
    };
    assert_eq!(*source, Source::Live);
    assert_eq!(
        run.as_ref().unwrap().controller,
        Some(ControllerId::Linuxcnc)
    );
    assert_eq!(config.machine.as_deref(), Some("db:sienci-altmill-4x8"));
}
