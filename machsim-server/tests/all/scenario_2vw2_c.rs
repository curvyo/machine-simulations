//! Spec 2vw2 part C, criteria 33 to 39 on the binary: `machsim-server --scenario`, the flags over the file,
//! `--print-scenario` and `SaveSetup`. The firmware is the grblHAL stand-in, so nothing here depends on which firmware
//! is built.

use std::path::Path;
use std::process::{Command, Output};

use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage};
use serde_json::Value;

use crate::support::{Server, root, scratch, stand_in};

/// A path in the repository, without the `..` of the manifest folder: the server prints folded paths.
fn path(text: &str) -> String {
    std::fs::canonicalize(root())
        .unwrap()
        .join(text)
        .display()
        .to_string()
}

/// A server on the stand-in with `args`.
fn start(dir: &Path, args: &[&str]) -> Server {
    let firmware = stand_in();
    let mut all = vec!["--firmware", firmware.to_str().unwrap()];
    all.extend_from_slice(args);
    Server::start(dir, &all)
}

/// The first `Hello` as JSON, without the bound port and the controller list (it depends on which firmware is built).
fn hello_of(server: &mut Server) -> Value {
    let mut client = server.connect();
    let message = client.read();
    assert!(
        matches!(message, ServerMessage::Hello { .. }),
        "{message:?}"
    );
    let mut hello = serde_json::to_value(&message).unwrap();
    let map = hello.as_object_mut().unwrap();
    map.remove("controllers");
    if let Some(sender) = map.get_mut("sender").and_then(Value::as_object_mut) {
        sender.remove("tcp");
    }
    hello
}

fn run_server(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .args(args)
        .current_dir(root())
        .output()
        .unwrap()
}

fn printed(args: &[&str]) -> String {
    let mut all = args.to_vec();
    all.push("--print-scenario");
    let out = run_server(&all);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn config() -> String {
    path("config")
}

/// The flags of the example file `sender.toml`.
fn flags_of_example() -> Vec<String> {
    let config = config();
    [
        "--config",
        &config,
        "--machine",
        "probe-router",
        "--tools",
        "probe-tools",
        "--material",
        "pine-probe",
        "--job",
        "probe-demo",
        "--controller",
        "grblhal",
        "--setup",
        "$110=5000",
        "--tcp",
        "127.0.0.1:0",
    ]
    .map(str::to_owned)
    .to_vec()
}

#[test]
fn c34_the_example_file_gives_the_hello_of_its_flags() {
    let dir = scratch("c34-file");
    let file = path("tests/fixtures/scenarios/sender.toml");
    let mut from_file = start(&dir, &["--scenario", &file]);
    let a = hello_of(&mut from_file);
    let dir = scratch("c34-flags");
    let flags = flags_of_example();
    let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
    let mut from_flags = start(&dir, &flags);
    let b = hello_of(&mut from_flags);
    assert_eq!(a, b);
    assert_eq!(a["run"]["sender"]["tcp"], "127.0.0.1:0");
    assert_eq!(a["config"]["machine"], "probe-router");
}

#[test]
fn c35_flags_win_over_the_file_and_a_program_flag_replaces_the_sender() {
    let dir = scratch("c35-flags");
    // The example without its job: the hobby router has no touch plate for the job's plate.
    let text = std::fs::read_to_string(path("tests/fixtures/scenarios/sender.toml")).unwrap();
    let text = text.replace(
        "config = \"../../../config\"",
        &format!("config = \"{}\"", config()),
    );
    let text = text.replace("job = \"probe-demo\"\n", "");
    let file = dir.join("own.toml").display().to_string();
    std::fs::write(&file, text).unwrap();
    let mut server = start(
        &dir,
        &[
            "--scenario",
            &file,
            "--machine",
            "hobby-router",
            "--tcp",
            "127.0.0.1:0",
            "--pty",
        ],
    );
    let hello = hello_of(&mut server);
    assert_eq!(hello["config"]["machine"], "hobby-router");
    assert_eq!(hello["run"]["sender"]["pty"], true);
    assert!(hello["sender"]["pty"].is_string(), "{hello}");
    drop(server);
    let program = path("tests/fixtures/grblhal-3axis.nc");
    let dir = scratch("c35-prog");
    let mut server = start(&dir, &["--scenario", &file, "--live", "--gcode", &program]);
    let hello = hello_of(&mut server);
    assert_eq!(hello["run"]["program"], program.as_str());
    assert!(hello["run"]["sender"].is_null(), "{hello}");
    assert!(hello["sender"].is_null(), "{hello}");
}

#[test]
fn c36_print_scenario_writes_every_key_starts_nothing_and_reaches_a_fixed_point() {
    let dir = scratch("c36-print");
    let socket = dir.join("s.sock");
    let config = config();
    let args = [
        "--config",
        &config,
        "--machine",
        "probe-router",
        "--tools",
        "probe-tools",
        "--material",
        "pine-probe",
        "--tcp",
        "127.0.0.1:5000",
        "--stock",
        "0,0,10,10,5",
        "--setup",
        "$110=5000",
    ];
    let mut all = args.to_vec();
    all.extend(["--socket", socket.to_str().unwrap(), "--print-scenario"]);
    let out = run_server(&all);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        text,
        format!(
            "format_version = 1\nconfig = \"{config}\"\nmachine = \"probe-router\"\ntools = \"probe-tools\"\n\
             material = \"pine-probe\"\ncontroller = \"grblhal\"\nspeed = 1.0\nsettings = [\"$110=5000\"]\n\n\
             [sender]\ntcp = \"127.0.0.1:5000\"\npty = false\nopen_to_network = false\n"
        )
    );
    let notes = String::from_utf8(out.stderr).unwrap();
    assert!(notes.contains("--stock is not printed"), "{notes}");
    assert!(!socket.exists(), "a socket was bound");
    let file = dir.join("printed.toml");
    std::fs::write(&file, &text).unwrap();
    assert_eq!(printed(&["--scenario", file.to_str().unwrap()]), text);
}

#[test]
fn c36_a_server_started_from_the_printed_file_has_the_hello_of_the_flags() {
    let flags = flags_of_example();
    let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
    let text = printed(&flags);
    let dir = scratch("c36-start");
    let file = dir.join("printed.toml");
    std::fs::write(&file, &text).unwrap();
    let mut from_file = start(&dir, &["--scenario", file.to_str().unwrap()]);
    let a = hello_of(&mut from_file);
    let dir = scratch("c36-start-b");
    let mut from_flags = start(&dir, &flags);
    assert_eq!(a, hello_of(&mut from_flags));
}

/// A copy of `config/` below `dir` with the scenario `text` as `config/scenarios/x.toml`.
fn scenario_in(dir: &Path, text: &str) -> String {
    let status = Command::new("cp")
        .arg("-r")
        .arg(config())
        .arg(dir)
        .status()
        .unwrap();
    assert!(status.success());
    let folder = dir.join("config/scenarios");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("x.toml");
    std::fs::write(&file, text).unwrap();
    file.display().to_string()
}

#[test]
fn c38_a_bare_program_name_is_in_programs_and_a_path_is_relative_to_the_file() {
    let dir = scratch("c38-names");
    let file = scenario_in(
        &dir,
        "format_version = 1\nconfig = \"..\"\nprogram = \"plate-at-job.nc\"\n",
    );
    let mut server = start(&dir, &["--scenario", &file]);
    let hello = hello_of(&mut server);
    assert_eq!(hello["run"]["program"], "plate-at-job.nc");
    drop(server);
    // The program is read from `<config>/programs/`: removing it makes the start fail naming that path.
    std::fs::remove_file(dir.join("config/programs/plate-at-job.nc")).unwrap();
    let out = run_server(&[
        "--scenario",
        &file,
        "--socket",
        dir.join("t.sock").to_str().unwrap(),
    ]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(err.contains("config/programs/plate-at-job.nc"), "{err}");
    let relative = dir.join("tests/fixtures");
    std::fs::create_dir_all(&relative).unwrap();
    std::fs::copy(
        path("tests/fixtures/m0-change.nc"),
        relative.join("m0-change.nc"),
    )
    .unwrap();
    let file = scenario_in(
        &scratch("c38-rel"),
        "format_version = 1\nconfig = \"..\"\nprogram = \"../../tests/fixtures/m0-change.nc\"\n",
    );
    let out = printed(&["--scenario", &file]);
    let expected = Path::new(&file)
        .parent()
        .unwrap()
        .join("../../tests/fixtures/m0-change.nc");
    assert!(
        out.contains(&format!(
            "program = \"{}\"",
            expected
                .display()
                .to_string()
                .replace("/config/scenarios/../..", "")
        )),
        "{out}"
    );
}

#[test]
fn c33_c35_refusals_name_the_file_and_the_key() {
    let dir = scratch("c33-refuse");
    let file = scenario_in(&dir, "format_version = 1\nvolume = 11\n");
    let out = run_server(&["--scenario", &file]);
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("x.toml:2:1: unknown key `volume`"), "{err}");
    std::fs::write(
        &file,
        "format_version = 1\n\n[sender]\ntcp = \"192.168.1.20:5000\"\n",
    )
    .unwrap();
    let out = run_server(&["--scenario", &file]);
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("x.toml:4:7: tcp 192.168.1.20:5000 is not a loopback address; add open_to_network = true under [sender]"),
        "{err}"
    );
    std::fs::write(
        &file,
        "format_version = 1\n\n[sender]\ntcp = \"192.168.1.20:5000\"\nopen_to_network = true\n",
    )
    .unwrap();
    assert!(printed(&["--scenario", &file]).contains("open_to_network = true"));
}

#[test]
fn c39_save_setup_writes_what_print_scenario_prints() {
    let dir = scratch("c39-save");
    let status = Command::new("cp")
        .arg("-r")
        .arg(config())
        .arg(&dir)
        .status()
        .unwrap();
    assert!(status.success());
    let config = dir.join("config").display().to_string();
    let flags = [
        "--config",
        &config,
        "--machine",
        "probe-router",
        "--tools",
        "probe-tools",
        "--material",
        "pine-probe",
        "--tcp",
        "127.0.0.1:0",
    ];
    let mut server = start(&dir, &flags);
    let mut client = server.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    client.send(&ClientMessage::SaveSetup {
        name: "longmill-sender".to_owned(),
        // The copied config already holds a `longmill-sender` scenario.
        replace: true,
    });
    let saved = loop {
        if let ServerMessage::SetupSaved { path, scenarios } = client.read() {
            assert_eq!(
                scenarios,
                [
                    "laser-sender",
                    "longmill-sender",
                    "vf1-file-sender",
                    "vf1-sender"
                ]
            );
            break path;
        }
    };
    let expected = format!("{config}/scenarios/longmill-sender.toml");
    assert_eq!(saved, expected);
    assert_eq!(std::fs::read_to_string(&saved).unwrap(), printed(&flags));
    client.send(&ClientMessage::SaveSetup {
        name: "../x".to_owned(),
        replace: false,
    });
    loop {
        if let ServerMessage::Error { code, .. } = client.read() {
            assert_eq!(code, ErrorCode::Save);
            break;
        }
    }
}
