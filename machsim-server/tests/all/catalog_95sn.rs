//! Spec 95sn part B for the binary, with a socket client and the stand-in firmware: `--machine db:<id>`, `Configure`,
//! job files, the `Catalog` message, the setup lines and the refusals (criteria 12 to 15 and 18).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use machsim_core::Mm;
use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage};

use crate::support::{Client, Server, fixture, root, scratch, stand_in};

const UNKNOWN: &str = "db:nothing-here is not in the machine database snapshot (a8e705b, 2026-12-14); machsim-ctl machines lists the 23 machines";
const LASER: &str =
    "db:xtool-d1-pro is a laser; laser machines run once laser support is built (issue #71)";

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

/// Reads `Hello`, the `Program` lines that follow it, and the next message.
fn hello_and_next(client: &mut Client) -> (ServerMessage, ServerMessage) {
    client.keep_catalog();
    let hello = client.read();
    assert!(matches!(hello, ServerMessage::Hello { .. }), "{hello:?}");
    loop {
        let message = client.read();
        if !matches!(message, ServerMessage::Program { .. }) {
            return (hello, message);
        }
    }
}

fn travel(machine: &machsim_core::stream::MachineInfo, axis: usize) -> (Mm, Mm) {
    (machine.axes[axis].min, machine.axes[axis].max)
}

#[test]
fn c12_a_recorded_run_on_the_altmill_says_where_every_value_comes_from() {
    let mut server = recorded("95sn-c12", &["--machine", "db:sienci-altmill-4x8"]);
    let mut client = server.connect();
    let (hello, next) = hello_and_next(&mut client);
    let ServerMessage::Hello {
        machine,
        config,
        machine_facts,
        ..
    } = hello
    else {
        unreachable!()
    };
    assert_eq!(travel(&machine, 0), (Mm(0.0), Mm(1265.0)));
    assert_eq!(travel(&machine, 1), (Mm(0.0), Mm(2460.0)));
    assert_eq!(travel(&machine, 2), (Mm(-210.0), Mm(0.0)));
    assert_eq!(config.machine.as_deref(), Some("db:sienci-altmill-4x8"));
    let facts = machine_facts.expect("machine_facts");
    assert_eq!(facts.id, "db:sienci-altmill-4x8");
    assert_eq!(facts.stand_in_line, None);
    let keys: Vec<&str> = facts.facts.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(
        keys[..8],
        [
            "kind",
            "controller",
            "travel_x",
            "travel_y",
            "travel_z",
            "steps_per_mm",
            "max_rate_x",
            "max_rate_y"
        ]
    );
    let ServerMessage::Catalog { snapshot, entries } = next else {
        panic!("Catalog does not follow Hello and its Program lines: {next:?}");
    };
    assert_eq!(snapshot.commit, "a8e705bb07ca36c5ee27db0b011db4afbdaf98e9");
    assert_eq!(snapshot.date, "2026-12-14");
    assert_eq!(entries.len(), 23);
    let altmill = entries
        .iter()
        .find(|e| e.id == "db:sienci-altmill-4x8")
        .unwrap();
    assert_eq!(altmill.facts, facts.facts);
    client.max_and_play();
    let out = client.until_ended();
    assert!(
        !out.iter()
            .any(|m| matches!(m, ServerMessage::Catalog { .. })),
        "the Catalog is sent once per connection"
    );
}

#[test]
fn c13_configure_takes_a_database_machine_and_refuses_unknown_ids_and_lasers() {
    let mut server = recorded("95sn-c13", &[]);
    let mut client = server.connect();
    hello_and_next(&mut client);
    client.send(&ClientMessage::Configure {
        machine: Some("db:sainsmart-genmitsu-3018-prover-v2".to_owned()),
        tools: None,
        material: None,
        job: None,
    });
    let mut seen = Vec::new();
    loop {
        let message = client.read();
        // The first run's own `State` and `Position` may still be on their way; the restart begins with a `Hello`.
        if seen.is_empty() && !matches!(message, ServerMessage::Hello { .. }) {
            continue;
        }
        let done = matches!(message, ServerMessage::State { .. });
        seen.push(message);
        if done {
            break;
        }
    }
    let ServerMessage::Hello {
        machine, config, ..
    } = &seen[0]
    else {
        panic!("{seen:?}");
    };
    assert_eq!(
        config.machine.as_deref(),
        Some("db:sainsmart-genmitsu-3018-prover-v2")
    );
    assert_eq!(travel(machine, 0), (Mm(0.0), Mm(284.0)));
    assert_eq!(travel(machine, 2), (Mm(-40.0), Mm(0.0)));
    assert!(
        !seen
            .iter()
            .any(|m| matches!(m, ServerMessage::Catalog { .. }))
    );
    for (name, text) in [("db:nothing-here", UNKNOWN), ("db:xtool-d1-pro", LASER)] {
        client.send(&ClientMessage::Configure {
            machine: Some(name.to_owned()),
            tools: None,
            material: None,
            job: None,
        });
        let ServerMessage::Error { code, text: shown } = client.read() else {
            panic!("no error for {name}");
        };
        assert_eq!((code, shown.as_str()), (ErrorCode::Config, text));
    }
    // the old machine keeps working
    client.max_and_play();
    assert!(matches!(
        client.until_ended().last(),
        Some(ServerMessage::Ended { .. })
    ));
}

fn write_job(config: &Path, name: &str, machine: &str) -> PathBuf {
    let path = config.join("jobs").join(format!("{name}.toml"));
    std::fs::write(
        &path,
        format!("format_version = 1\n\nmachine = \"{machine}\"\n"),
    )
    .unwrap();
    path
}

#[test]
fn c14_a_job_file_names_a_database_machine_and_saving_writes_it_back() {
    let (dir, config) = config_copy("95sn-c14");
    write_job(&config, "lm", "db:sienci-longmill-mk2-30x30");
    let events = fixture("3axis-lines.events.txt.gz");
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--job",
            "lm",
        ],
    );
    let mut client = server.connect();
    let (hello, _) = hello_and_next(&mut client);
    let ServerMessage::Hello {
        machine,
        config: names,
        ..
    } = hello
    else {
        unreachable!()
    };
    assert_eq!(
        names.machine.as_deref(),
        Some("db:sienci-longmill-mk2-30x30")
    );
    assert_eq!(travel(&machine, 0), (Mm(0.0), Mm(810.0)));
    client.send(&ClientMessage::SaveJob {
        name: "again".to_owned(),
    });
    loop {
        match client.read() {
            ServerMessage::Job { .. } => break,
            ServerMessage::Error { text, .. } => panic!("{text}"),
            _ => {}
        }
    }
    let saved = std::fs::read_to_string(config.join("jobs/again.toml")).unwrap();
    assert!(
        saved.contains("machine = \"db:sienci-longmill-mk2-30x30\""),
        "{saved}"
    );
}

#[test]
fn c14_a_job_naming_an_unknown_database_machine_fails_at_the_machine_key() {
    let (dir, config) = config_copy("95sn-c14-bad");
    write_job(&config, "bad", "db:nothing-here");
    let events = fixture("3axis-lines.events.txt.gz");
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--job",
            "bad",
        ],
    );
    let (status, stderr) = server.wait(30);
    assert!(!status.success());
    assert!(stderr.contains("bad.toml:3:"), "{stderr}");
    assert!(stderr.contains(UNKNOWN), "{stderr}");
}

fn received(server: &Server) -> Vec<String> {
    let file = std::env::temp_dir()
        .join(format!("machsim-server-{}-1", server.child.id()))
        .join("events.txt.received");
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let lines: Vec<String> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_owned)
            .collect();
        if lines.iter().any(|line| line.starts_with("N1 ")) {
            return lines;
        }
        assert!(Instant::now() < end, "the stand-in never got N1: {text:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn c15_start_sends_the_twelve_lines_first_then_the_hzak_setup_then_the_program() {
    let (dir, config) = config_copy("95sn-c15");
    let gcode = fixture("grblhal-3axis.nc");
    let firmware = stand_in();
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--machine",
            "db:sienci-altmill-4x8",
            "--firmware",
            firmware.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    hello_and_next(&mut client);
    client.send(&ClientMessage::Start);
    let lines = received(&server);
    assert_eq!(
        lines[..14],
        [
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
            "$341=0",
            lines[13].as_str()
        ]
    );
    assert!(lines[13].starts_with("N1 "), "{lines:?}");
}

#[test]
fn c18_a_laser_an_unknown_id_and_another_controller_start_nothing() {
    let (_, config) = config_copy("95sn-c18");
    let gcode = fixture("grblhal-3axis.nc");
    let events = fixture("3axis-lines.events.txt.gz");
    let cases: [(Vec<&str>, &str); 3] = [
        (
            vec![
                "--events",
                events.to_str().unwrap(),
                "--machine",
                "db:xtool-d1-pro",
            ],
            LASER,
        ),
        (
            vec![
                "--events",
                events.to_str().unwrap(),
                "--machine",
                "db:nothing-here",
            ],
            UNKNOWN,
        ),
        (
            vec![
                "--live",
                "--gcode",
                gcode.to_str().unwrap(),
                "--controller",
                "linuxcnc",
                "--machine",
                "db:sienci-altmill-4x8",
            ],
            "db:sienci-altmill-4x8 runs on grblhal (controller grblhal), not linuxcnc",
        ),
    ];
    for (index, (args, text)) in cases.into_iter().enumerate() {
        let dir = scratch(&format!("95sn-c18-{index}"));
        let mut all = args.clone();
        all.extend(["--config", config.to_str().unwrap()]);
        let mut server = Server::start(&dir, &all);
        let (status, stderr) = server.wait(30);
        assert!(!status.success(), "{args:?}");
        assert!(stderr.contains(text), "{stderr}");
        assert!(!dir.join("s.sock").exists() || index == 2, "{args:?}");
    }
}
