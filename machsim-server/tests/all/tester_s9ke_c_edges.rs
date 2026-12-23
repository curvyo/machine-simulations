//! Edge tests of spec s9ke part C on the server: a `Configure` the server refuses keeps the old run, an `Open` with an
//! unknown program on a live run keeps it too, a laser and a mill and back, catalog ids and a variant combination by
//! `Configure`. Black box; the recorded runs use the w51j fixture, the live run the grblHAL stand-in.

use std::time::Duration;

use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage};

use crate::support::{Server, fixture, root, scratch};
use crate::tester_2vw2_support::{Srv, start as start_live};

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn configure(machine: &str) -> ClientMessage {
    ClientMessage::Configure {
        machine: Some(machine.to_owned()),
        tools: None,
        material: None,
        job: None,
    }
}

/// Reads until `done` accepts a message, up to `count` messages; the messages read are returned.
fn read_until(
    client: &mut crate::support::Client,
    count: usize,
    done: impl Fn(&ServerMessage) -> bool,
) -> Vec<ServerMessage> {
    let mut seen = Vec::new();
    for _ in 0..count {
        match client.read_within(secs(5)) {
            Some(message) => {
                let stop = done(&message);
                seen.push(message);
                if stop {
                    break;
                }
            }
            None => break,
        }
    }
    seen
}

/// A recorded run whose machine files are the repository's `config` folder (the server's default is `config` in the cwd).
fn recorded_run(name: &str) -> Server {
    let config = root().join("config");
    let events = fixture("3axis-lines.events.txt.gz");
    Server::start(
        &scratch(name),
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
        ],
    )
}

fn config_machine(message: &ServerMessage) -> Option<String> {
    match message {
        ServerMessage::Hello { config, .. } => config.machine.clone(),
        _ => None,
    }
}

/// A `Configure` that names no known machine is refused with `Error config` at the switch, and the run before still plays
/// (its positions come after `Play`, and no new `Hello` is sent).
#[test]
fn e01_a_configure_the_server_refuses_keeps_the_old_run() {
    let mut srv = recorded_run("e01");
    let mut client = srv.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    client.send(&configure("no-such-machine"));
    let answer = read_until(&mut client, 400, |m| {
        matches!(m, ServerMessage::Error { .. })
    });
    assert!(
        matches!(
            answer.last(),
            Some(ServerMessage::Error {
                code: ErrorCode::Config,
                ..
            })
        ),
        "Error config for an unknown machine: {answer:?}"
    );
    client.max_and_play();
    let played = read_until(&mut client, 400, |m| {
        matches!(m, ServerMessage::Position { .. })
    });
    assert!(
        played
            .iter()
            .any(|m| matches!(m, ServerMessage::Position { .. })),
        "the old run plays on"
    );
}

/// A laser and a mill and back: two `Configure`s, each answered by a `Hello` with the machine it names.
#[test]
fn e02_a_laser_and_back_are_two_configures_each_answered_with_its_machine() {
    let mut srv = recorded_run("e02");
    let mut client = srv.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    client.send(&configure("diode-laser-10w"));
    let to_laser = read_until(&mut client, 20, |m| {
        matches!(m, ServerMessage::Hello { .. })
    });
    assert_eq!(
        config_machine(to_laser.last().unwrap()).as_deref(),
        Some("diode-laser-10w"),
        "the laser: {to_laser:?}"
    );
    client.send(&configure("hobby-router"));
    let back = read_until(&mut client, 20, |m| {
        matches!(m, ServerMessage::Hello { .. })
    });
    assert_eq!(
        config_machine(back.last().unwrap()).as_deref(),
        Some("hobby-router"),
        "the mill again: {back:?}"
    );
}

/// Catalog ids by `Configure`: a `db:` entry, then a variant combination of another entry (95sn criterion 21's `db:` form).
#[test]
fn e03_catalog_ids_and_a_variant_combination_work_by_configure() {
    let mut srv = recorded_run("e03");
    let mut client = srv.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    client.send(&configure("db:sienci-longmill-mk2-30x30"));
    let longmill = read_until(&mut client, 20, |m| {
        matches!(m, ServerMessage::Hello { .. })
    });
    assert_eq!(
        config_machine(longmill.last().unwrap()).as_deref(),
        Some("db:sienci-longmill-mk2-30x30"),
        "{longmill:?}"
    );
    client.send(&configure("db:ortur-laser-master-3--lu2-10a--y-850"));
    let ortur = read_until(&mut client, 20, |m| {
        matches!(m, ServerMessage::Hello { .. })
    });
    assert_eq!(
        config_machine(ortur.last().unwrap()).as_deref(),
        Some("db:ortur-laser-master-3--lu2-10a--y-850"),
        "{ortur:?}"
    );
}

/// A live run on grblHAL and an `Open` with a program that is not in `programs/` (a switch the server refuses): `Error open`,
/// the run is still there, and Start runs the old program.
#[test]
fn e04_an_open_with_an_unknown_program_keeps_the_live_run() {
    let program = fixture_path("grblhal-3axis.nc");
    let srv: Srv = start_live(
        "s9ce04",
        &[
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--gcode",
            program.as_str(),
        ],
    );
    let mut st = srv.stream();
    st.hello();
    st.send(&ClientMessage::Open {
        machine: "hobby-router".to_owned(),
        controller: Some(machsim_core::stream::ControllerId::Grblhal),
        program: Some("no-such.nc".to_owned()),
        recording: None,
        sender: None,
        pace: None,
        job: None,
        tools: None,
    });
    let error = st
        .find(secs(30), |v| v["t"] == "Error")
        .expect("Error for the refused Open");
    assert_eq!(error["code"], "open", "{error}");
    st.send(&ClientMessage::Start);
    let running = st.find(secs(60), |v| {
        v["t"] == "LiveState" && v["state"] == "running"
    });
    assert!(running.is_some(), "the old run starts after the refusal");
}

fn fixture_path(name: &str) -> String {
    fixture(name).to_str().unwrap().to_owned()
}
