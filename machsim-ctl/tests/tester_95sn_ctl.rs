//! Black-box acceptance tests of spec 95sn part B for `machsim-ctl` (criteria 15 second half, 16 (built grblHAL,
//! `#[ignore]`), 17, 18, 19) and the ctl edges: `db:` names in `--machine` and in a scenario's job, the refusals,
//! `machsim-ctl machines`. Expected values are the spec's and the snapshot's, written by hand.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_raw_string_hashes
)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

#[path = "../../tests/support/reap.rs"]
mod reap;

const WITHIN: Duration = Duration::from_secs(120);

const FOXALIEN_LINES: [&str; 12] = [
    "$100=250.000",
    "$101=250.000",
    "$102=250.000",
    "$110=2000.000",
    "$111=2000.000",
    "$112=500.000",
    "$120=500.000",
    "$121=500.000",
    "$122=200.000",
    "$130=380.000",
    "$131=380.000",
    "$132=50.000",
];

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

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

/// An empty directory below the target directory for this test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("t95-ctl-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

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

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_machsim-ctl")
}

/// Runs `machsim-ctl` in the repository root until it exits; a run that outlives `within` is killed and fails.
fn run(args: &[&str], within: Duration) -> (ExitStatus, String) {
    let mut child: Child = Command::new(bin())
        .args(args)
        .current_dir(root())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + within;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= end {
            reap::kill_tree(&mut child);
            panic!("machsim-ctl {args:?} still running after {within:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        std::io::Read::read_to_string(&mut pipe, &mut stderr).unwrap();
    }
    (status, stderr)
}

/// The processes whose command line mentions `dir` (none when the test left nothing running).
fn processes_in(dir: &Path) -> String {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let out = Command::new("pgrep")
            .arg("-af")
            .arg(dir.to_str().unwrap())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        if text.trim().is_empty() || Instant::now() >= end {
            return text;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Starts `machsim-ctl` with `args` and stops it once the stand-in has received `last` (a run without a program
/// never ends by itself); returns the lines received so far.
fn run_until_received(args: &[&str], events: &Path, last: &str, within: Duration) -> Vec<String> {
    let mut child: Child = Command::new(bin())
        .args(args)
        .current_dir(root())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let end = Instant::now() + within;
    loop {
        let lines =
            std::fs::read_to_string(format!("{}.received", events.display())).unwrap_or_default();
        if lines.lines().any(|l| l.trim_end() == last) {
            break;
        }
        if child.try_wait().unwrap().is_some() || Instant::now() >= end {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    reap::kill_tree(&mut child);
    received(events)
}

fn received(events: &Path) -> Vec<String> {
    std::fs::read_to_string(format!("{}.received", events.display()))
        .unwrap()
        .lines()
        .map(|l| l.trim_end().to_owned())
        .collect()
}

#[test]
fn c15_the_foxalien_twelve_lines_come_before_the_scenario_setting_which_wins() {
    let dir = scratch("c15");
    let events = dir.join("e.txt");
    let scenario = dir.join("s.toml");
    std::fs::write(
        &scenario,
        "format_version = 1\nsettings = [\"$110=5000\"]\n",
    )
    .unwrap();
    let firmware = stand_in();
    let lines = run_until_received(
        &[
            "run",
            "--events",
            events.to_str().unwrap(),
            "--firmware",
            firmware.to_str().unwrap(),
            "--machine",
            "db:foxalien-masuter-pro",
            "--scenario",
            scenario.to_str().unwrap(),
        ],
        &events,
        "$110=5000",
        WITHIN,
    );
    let start = lines
        .iter()
        .position(|l| l == "$100=250.000")
        .expect("the setup lines were sent");
    assert_eq!(
        lines[start..start + 12],
        FOXALIEN_LINES,
        "the entry's twelve lines"
    );
    // The FoxAlien has home switches: its three homing lines come between (spec anjs part A1).
    assert_eq!(
        lines[start + 12..start + 15],
        ["$22=9", "$23=3", "$27=1.000"]
    );
    assert_eq!(
        lines.get(start + 15).map(String::as_str),
        Some("$110=5000"),
        "the scenario's setting follows and wins"
    );
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_the_built_grblhal_reports_the_altmill_settings_in_the_dump() {
    let dir = scratch("c16");
    let events = dir.join("e.txt");
    let dump = dir.join("out.json");
    let (status, stderr) = run(
        &[
            "run",
            "--events",
            events.to_str().unwrap(),
            "--machine",
            "db:sienci-altmill-4x8",
            "--gcode",
            root()
                .join("tests/fixtures/grblhal-3axis.nc")
                .to_str()
                .unwrap(),
            "--dump",
            dump.to_str().unwrap(),
        ],
        WITHIN,
    );
    assert!(status.success(), "{stderr}");
    let json: Value = serde_json::from_str(&std::fs::read_to_string(&dump).unwrap()).unwrap();
    let values = &json["firmware"]["settings"]["values"];
    assert_eq!(values["110"], "25000.000", "{values}");
    assert_eq!(values["120"], "500.000", "{values}");
    assert_eq!(values["130"], "1265.000", "{values}");
}

/// A firmware that forwards to the stand-in and answers `error:3` to `$122=200.000` (criterion 17).
fn rejecting_firmware(dir: &Path) -> PathBuf {
    let script = dir.join("rejecting_firmware.py");
    let text = r#"#!/usr/bin/env python3
import os, socket, subprocess, sys, time
args = sys.argv[1:]
port = int(args[args.index("-p") + 1])
probe = socket.socket(); probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); probe.bind(("127.0.0.1", 0)); inner = probe.getsockname()[1]  # held (never listening) until the stand-in has been reached: nobody else can take the port
inner_args = list(args)
inner_args[inner_args.index("-p") + 1] = str(inner)
import ctypes, signal
def die_with_parent():
    ctypes.CDLL("libc.so.6", use_errno=True).prctl(1, signal.SIGKILL)
child = subprocess.Popen(["STAND_IN"] + inner_args, preexec_fn=die_with_parent)
srv = socket.socket(); srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(("127.0.0.1", port)); srv.listen(1)
client, _ = srv.accept()
end = time.time() + 20
while True:
    try:
        fw = socket.create_connection(("127.0.0.1", inner)); break
    except OSError:
        if time.time() > end:
            child.kill(); sys.exit(4)
        time.sleep(0.05)
probe.close()
def fw_to_client():
    try:
        while True:
            data = fw.recv(4096)
            if not data:
                break
            client.sendall(data)
    except OSError:
        pass
threading = __import__("threading")
threading.Thread(target=fw_to_client, daemon=True).start()
buf = b""
try:
    while True:
        data = client.recv(4096)
        if not data:
            break
        buf += data
        while b"\n" in buf:
            line, buf = buf.split(b"\n", 1)
            if line.strip() == b"$122=200.000":
                client.sendall(b"error:3\r\n")
            else:
                fw.sendall(line + b"\n")
        if buf and not buf.startswith(b"$"):
            fw.sendall(buf); buf = b""
except OSError:
    pass
finally:
    child.kill()
    child.wait()
"#
    .replace("STAND_IN", stand_in().to_str().unwrap());
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[test]
fn c17_a_setting_the_firmware_rejects_stops_the_run_with_the_database_text_and_leaves_nothing_running()
 {
    let dir = scratch("c17");
    let events = dir.join("e.txt");
    let firmware = rejecting_firmware(&dir);
    let (status, stderr) = run(
        &[
            "run",
            "--events",
            events.to_str().unwrap(),
            "--firmware",
            firmware.to_str().unwrap(),
            "--machine",
            "db:sienci-altmill-4x8",
        ],
        WITHIN,
    );
    assert!(!status.success(), "{stderr}");
    assert!(
        stderr.contains("db:sienci-altmill-4x8: the firmware rejected `$122=200.000`: error:3"),
        "{stderr}"
    );
    let left = processes_in(&dir);
    assert!(left.trim().is_empty(), "left running: {left}");
}

#[test]
fn c18_bad_names_and_the_refusals_exit_non_zero_and_start_nothing() {
    let cases: Vec<(&str, Vec<&str>, &str)> = vec![
        (
            "c18b",
            vec!["--machine", "db:nothing-here"],
            "db:nothing-here is not in the machine database snapshot",
        ),
        (
            "c18c",
            vec![
                "--controller",
                "linuxcnc",
                "--machine",
                "db:sienci-altmill-4x8",
            ],
            "db:sienci-altmill-4x8 runs on grblhal (controller grblhal), not linuxcnc",
        ),
        (
            "c18d",
            vec![
                "--controller",
                "linuxcnc",
                "--machine",
                "db:sienci-longmill-mk2-30x30",
            ],
            "db:sienci-longmill-mk2-30x30 runs on grblhal (controller grbl), not linuxcnc",
        ),
        ("c18e", vec!["--machine", "db:"], "db:"),
    ];
    for (name, extra, word) in cases {
        let dir = scratch(name);
        let events = dir.join("e.txt");
        let firmware = stand_in();
        let mut args = vec![
            "run",
            "--events",
            events.to_str().unwrap(),
            "--firmware",
            firmware.to_str().unwrap(),
        ];
        args.extend(extra);
        let (status, stderr) = run(&args, WITHIN);
        assert!(!status.success(), "{name}: {stderr}");
        assert!(stderr.contains(word), "{name}: {stderr}");
        assert!(!events.exists(), "{name}: nothing was started");
        assert!(
            processes_in(&dir).trim().is_empty(),
            "{name}: a process is left"
        );
    }
}

#[test]
fn c19_machines_lists_the_65_lines_with_the_examples_and_the_snapshot_line() {
    let out = Command::new(bin())
        .arg("machines")
        .current_dir(root())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 65, "{text}");
    assert_eq!(
        lines[64],
        "snapshot 71ac7d9 2026-12-17: 53 entries (34 described, 19 placeholders), 45 machines (42 runnable)"
    );
    let ids: Vec<&str> = lines[..64]
        .iter()
        .map(|l| l.split_whitespace().next().unwrap())
        .collect();
    assert!(ids.iter().all(|id| id.starts_with("db:")), "{ids:?}");
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted, "sorted by id");
    let altmill = lines
        .iter()
        .find(|l| l.starts_with("db:sienci-altmill-4x8 "))
        .unwrap();
    assert!(
        altmill.contains("cnc")
            && altmill.contains("grblhal")
            && altmill.contains("1265 x 2460 mm"),
        "{altmill}"
    );
    assert!(!altmill.contains("needs issue #71"), "{altmill}");
    let xtool = lines
        .iter()
        .find(|l| l.starts_with("db:xtool-d1-pro "))
        .unwrap();
    assert!(
        xtool.contains("laser")
            && xtool.contains("grbl (on grblhal)")
            && xtool.contains("430 x 400 mm")
            && xtool.ends_with("430 x 400 mm"),
        "{xtool}"
    );
    let grbl = lines
        .iter()
        .find(|l| l.starts_with("db:foxalien-masuter-pro "))
        .unwrap();
    assert!(grbl.contains("grbl (on grblhal)"), "{grbl}");
}

#[test]
fn edge_a_job_naming_a_database_machine_sends_its_setup_lines() {
    let dir = scratch("edge-job");
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    std::fs::write(
        config.join("jobs/db-altmill.toml"),
        "format_version = 1\nmachine = \"db:sienci-altmill-4x8\"\n",
    )
    .unwrap();
    let events = dir.join("e.txt");
    let scenario = dir.join("s.toml");
    std::fs::write(&scenario, "format_version = 1\njob = \"db-altmill\"\n").unwrap();
    let firmware = stand_in();
    let lines = run_until_received(
        &[
            "run",
            "--events",
            events.to_str().unwrap(),
            "--firmware",
            firmware.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--scenario",
            scenario.to_str().unwrap(),
        ],
        &events,
        "$132=210.000",
        WITHIN,
    );
    let start = lines
        .iter()
        .position(|l| l == "$100=250.000")
        .expect("setup lines");
    assert_eq!(lines[start..start + 12], ALTMILL_LINES);
}

#[test]
fn edge_b_a_machine_flag_wins_over_the_machine_of_a_laser_job() {
    // Spec qrdr part B: a job naming a laser runs; the machine flag still wins over the job's machine, so no laser line goes
    // to the firmware when the flag names a mill.
    let dir = scratch("edge-laser-job");
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    std::fs::write(
        config.join("jobs/db-laser.toml"),
        "format_version = 1\nmachine = \"db:xtool-d1-pro\"\n",
    )
    .unwrap();
    let events = dir.join("e.txt");
    let scenario = dir.join("s.toml");
    std::fs::write(&scenario, "format_version = 1\njob = \"db-laser\"\n").unwrap();
    let gcode = root().join("tests/fixtures/grblhal-3axis.nc");
    let (status, stderr) = run(
        &[
            "run",
            "--events",
            events.to_str().unwrap(),
            "--firmware",
            stand_in().to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--scenario",
            scenario.to_str().unwrap(),
            "--machine",
            "db:sienci-altmill-4x8",
            "--gcode",
            gcode.to_str().unwrap(),
        ],
        WITHIN,
    );
    assert!(status.success(), "{stderr}");
    let mut received = events.as_os_str().to_owned();
    received.push(".received");
    let lines = std::fs::read_to_string(received).unwrap();
    assert!(lines.contains("$132=210.000"), "the mill's lines: {lines}");
    assert!(
        !lines.contains("$32=1"),
        "no laser mode for a mill: {lines}"
    );
    assert_eq!(processes_in(&dir).trim(), "", "a process is left");
}
