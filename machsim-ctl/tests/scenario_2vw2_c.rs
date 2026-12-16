//! Spec 2vw2 part C, criterion 37 for `machsim-ctl run`: the scenario file's machine, job, settings and ports, a recording
//! refused, and `--print-scenario` as the server prints it. The firmware is the grblHAL stand-in.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

#[path = "../../tests/support/reap.rs"]
mod reap;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ctl-2vw2c-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ctl(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(args)
        .current_dir(root())
        .output()
        .unwrap()
}

const SENDER: &str = "tests/fixtures/scenarios/sender.toml";

#[test]
fn c37_the_example_runs_with_the_files_ports() {
    let dir = scratch("ports");
    let events = dir.join("e.txt");
    let file = dir.join("s.toml");
    let text = std::fs::read_to_string(root().join(SENDER)).unwrap();
    let text = text
        .replace(
            "../../../config",
            &root().join("config").display().to_string(),
        )
        .replace("pty = false", "pty = true");
    std::fs::write(&file, text).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--events"])
        .arg(&events)
        .arg("--firmware")
        .arg(stand_in())
        .arg("--scenario")
        .arg(&file)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let (mut tcp, mut pty) = (String::new(), String::new());
    out.read_line(&mut tcp).unwrap();
    out.read_line(&mut pty).unwrap();
    reap::kill_tree(&mut child);
    assert!(tcp.starts_with("tcp 127.0.0.1:"), "{tcp:?}");
    assert!(pty.starts_with("pty /dev/pts/"), "{pty:?}");
}

#[test]
fn c37_a_recording_is_refused() {
    let dir = scratch("recording");
    let file = dir.join("r.toml");
    std::fs::write(
        &file,
        "format_version = 1\nrecording = \"a.events.txt.gz\"\n",
    )
    .unwrap();
    let events = dir.join("e.txt");
    let out = ctl(&[
        "run",
        "--events",
        events.to_str().unwrap(),
        "--firmware",
        stand_in().to_str().unwrap(),
        "--scenario",
        file.to_str().unwrap(),
    ]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("machsim-ctl runs a firmware; a recording is for machsim-server"),
        "{err}"
    );
}

#[test]
fn c37_print_scenario_writes_the_server_text_for_the_same_keys() {
    let out = ctl(&["run", "--scenario", SENDER, "--print-scenario"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // The fixture sits in tests/fixtures/scenarios, so its `../../../config` is the repository's `config`.
    let config = std::fs::canonicalize(root()).unwrap().join("config");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.starts_with("format_version = 1\nconfig = \""),
        "{text}"
    );
    assert!(text.contains("machine = \"probe-router\"\n"), "{text}");
    assert!(
        text.ends_with(
            "controller = \"grblhal\"\nspeed = 1.0\nsettings = [\"$110=5000\"]\n\n[sender]\ntcp = \"127.0.0.1:0\"\npty = false\nopen_to_network = false\n"
        ),
        "{text}"
    );
    assert!(text.contains("job = \"probe-demo\""), "{text}");
    assert!(
        text.contains(&format!("config = \"{}\"\n", config.display())),
        "{text}"
    );
}

#[test]
fn c35_the_files_open_to_network_grants_a_tcp_address_of_the_flags() {
    let dir = scratch("open-file");
    let file = dir.join("s.toml");
    std::fs::write(
        &file,
        "format_version = 1\n\n[sender]\nopen_to_network = true\n",
    )
    .unwrap();
    let out = ctl(&[
        "run",
        "--scenario",
        file.to_str().unwrap(),
        "--events",
        dir.join("out.txt").to_str().unwrap(),
        "--tcp",
        "0.0.0.0:5000",
        "--print-scenario",
    ]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("tcp = \"0.0.0.0:5000\""), "{text}");
    assert!(text.contains("open_to_network = true"), "{text}");
    // Without the file's key the address is still refused.
    std::fs::write(&file, "format_version = 1\n").unwrap();
    let out = ctl(&[
        "run",
        "--scenario",
        file.to_str().unwrap(),
        "--events",
        dir.join("out.txt").to_str().unwrap(),
        "--tcp",
        "0.0.0.0:5000",
        "--print-scenario",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not a loopback address"));
}

#[test]
fn c36_a_linuxcnc_setup_prints_the_speed_it_runs_at() {
    let dir = scratch("linuxcnc-speed");
    let out = ctl(&[
        "run",
        "--controller",
        "linuxcnc",
        "--events",
        dir.join("out.txt").to_str().unwrap(),
        "--print-scenario",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("controller = \"linuxcnc\"\nspeed = 1.0\n"),
        "{text}"
    );
}
