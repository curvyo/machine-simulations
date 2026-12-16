//! Review findings on `Open` (spec s9ke part B, 2vw2 part B): a sender address the server holds itself is taken over, a
//! refused `Open` changes nothing, an `Open` keeps the job values of the machine in use and loads a job as its file has it.

use machsim_core::stream::{ClientMessage, ControllerId, LiveState, SenderRequest, ServerMessage};

use crate::sender_2vw2::Sender;
use crate::support::{Client, Server, root, scratch, stand_in};

fn idle(name: &str) -> Server {
    let config = root().join("config").display().to_string();
    let firmware = stand_in();
    Server::start(
        &scratch(name),
        &[
            "--config",
            &config,
            "--firmware",
            firmware.to_str().unwrap(),
        ],
    )
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn open_sender(machine: &str, tcp: &str, pty: bool, job: Option<&str>) -> ClientMessage {
    ClientMessage::Open {
        machine: machine.to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: None,
        recording: None,
        sender: Some(SenderRequest {
            tcp: Some(tcp.to_owned()),
            pty,
            open_to_network: false,
        }),
        pace: None,
        job: job.map(str::to_owned),
    }
}

fn open_program(machine: &str, job: Option<&str>) -> ClientMessage {
    ClientMessage::Open {
        machine: machine.to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: Some("plate-at-job.nc".to_owned()),
        recording: None,
        sender: None,
        pace: None,
        job: job.map(str::to_owned),
    }
}

/// The messages up to the `LiveState` of `state` or the first `Error`; the `Hello` of the new setup is among them.
fn setup(client: &mut Client) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    loop {
        let message = client.read();
        let end = matches!(
            message,
            ServerMessage::LiveState {
                state: LiveState::Setup,
                ..
            } | ServerMessage::Error { .. }
        );
        out.push(message);
        if end {
            return out;
        }
    }
}

fn hello(messages: &[ServerMessage]) -> &ServerMessage {
    messages
        .iter()
        .find(|message| matches!(message, ServerMessage::Hello { .. }))
        .unwrap_or_else(|| panic!("no Hello: {messages:?}"))
}

/// A sender that connects gets the controller, not "controller is off".
fn assert_on(address: &str) {
    let mut sender = Sender::connect(address);
    sender.write("?");
    let status = sender.read_until(">\r\n");
    assert!(status.contains("<Idle|MPos:"), "{status}");
}

#[test]
fn open_on_the_address_the_old_sender_run_holds_keeps_the_port_on() {
    let mut server = idle("s9r-same");
    let mut client = server.connect();
    client.read();
    let address = format!("127.0.0.1:{}", free_port());
    for machine in ["hobby-router", "probe-router", "hobby-router"] {
        client.send(&open_sender(machine, &address, false, None));
        let out = setup(&mut client);
        assert!(
            !matches!(out.last(), Some(ServerMessage::Error { .. })),
            "{out:?}"
        );
        assert_on(&address);
    }
}

#[test]
fn open_on_the_held_address_with_another_pty_choice_takes_the_address_over() {
    let mut server = idle("s9r-pty");
    let mut client = server.connect();
    client.read();
    let address = format!("127.0.0.1:{}", free_port());
    for pty in [false, true, false] {
        client.send(&open_sender("hobby-router", &address, pty, None));
        let out = setup(&mut client);
        assert!(
            !matches!(out.last(), Some(ServerMessage::Error { .. })),
            "pty {pty}: {out:?}"
        );
        assert_on(&address);
    }
}

#[test]
fn a_refused_open_on_the_held_address_leaves_the_run_on() {
    let mut server = idle("s9r-refused");
    let mut client = server.connect();
    client.read();
    let address = format!("127.0.0.1:{}", free_port());
    client.send(&open_sender("hobby-router", &address, false, None));
    setup(&mut client);
    client.send(&open_sender(
        "hobby-router",
        &address,
        false,
        Some("no-such-job"),
    ));
    let out = setup(&mut client);
    assert!(
        matches!(out.last(), Some(ServerMessage::Error { .. })),
        "{out:?}"
    );
    assert_on(&address);
}

#[test]
fn open_of_the_machine_in_use_keeps_the_values_the_job_placed() {
    let mut server = idle("s9r-keep");
    let mut client = server.connect();
    client.read();
    client.send(&open_program("probe-router", Some("probe-demo")));
    let first = setup(&mut client);
    let ServerMessage::Hello { job: before, .. } = hello(&first) else {
        unreachable!()
    };
    assert!(!before.dirty, "{before:?}");
    client.send(&open_program("probe-router", None));
    let second = setup(&mut client);
    let ServerMessage::Hello { job: after, .. } = hello(&second) else {
        unreachable!()
    };
    assert!(!after.dirty, "the job is not edited: {after:?}");
    assert_eq!(after.values.plate, before.values.plate);
    assert_eq!(after.values.setter, before.values.setter);
}

#[test]
fn open_with_a_job_loads_it_as_its_file_has_it_whatever_was_configured_before() {
    let mut server = idle("s9r-names");
    let mut client = server.connect();
    client.read();
    client.send(&open_program("probe-router", None));
    setup(&mut client);
    client.send(&ClientMessage::Configure {
        machine: None,
        tools: Some("hobby-tools".to_owned()),
        material: None,
        job: None,
    });
    setup(&mut client);
    client.send(&open_program("probe-router", Some("probe-demo")));
    let out = setup(&mut client);
    let ServerMessage::Hello { config, .. } = hello(&out) else {
        unreachable!()
    };
    assert_eq!(config.tools.as_deref(), Some("probe-tools"), "{config:?}");
}

/// The firmware processes that are children of the server.
fn firmware_children(server: &Server) -> usize {
    let out = std::process::Command::new("pgrep")
        .args(["-P", &server.child.id().to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).lines().count()
}

#[test]
fn an_open_that_changes_the_pty_choice_and_cannot_bind_leaves_the_old_firmware_on() {
    let mut server = idle("s9r-pty-fail");
    let mut client = server.connect();
    client.read();
    let address = format!("127.0.0.1:{}", free_port());
    client.send(&open_sender("hobby-router", &address, false, None));
    setup(&mut client);
    assert_eq!(firmware_children(&server), 1);
    // Someone else takes the address the moment the server lets go of it, and keeps it past the server's patience.
    let (done, stop) = {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = std::sync::Arc::clone(&stop);
        let address = address.clone();
        let thread = std::thread::spawn(move || {
            let listener = loop {
                if let Ok(listener) = std::net::TcpListener::bind(&address) {
                    break listener;
                }
            };
            while !flag.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            drop(listener);
        });
        (thread, stop)
    };
    client.send(&open_sender("hobby-router", &address, true, None));
    let out = setup(&mut client);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    done.join().unwrap();
    assert!(
        matches!(out.last(), Some(ServerMessage::Error { .. })),
        "{out:?}"
    );
    assert_eq!(
        firmware_children(&server),
        1,
        "a refused Open leaves the run on (s9ke criterion 19)"
    );
}
