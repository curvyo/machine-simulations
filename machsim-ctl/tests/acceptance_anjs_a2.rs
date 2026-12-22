//! Acceptance tests of spec anjs part A2 (`specs/anjs-limit-home-door-estop-inputs/specification.md`) for `machsim-ctl`:
//! normally closed contacts (criterion 11), the shut-off switches of the Volksfraese VF1 (criterion 37 with the note of Frage
//! 7d31: the motors lose their power, the controller stays on and the firmware raises its hard limit alarm) and the home
//! switches of a laser (criterion 39). The first test of each pair runs against `tests/stand-in/grblhal_stand_in.py`; the
//! second, `#[ignore]`d, needs the built simulator and runs the same body. Expected values are the spec's, written by hand.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

#[path = "../../tests/support/reap.rs"]
mod reap;

const WITHIN: Duration = Duration::from_secs(120);

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// An empty directory below the target directory (the names are short: socket paths are limited on the CI runner).
fn scratch(name: &str) -> PathBuf {
    assert!(name.len() <= 14, "{name} is too long");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("anjs2-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What a run left: how it ended, what it said, the event file text, the dump and the rebased event file.
struct Outcome {
    success: bool,
    stderr: String,
    events: String,
    dump: Value,
    rebased: String,
}

/// Runs `machsim-ctl run` with `extra` flags on the program `lines`, in a scratch folder named `name`.
fn run(name: &str, real: bool, lines: &[&str], extra: &[&str]) -> Outcome {
    let dir = scratch(name);
    let program = dir.join("p.nc");
    std::fs::write(&program, lines.join("\n") + "\n").unwrap();
    let (events, dump, rebased) = (dir.join("e.txt"), dir.join("d.json"), dir.join("r.txt"));
    let mut command = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"));
    command
        .arg("run")
        .arg("--events")
        .arg(&events)
        .arg("--gcode")
        .arg(&program)
        .arg("--dump")
        .arg(&dump)
        .arg("--rebased")
        .arg(&rebased);
    if !real {
        command
            .arg("--firmware")
            .arg(root().join("tests/stand-in/grblhal_stand_in.py"));
    }
    let mut child = command
        .args(extra)
        .current_dir(root())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + WITHIN;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= end {
            reap::kill_tree(&mut child);
            panic!("machsim-ctl still running after {WITHIN:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    Outcome {
        success: status.success(),
        stderr,
        events: std::fs::read_to_string(&events).unwrap(),
        dump: serde_json::from_str(&std::fs::read_to_string(&dump).unwrap()).unwrap(),
        rebased: std::fs::read_to_string(&rebased).unwrap(),
    }
}

fn near(value: &Value, want: f64) {
    let got = value.as_f64().unwrap();
    assert!((got - want).abs() <= 0.004 + 1e-9, "{got} vs {want}");
}

/// The lines of `text` with this tag, as (tick, rest).
fn tagged<'a>(text: &'a str, tag: &str) -> Vec<&'a str> {
    text.lines()
        .filter(|line| line.split_whitespace().nth(1) == Some(tag))
        .collect()
}

const VF1: [&str; 4] = ["--machine", "volksfraese-vf1", "--config", "config"];
const NC: &str = "tests/fixtures/scenarios/limits-nc.toml";

// ---- Criterion 37 (with the note of Frage 7d31): the shut-off switch cuts the motors, the controller stays on ----

fn into_the_rear_switch(real: bool, name: &str, extra: &[&str]) -> Outcome {
    let mut flags = VF1.to_vec();
    flags.extend(extra);
    let out = run(name, real, &["G0 Y500"], &flags);
    // The run ends non-zero and says which switch cut the motors, where.
    assert!(!out.success, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("Power cut: the shut-off switch Y max at Y 911.000"),
        "{}",
        out.stderr
    );
    // The last `S` is the step that reached Y 911.000 (455 + 114 000 / 250), the `N` and the `O` follow it at its tick.
    let lines: Vec<&str> = out.events.lines().collect();
    let last_step = lines
        .iter()
        .rposition(|line| line.split_whitespace().nth(1) == Some("S"))
        .unwrap();
    let tick = |line: &str| line.split_whitespace().next().unwrap().to_owned();
    assert!(
        lines[last_step + 1].ends_with(" N Y"),
        "{:?}",
        &lines[last_step..]
    );
    assert!(
        lines[last_step + 2].ends_with(" O y max"),
        "{:?}",
        &lines[last_step..]
    );
    assert_eq!(tick(lines[last_step]), tick(lines[last_step + 2]));
    let steps_y = lines
        .iter()
        .filter(|line| line.split_whitespace().nth(1) == Some("S"))
        .count();
    assert_eq!(
        steps_y, 114_000,
        "every step of Y up to the switch, none after"
    );
    // The dump names the switch; the machine stands at Y 911.000 while the firmware went on to the program's end (Y 500).
    assert_eq!(out.dump["power_cut"]["axis"], "y");
    assert_eq!(out.dump["power_cut"]["end"], "max");
    near(&out.dump["position"]["y"], 911.0);
    out
}

#[test]
fn c37_a_move_into_the_rear_switch_cuts_the_motors_and_ends_the_run_with_the_switch_named() {
    let out = into_the_rear_switch(false, "c37", &[]);
    // Without hard limits the firmware knows nothing: the controller stays on at the program's end.
    assert_eq!(out.dump["firmware"]["status"]["state"], "Idle");
    assert_eq!(out.dump["firmware"]["status"]["pins"], "Y");
    assert_eq!(out.dump["alarms"], serde_json::json!([]));
}

#[test]
#[ignore = "anjs criterion 37: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c37_a_move_into_the_rear_switch_cuts_the_motors_on_the_built_simulator() {
    let out = into_the_rear_switch(true, "c37-real", &[]);
    // The firmware believes it reached Y 500; the machine did not follow.
    assert_eq!(out.dump["firmware"]["status"]["mpos"][1], 500.0);
    assert_eq!(out.dump["firmware"]["status"]["pins"], "Y");
}

#[test]
fn c37_with_hard_limits_the_firmware_raises_its_own_limit_alarm() {
    let out = into_the_rear_switch(false, "c37-hard", &["--setup", "$21=1"]);
    let alarms = out.dump["alarms"].as_array().unwrap();
    assert_eq!(alarms.len(), 1, "{alarms:?}");
    assert_eq!(alarms[0]["code"], 1);
    assert_eq!(
        out.dump["states"].as_array().unwrap().last().unwrap()["state"],
        "alarm"
    );
}

#[test]
#[ignore = "anjs criterion 37: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c37_with_hard_limits_the_firmware_raises_its_own_limit_alarm_on_the_built_simulator() {
    let out = into_the_rear_switch(true, "c37-hardr", &["--setup", "$21=1"]);
    let alarms = out.dump["alarms"].as_array().unwrap();
    assert_eq!(alarms.len(), 1, "{alarms:?}");
    assert_eq!(alarms[0]["code"], 1);
}

#[test]
#[ignore = "anjs criterion 37: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c37_two_runs_one_under_load_end_on_the_same_step() {
    let quiet = into_the_rear_switch(true, "c37-a", &[]);
    let loaded = {
        let _load = Load::start();
        into_the_rear_switch(true, "c37-b", &[])
    };
    let keep = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|line| matches!(line.split_whitespace().nth(1), Some("S" | "N" | "O")))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(keep(&quiet.rebased), keep(&loaded.rebased));
}

/// Seven busy loops on the host for the length of the run.
struct Load(Vec<std::process::Child>);

impl Load {
    fn start() -> Load {
        Load(
            (0..7)
                .map(|_| {
                    Command::new("sh")
                        .args(["-c", "while :; do :; done"])
                        .spawn()
                        .unwrap()
                })
                .collect(),
        )
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        for child in &mut self.0 {
            drop(child.kill());
            drop(child.wait());
        }
    }
}

fn motors_stay_off(real: bool, name: &str) {
    // After the cut the firmware goes on: a move back to Y 0 is answered and believed, but no step moves the machine.
    let mut flags = VF1.to_vec();
    flags.extend(["--setup", "$22=0"]);
    let out = run(name, real, &["G0 Y500", "G0 Y0"], &flags);
    assert!(!out.success, "{}", out.stderr);
    near(&out.dump["position"]["y"], 911.0);
    near(&out.dump["firmware"]["status"]["mpos"][1].clone(), 0.0);
    assert_eq!(
        tagged(&out.events, "S").len(),
        114_000,
        "no step after the cut"
    );
}

#[test]
fn c37_the_motors_stay_off_while_the_firmware_goes_on_believing_it_moves() {
    motors_stay_off(false, "c37-off");
}

#[test]
#[ignore = "anjs criterion 37: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c37_the_motors_stay_off_while_the_firmware_goes_on_believing_it_moves_on_the_built_simulator() {
    motors_stay_off(true, "c37-offr");
}

// ---- Criterion 11: a normally closed contact ----

fn nc_at_power_on(real: bool, name: &str) {
    // `$5=0`: the firmware sees the released switch's input as active, `Pn:` shows X at power-on.
    let out = run(
        name,
        real,
        &["G4 P0"],
        &[
            "--machine",
            "limits-router-nc",
            "--config",
            "tests/fixtures/nc-config",
            "--setup",
            "$5=0",
        ],
    );
    assert_eq!(out.dump["firmware"]["status"]["pins"], "X");
    assert_eq!(
        tagged(&out.events, "N")[0].split_whitespace().last(),
        Some("X")
    );
    // `$5=1` inverts it: no pin at power-on.
    let out = run(
        &format!("{name}-1"),
        real,
        &["G4 P0"],
        &[
            "--machine",
            "limits-router-nc",
            "--config",
            "tests/fixtures/nc-config",
            "--setup",
            "$5=1",
        ],
    );
    assert_eq!(out.dump["firmware"]["status"]["pins"], "");
}

#[test]
fn c11_a_normally_closed_switch_shows_in_pn_with_5_0_and_not_with_5_1() {
    nc_at_power_on(false, "c11");
}

#[test]
#[ignore = "anjs criterion 11: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c11_a_normally_closed_switch_shows_in_pn_with_5_0_and_not_with_5_1_on_the_built_simulator() {
    nc_at_power_on(true, "c11-real");
}

fn nc_homes(real: bool, name: &str) {
    let out = run(name, real, &["$H"], &["--scenario", NC]);
    assert_eq!(out.dump["homed"], serde_json::json!(["x", "y", "z"]));
    for axis in ["x", "y", "z"] {
        near(&out.dump["position"][axis], 0.0);
    }
    assert_eq!(out.dump["alarms"], serde_json::json!([]));
    assert_eq!(tagged(&out.events, "H").len(), 1, "{}", out.events);
}

#[test]
fn c11_with_5_1_a_normally_closed_machine_homes() {
    nc_homes(false, "c11-home");
}

#[test]
#[ignore = "anjs criterion 11: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c11_with_5_1_a_normally_closed_machine_homes_on_the_built_simulator() {
    nc_homes(true, "c11-homer");
}

// ---- Criterion 39: a laser homes X and Y ----

fn laser_homes(real: bool, name: &str) {
    let out = run(
        name,
        real,
        &["$H"],
        &["--machine", "db:longer-ray5-20w", "--config", "config"],
    );
    assert!(out.success, "{}", out.stderr);
    assert_eq!(out.dump["homed"], serde_json::json!(["x", "y"]));
    near(&out.dump["position"]["x"], 0.0);
    near(&out.dump["position"]["y"], 0.0);
    // No step on Z (the bit 4 of the step mask) and no warning about a switch Z lacks.
    for line in tagged(&out.events, "S") {
        let mask: u8 = line.split_whitespace().nth(2).unwrap().parse().unwrap();
        assert_eq!(mask & 4, 0, "{line}");
    }
    let warnings = out.dump["warnings"].as_array().unwrap();
    assert!(
        !warnings
            .iter()
            .any(|w| w["kind"] == "homing_without_switch"),
        "{warnings:?}"
    );
    assert_eq!(
        tagged(&out.events, "H")[0].split_whitespace().last(),
        Some("1")
    );
    assert!(
        tagged(&out.events, "H")[0].contains(" H XY "),
        "{}",
        out.events
    );
}

#[test]
fn c39_a_catalog_laser_with_homing_homes_x_and_y_and_not_z() {
    laser_homes(false, "c39");
}

#[test]
#[ignore = "anjs criterion 39: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c39_a_catalog_laser_with_homing_homes_x_and_y_and_not_z_on_the_built_simulator() {
    laser_homes(true, "c39-real");
}
