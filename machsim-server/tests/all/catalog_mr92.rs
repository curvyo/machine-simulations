//! Spec mr92 part A criteria 2, 4, 8 and 11 for the binary, with a socket client: the Volksfräse VF1 runs, a placeholder
//! starts nothing, the names of combinations and their errors, the stand-in line of a controller without a simulator.

use std::path::{Path, PathBuf};

use machsim_core::Mm;
use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage};

use crate::support::{Client, Server, fixture, root, scratch};

fn config_copy(name: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    (dir, config)
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

fn recorded(name: &str, extra: &[&str]) -> Server {
    let (dir, config) = config_copy(name);
    let events = fixture("3axis-lines.events.txt.gz");
    let mut args = vec![
        "--events",
        events.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
    ];
    args.extend(extra);
    Server::start(&dir, &args)
}

/// Reads `Hello` (the `Program` lines and the `Catalog` follow).
fn hello_of(client: &mut Client) -> ServerMessage {
    client.keep_catalog();
    let hello = client.read();
    assert!(matches!(hello, ServerMessage::Hello { .. }), "{hello:?}");
    hello
}

fn refused(args: &[&str], text: &str) {
    let (dir, config) = config_copy("mr92-refused");
    let events = fixture("3axis-lines.events.txt.gz");
    let mut all = vec!["--events", events.to_str().unwrap()];
    all.extend(args);
    all.extend(["--config", config.to_str().unwrap()]);
    let mut server = Server::start(&dir, &all);
    let (status, stderr) = server.wait(30);
    assert!(!status.success(), "{args:?}");
    assert!(stderr.contains(text), "{stderr}");
    assert!(!dir.join("s.sock").exists(), "{args:?}");
}

#[test]
fn c8_the_volksfraese_vf1_plays_a_recording_to_ended_with_its_travel() {
    let mut server = recorded("mr92-c8", &["--machine", "db:unclephil-volksfraese-vf1"]);
    let mut client = server.connect();
    let ServerMessage::Hello {
        machine,
        config,
        machine_facts,
        ..
    } = hello_of(&mut client)
    else {
        unreachable!()
    };
    let travel = |axis: usize| (machine.axes[axis].min, machine.axes[axis].max);
    assert_eq!(travel(0), (Mm(0.0), Mm(560.0)));
    assert_eq!(travel(1), (Mm(0.0), Mm(910.0)));
    assert_eq!(travel(2), (Mm(-145.0), Mm(0.0)));
    assert_eq!(
        config.machine.as_deref(),
        Some("db:unclephil-volksfraese-vf1")
    );
    let facts = machine_facts.unwrap();
    assert_eq!(facts.id, "db:unclephil-volksfraese-vf1");
    client.max_and_play();
    assert!(matches!(
        client.until_ended().last(),
        Some(ServerMessage::Ended { .. })
    ));
}

#[test]
fn c4_an_entry_with_variants_runs_as_its_default_combination_and_says_so() {
    let mut server = recorded("mr92-c4", &["--machine", "db:ortur-laser-master-3"]);
    let mut client = server.connect();
    let ServerMessage::Hello {
        machine, config, ..
    } = hello_of(&mut client)
    else {
        unreachable!()
    };
    assert_eq!(
        config.machine.as_deref(),
        Some("db:ortur-laser-master-3--lu2-10a--none")
    );
    assert_eq!(
        (machine.axes[0].max, machine.axes[1].max),
        (Mm(400.0), Mm(400.0))
    );
    drop(client);
    let mut wide = recorded(
        "mr92-c4b",
        &["--machine", "db:ortur-laser-master-3--lu2-10a--y-850"],
    );
    let mut client = wide.connect();
    let ServerMessage::Hello { machine, .. } = hello_of(&mut client) else {
        unreachable!()
    };
    assert_eq!(machine.axes[1].max, Mm(850.0));
}

#[test]
fn c4_a_saved_job_carries_the_full_combination_name() {
    let (dir, config) = config_copy("mr92-c4-job");
    let events = fixture("3axis-lines.events.txt.gz");
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--machine",
            "db:ortur-laser-master-3",
        ],
    );
    let mut client = server.connect();
    hello_of(&mut client);
    client.send(&ClientMessage::SaveJob {
        name: "ortur".to_owned(),
    });
    loop {
        match client.read() {
            ServerMessage::Job { .. } => break,
            ServerMessage::Error { text, .. } => panic!("{text}"),
            _ => {}
        }
    }
    let saved = std::fs::read_to_string(config.join("jobs/ortur.toml")).unwrap();
    assert!(
        saved.contains("machine = \"db:ortur-laser-master-3--lu2-10a--none\""),
        "{saved}"
    );
}

#[test]
fn c2_and_c4_wrong_names_start_nothing_with_the_texts_of_the_spec() {
    let note = "No vendor document names the controller firmware; the work area differs by module (498 x 319 mm for 40W, 498 x 330 mm for 20W), so it is left out.";
    refused(
        &["--machine", "db:xtool-s1"],
        &format!("db:xtool-s1 is known but not yet described in the machine database: {note}"),
    );
    refused(
        &["--machine", "db:ortur-laser-master-3--lu9--none"],
        "ortur-laser-master-3 has no variant `lu9` on axis `module` (lu2-10a, lu3-20a, lu3-40a-40w, lu3-40a-20w, lr4-1a, lr4-2b)",
    );
    refused(
        &["--machine", "db:ortur-laser-master-3--lu2-10a"],
        "ortur-laser-master-3 has 2 variant axes (module, extension); name one variant of each",
    );
    refused(
        &["--machine", "db:sienci-altmill-4x8--big"],
        "sienci-altmill-4x8 has 0 variant axes",
    );
    refused(
        &["--machine", "db:ortur-laser-master-3--lu3-20a--y-850"],
        "the work area of this combination is not known",
    );
}

#[test]
fn c2_configure_a_placeholder_is_an_error_and_the_old_machine_keeps_running() {
    let mut server = recorded("mr92-c2", &[]);
    let mut client = server.connect();
    hello_of(&mut client);
    client.send(&ClientMessage::Configure {
        machine: Some("db:xtool-s1".to_owned()),
        tools: None,
        material: None,
        job: None,
    });
    loop {
        match client.read() {
            ServerMessage::Error { code, text } => {
                assert_eq!(code, ErrorCode::Config);
                assert!(
                    text.starts_with(
                        "db:xtool-s1 is known but not yet described in the machine database: "
                    ),
                    "{text}"
                );
                break;
            }
            ServerMessage::Hello { .. } => panic!("a placeholder restarted the run"),
            _ => {}
        }
    }
    client.max_and_play();
    assert!(matches!(
        client.until_ended().last(),
        Some(ServerMessage::Ended { .. })
    ));
}

#[test]
fn c11_a_redline_machine_runs_and_hello_carries_the_stand_in_line() {
    let mut server = recorded("mr92-c11", &["--machine", "db:onefinity-elite-foreman"]);
    let mut client = server.connect();
    let ServerMessage::Hello {
        machine_facts,
        machine,
        ..
    } = hello_of(&mut client)
    else {
        unreachable!()
    };
    assert_eq!(machine.axes[0].max, Mm(1245.0));
    assert_eq!(
        machine_facts.unwrap().stand_in_line.as_deref(),
        Some("Redline CNC controller, simulated with grblHAL (no simulator for redline)")
    );
    client.max_and_play();
    assert!(matches!(
        client.until_ended().last(),
        Some(ServerMessage::Ended { .. })
    ));
}
