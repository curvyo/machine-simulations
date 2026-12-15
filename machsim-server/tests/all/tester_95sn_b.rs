//! Black-box acceptance tests of spec 95sn part B for `machsim-server` (criteria 12 to 15, 18 and 20 of the server
//! side) and its edges: `db:<id>` names, the `Catalog` message, the setup lines of a live run, the refusals, the
//! stream format 7 against an older `Hello`. Expected values are the spec's and the snapshot's, written by hand.

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use machsim_core::Mm;
use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage, decode_server, encode_server};

use crate::support::{Client, Server, fixture, root, scratch, stand_in};

const SNAPSHOT: &str = "a8e705bb07ca36c5ee27db0b011db4afbdaf98e9";

/// The twelve derived setup lines of the `AltMill` 4x8 (criterion 8), in order.
const ALTMILL_LINES: [&str; 12] = [
    "$100=250.000",
    "$101=250.000",
    "$102=250.000",
    "$110=25000.000",
    "$111=25000.000",
    "$112=1000.000",
    "$120=500.000",
    "$121=500.000",
    "$122=200.000",
    "$130=1265.000",
    "$131=2460.000",
    "$132=210.000",
];

fn events() -> String {
    fixture("3axis-lines.events.txt.gz")
        .to_str()
        .unwrap()
        .to_owned()
}

fn gcode() -> String {
    fixture("grblhal-3axis.nc").to_str().unwrap().to_owned()
}

fn repo_config() -> PathBuf {
    root().join("config")
}

/// Copies a directory tree.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// A copy of the repository's `config/` below `dir`, which the test may change.
fn copy_config(dir: &Path) -> PathBuf {
    let target = dir.join("config");
    copy_dir(&repo_config(), &target);
    target
}

/// Messages up to and including the next `State`.
fn until_state(client: &mut Client) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    loop {
        let message = client.read();
        let done = matches!(message, ServerMessage::State { .. });
        out.push(message);
        if done {
            return out;
        }
    }
}

/// Connects to a server's socket without the test client, so that the raw line can be read.
fn raw_hello(server: &Server) -> String {
    let end = Instant::now() + Duration::from_secs(30);
    let stream = loop {
        if let Ok(stream) = UnixStream::connect(&server.socket) {
            break stream;
        }
        assert!(Instant::now() < end, "the server never listened");
        std::thread::sleep(Duration::from_millis(20));
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    line
}

fn hello_fields(
    out: &[ServerMessage],
) -> (&Option<String>, &Option<machsim_core::stream::MachineFacts>) {
    let hello = out
        .iter()
        .find(|m| matches!(m, ServerMessage::Hello { .. }))
        .expect("a Hello");
    match hello {
        ServerMessage::Hello {
            config,
            machine_facts,
            ..
        } => (&config.machine, machine_facts),
        other => panic!("not a Hello: {other:?}"),
    }
}

#[test]
fn c12_the_altmill_run_has_its_travel_facts_and_a_catalog_after_hello_only_once() {
    let ev = events();
    let mut server = Server::start(
        &scratch("t95-c12"),
        &["--events", &ev, "--machine", "db:sienci-altmill-4x8"],
    );
    let mut client = server.connect();
    client.keep_catalog();
    let out = until_state(&mut client);
    let ServerMessage::Hello {
        config,
        machine,
        machine_facts,
        ..
    } = &out[0]
    else {
        panic!("not a Hello: {:?}", out[0]);
    };
    assert_eq!(config.machine.as_deref(), Some("db:sienci-altmill-4x8"));
    assert_eq!(machine.axes[0].min, Mm(0.0));
    assert_eq!(machine.axes[0].max, Mm(1265.0));
    assert_eq!(machine.axes[1].max, Mm(2460.0));
    assert_eq!(machine.axes[2].min, Mm(-210.0));
    assert_eq!(machine.axes[2].max, Mm(0.0));
    let facts = machine_facts
        .as_ref()
        .expect("the facts of a database machine");
    assert_eq!(facts.id, "db:sienci-altmill-4x8");
    assert_eq!(
        facts.stand_in_line, None,
        "a grblhal machine has no stand-in line"
    );
    let travel = facts
        .facts
        .iter()
        .find(|row| row.key == "travel_x")
        .unwrap();
    assert!(travel.value.contains("1265"), "{}", travel.value);
    let catalogs: Vec<usize> = out
        .iter()
        .enumerate()
        .filter(|(_, m)| matches!(m, ServerMessage::Catalog { .. }))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(catalogs.len(), 1, "one Catalog after the first Hello");
    assert!(catalogs[0] > 0, "after Hello");
    let ServerMessage::Catalog { snapshot, entries } = &out[catalogs[0]] else {
        unreachable!()
    };
    assert_eq!(entries.len(), 23);
    assert_eq!(snapshot.commit, SNAPSHOT);
    assert_eq!(snapshot.date, "2026-12-14");
    let altmill = entries
        .iter()
        .find(|e| e.id == "db:sienci-altmill-4x8")
        .expect("the AltMill entry");
    assert_eq!(
        altmill.facts, facts.facts,
        "the entry's facts equal Hello.machine_facts"
    );
    // A Configure sends a new Hello but not a new Catalog.
    client.send(&ClientMessage::Configure {
        job: None,
        machine: Some("db:sienci-altmill-4x8".to_owned()),
        tools: None,
        material: None,
    });
    let again = until_state(&mut client);
    assert!(
        again
            .iter()
            .all(|m| !matches!(m, ServerMessage::Catalog { .. })),
        "no second Catalog after a Configure"
    );
}

#[test]
fn c13_configure_switches_between_database_and_files_and_refuses_bad_names_and_lasers() {
    let ev = events();
    let config = repo_config();
    let config_str = config.to_str().unwrap();
    let mut server = Server::start(
        &scratch("t95-c13"),
        &["--events", &ev, "--config", config_str],
    );
    let mut client = server.connect();
    client.keep_catalog();
    until_state(&mut client);

    client.send(&ClientMessage::Configure {
        job: None,
        machine: Some("db:sainsmart-genmitsu-3018-prover-v2".to_owned()),
        tools: None,
        material: None,
    });
    let out = until_state(&mut client);
    let (name, facts) = hello_fields(&out);
    assert_eq!(
        name.as_deref(),
        Some("db:sainsmart-genmitsu-3018-prover-v2")
    );
    assert!(facts.is_some(), "the database machine has facts");
    assert!(
        out.iter().any(|m| matches!(m, ServerMessage::Reset { .. })),
        "the run restarts"
    );

    for (machine, words) in [
        (
            "db:nothing-here",
            vec!["db:nothing-here is not in the machine database snapshot"],
        ),
        (
            "db:xtool-d1-pro",
            vec!["db:xtool-d1-pro is a laser", "issue #71"],
        ),
    ] {
        client.send(&ClientMessage::Configure {
            job: None,
            machine: Some(machine.to_owned()),
            tools: None,
            material: None,
        });
        let ServerMessage::Error { code, text } = client.read() else {
            panic!("{machine}: not an Error");
        };
        assert_eq!(code, ErrorCode::Config, "{machine}");
        for word in words {
            assert!(text.contains(word), "{machine}: {text}");
        }
    }

    // Back to a machine file: no facts. Then the database again.
    client.send(&ClientMessage::Configure {
        job: None,
        machine: Some("atc-router".to_owned()),
        tools: None,
        material: None,
    });
    let out = until_state(&mut client);
    let (name, facts) = hello_fields(&out);
    assert_eq!(name.as_deref(), Some("atc-router"));
    assert!(facts.is_none(), "a machine file has no machine_facts");
    client.send(&ClientMessage::Configure {
        job: None,
        machine: Some("db:sienci-altmill-4x8".to_owned()),
        tools: None,
        material: None,
    });
    let out = until_state(&mut client);
    let (name, facts) = hello_fields(&out);
    assert_eq!(name.as_deref(), Some("db:sienci-altmill-4x8"));
    assert_eq!(
        facts.as_ref().map(|f| f.id.as_str()),
        Some("db:sienci-altmill-4x8")
    );
    // The run plays on after the refusals.
    client.send(&ClientMessage::Seek { at_ns: 0 });
    until_state(&mut client);
    client.max_and_play();
    let ended = client.until_ended();
    assert!(matches!(ended.last(), Some(ServerMessage::Ended { .. })));
}

#[test]
fn c14_a_job_file_names_a_database_machine_and_saving_writes_it_back() {
    let dir = scratch("t95-c14");
    let config = copy_config(&dir);
    std::fs::write(
        config.join("jobs/db-job.toml"),
        "format_version = 1\nmachine = \"db:sienci-longmill-mk2-30x30\"\n",
    )
    .unwrap();
    let ev = events();
    let config_str = config.to_str().unwrap().to_owned();
    let mut server = Server::start(
        &dir,
        &["--events", &ev, "--config", &config_str, "--job", "db-job"],
    );
    let mut client = server.connect();
    client.keep_catalog();
    let out = until_state(&mut client);
    let (name, facts) = hello_fields(&out);
    assert_eq!(name.as_deref(), Some("db:sienci-longmill-mk2-30x30"));
    assert!(facts.is_some());
    client.send(&ClientMessage::SaveJob {
        name: "db-saved".to_owned(),
    });
    let mut saw_error = None;
    while let Some(message) = client.read_within(Duration::from_secs(3)) {
        if let ServerMessage::Error { text, .. } = message {
            saw_error = Some(text);
        }
    }
    assert_eq!(saw_error, None, "saving the job is no error");
    let saved = std::fs::read_to_string(config.join("jobs/db-saved.toml")).unwrap();
    assert!(
        saved.contains("machine = \"db:sienci-longmill-mk2-30x30\""),
        "the saved job keeps the database machine: {saved}"
    );
}

#[test]
fn c14_a_job_naming_an_unknown_database_id_fails_at_the_machine_line() {
    let dir = scratch("t95-c14b");
    let config = copy_config(&dir);
    std::fs::write(
        config.join("jobs/db-bad.toml"),
        "format_version = 1\nmachine = \"db:nothing-here\"\n",
    )
    .unwrap();
    let ev = events();
    let config_str = config.to_str().unwrap().to_owned();
    let mut server = Server::start(
        &dir,
        &["--events", &ev, "--config", &config_str, "--job", "db-bad"],
    );
    let (status, stderr) = server.wait(30);
    assert!(!status.success(), "{stderr}");
    assert!(
        stderr.contains("db-bad.toml:2:"),
        "the machine key is on line 2: {stderr}"
    );
    assert!(
        stderr.contains("db:nothing-here is not in the machine database snapshot"),
        "{stderr}"
    );
}

/// A firmware stand-in that records the lines it is sent in `<dir>/received.txt` and then runs the real stand-in.
fn recording_firmware(dir: &Path) -> PathBuf {
    let script = dir.join("recording_firmware.py");
    let text = r#"#!/usr/bin/env python3
import os, sys
args = sys.argv[1:]
events = args[args.index("-E") + 1]
link = os.path.join(os.path.dirname(os.path.abspath(__file__)), "received.txt")
if not os.path.lexists(link):
    os.symlink(events + ".received", link)
os.execv("STAND_IN", ["STAND_IN"] + args)
"#
    .replace("STAND_IN", stand_in().to_str().unwrap());
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

fn received(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("received.txt"))
        .unwrap()
        .lines()
        .map(|l| l.trim_end().to_owned())
        .collect()
}

#[test]
fn c15_a_live_altmill_run_sends_the_twelve_lines_before_the_hzak_setup_and_the_program() {
    let dir = scratch("t95-c15");
    let firmware = recording_firmware(&dir);
    let gcode = gcode();
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--gcode",
            &gcode,
            "--firmware",
            firmware.to_str().unwrap(),
            "--machine",
            "db:sienci-altmill-4x8",
        ],
    );
    let mut client = server.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    client.send(&ClientMessage::Start);
    let out = client.until_ended();
    assert!(matches!(out.last(), Some(ServerMessage::Ended { .. })));
    let lines = received(&dir);
    let first_setting = lines
        .iter()
        .position(|l| l.starts_with('$'))
        .expect("a setting was sent");
    assert_eq!(
        lines[first_setting], "$100=250.000",
        "the first setting is the first derived line"
    );
    let start = lines.iter().position(|l| l == "$100=250.000").unwrap();
    for (i, expected) in ALTMILL_LINES.iter().enumerate() {
        assert_eq!(
            lines.get(start + i).map(String::as_str),
            Some(*expected),
            "line {i} of the twelve"
        );
    }
    let hzak = lines
        .iter()
        .position(|l| l == "$341=0")
        .expect("$341=0 is sent");
    assert!(hzak > start + 11, "$341=0 comes after the twelve lines");
    let first_program = lines
        .iter()
        .position(|l| l.contains("G21"))
        .unwrap_or_else(|| {
            panic!(
                "the program is sent; the stand-in got {:?}",
                &lines[hzak..(hzak + 8).min(lines.len())]
            )
        });
    assert!(first_program > hzak, "the program comes after $341=0");
}

#[test]
fn c18_bad_database_names_and_the_linuxcnc_refusal_exit_non_zero_and_start_nothing() {
    let ev = events();
    let gcode = gcode();
    let cases: Vec<(&str, Vec<&str>, Vec<&str>)> = vec![
        (
            "t95-c18a",
            vec!["--events", &ev, "--machine", "db:xtool-d1-pro"],
            vec![
                "db:xtool-d1-pro is a laser; laser machines run once laser support is built (issue #71)",
            ],
        ),
        (
            "t95-c18b",
            vec!["--events", &ev, "--machine", "db:nothing-here"],
            vec!["db:nothing-here is not in the machine database snapshot"],
        ),
        (
            "t95-c18c",
            vec![
                "--live",
                "--gcode",
                &gcode,
                "--controller",
                "linuxcnc",
                "--machine",
                "db:sienci-altmill-4x8",
            ],
            vec!["db:sienci-altmill-4x8 runs on grblhal (controller grblhal), not linuxcnc"],
        ),
        (
            "t95-c18d",
            vec![
                "--live",
                "--gcode",
                &gcode,
                "--controller",
                "linuxcnc",
                "--machine",
                "db:sienci-longmill-mk2-30x30",
            ],
            vec!["db:sienci-longmill-mk2-30x30 runs on grblhal (controller grbl), not linuxcnc"],
        ),
        (
            "t95-c18e",
            vec!["--events", &ev, "--machine", "db:"],
            vec!["db:"],
        ),
    ];
    for (name, args, words) in cases {
        let dir = scratch(name);
        let mut server = Server::start(&dir, &args);
        let (status, stderr) = server.wait(30);
        assert!(!status.success(), "{name}: {stderr}");
        for word in words {
            assert!(stderr.contains(word), "{name}: {stderr}");
        }
        assert!(!dir.join("s.sock").exists(), "{name}: no socket was made");
    }
}

#[test]
fn c18_a_local_machine_file_named_like_a_database_id_does_not_shadow_the_database() {
    let dir = scratch("t95-c18f");
    let config = copy_config(&dir);
    std::fs::copy(
        config.join("machines/hobby-router.toml"),
        config.join("machines/sienci-altmill-4x8.toml"),
    )
    .unwrap();
    let ev = events();
    let config_str = config.to_str().unwrap().to_owned();
    let mut file_run = Server::start(
        &scratch("t95-c18g"),
        &[
            "--events",
            &ev,
            "--config",
            &config_str,
            "--machine",
            "sienci-altmill-4x8",
        ],
    );
    let mut client = file_run.connect();
    let out = until_state(&mut client);
    let ServerMessage::Hello {
        machine, config, ..
    } = &out[0]
    else {
        panic!("not a Hello");
    };
    assert_eq!(config.machine.as_deref(), Some("sienci-altmill-4x8"));
    assert_ne!(
        machine.name, "Sienci AltMill 4x8",
        "the file's machine, not the database's"
    );
    drop(client);
    drop(file_run);

    let mut db_run = Server::start(
        &scratch("t95-c18h"),
        &[
            "--events",
            &ev,
            "--config",
            &config_str,
            "--machine",
            "db:sienci-altmill-4x8",
        ],
    );
    let mut client = db_run.connect();
    let out = until_state(&mut client);
    let ServerMessage::Hello {
        machine, config, ..
    } = &out[0]
    else {
        panic!("not a Hello");
    };
    assert_eq!(config.machine.as_deref(), Some("db:sienci-altmill-4x8"));
    assert_eq!(machine.name, "Sienci AltMill 4x8");
}

#[test]
fn c20_the_hello_with_and_without_facts_round_trips_and_a_format_6_hello_is_refused_naming_both() {
    let ev = events();
    for (name, args) in [
        ("t95-c20a", vec!["--events", ev.as_str()]),
        (
            "t95-c20b",
            vec![
                "--events",
                ev.as_str(),
                "--machine",
                "db:sienci-altmill-4x8",
            ],
        ),
    ] {
        let mut server = Server::start(&scratch(name), &args);
        let raw = raw_hello(&server);
        let message = decode_server(1, &raw).unwrap().unwrap();
        let ServerMessage::Hello {
            format_version,
            machine_facts,
            ..
        } = &message
        else {
            panic!("{name}: not a Hello");
        };
        assert_eq!(*format_version, 7, "{name}");
        let again = encode_server(&message);
        assert!(!again.contains('\n'), "{name}: one line");
        assert_eq!(
            decode_server(1, &again).unwrap().unwrap(),
            message,
            "{name}"
        );
        if args.len() == 2 {
            assert!(
                machine_facts.is_none(),
                "{name}: a recorded machine has no facts"
            );
        } else {
            assert!(machine_facts.is_some(), "{name}: the facts are there");
        }
        let old = raw.replacen("\"format_version\":7", "\"format_version\":6", 1);
        assert_ne!(old, raw, "{name}: the line has the format number");
        let error = decode_server(1, &old).expect_err("a format 6 Hello is refused");
        let text = error.to_string();
        assert!(text.contains('6') && text.contains('7'), "{name}: {text}");
        drop(server.child.kill());
    }
}
