//! Acceptance tests of spec anjs part A1 (`specs/anjs-limit-home-door-estop-inputs/specification.md`) for `machsim-ctl`:
//! homing and hard limits from a program (criteria 4 to 10 and 35). The gate runs the first tests of each pair against
//! `tests/stand-in/grblhal_stand_in.py`; the second, `#[ignore]`d, needs the built simulator and runs the same body. What
//! the two firmwares may answer differently is not asserted: positions, alarms, the order of the events and the homed axes
//! are. Expected values are the spec's, written by hand.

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
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("anjs-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What a run left: the event file text, the dump and the rebased event file.
struct Outcome {
    events: String,
    dump: Value,
    dump_text: String,
    rebased: String,
}

/// Runs `machsim-ctl run` with `extra` flags on the program `lines`, in a scratch folder named `name`.
fn run(name: &str, real: bool, lines: &[&str], extra: &[&str]) -> Outcome {
    let (status, stderr, dir) = launch(name, real, lines, extra);
    assert!(status.success(), "{status} {stderr}");
    let dump_text = std::fs::read_to_string(dir.join("d.json")).unwrap();
    Outcome {
        events: std::fs::read_to_string(dir.join("e.txt")).unwrap(),
        dump: serde_json::from_str(&dump_text).unwrap(),
        dump_text,
        rebased: std::fs::read_to_string(dir.join("r.txt")).unwrap(),
    }
}

/// The same run with whatever end it takes: the exit status, what it wrote to stderr, and the scratch folder.
fn launch(
    name: &str,
    real: bool,
    lines: &[&str],
    extra: &[&str],
) -> (std::process::ExitStatus, String, PathBuf) {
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
    (status, stderr, dir)
}

const HOME: &str = "tests/fixtures/scenarios/limits-home.toml";
const HARD: &str = "tests/fixtures/scenarios/limits-hard.toml";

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

fn homing_program(real: bool, name: &str) -> Outcome {
    let out = run(name, real, &["$H"], &["--scenario", HOME]);
    // Criterion 4: homed X, Y and Z, the machine at 0 within one step, no alarm.
    assert_eq!(out.dump["homed"], serde_json::json!(["x", "y", "z"]));
    for axis in ["x", "y", "z"] {
        near(&out.dump["position"][axis], 0.0);
    }
    assert_eq!(out.dump["alarms"], serde_json::json!([]));
    assert_eq!(tagged(&out.events, "H").len(), 1, "{}", out.events);
    assert!(tagged(&out.events, "H")[0].ends_with("H XYZ 1"));
    // Z first, then X and Y: the first N line of the run is Z's, a press and a release per phase.
    let letters: Vec<&str> = tagged(&out.events, "N")
        .iter()
        .map(|line| line.split_whitespace().nth(2).unwrap())
        .collect();
    // Y is nearer to its switch than X (the starts are 100 and 150 mm), so Y presses first and X joins it; the pull-off
    // and the locate move both the same distance.
    assert_eq!(
        letters,
        ["Z", "-", "Z", "-", "Y", "XY", "-", "XY", "-"],
        "{letters:?}"
    );
    assert_eq!(
        out.dump["inputs"].as_array().unwrap().len(),
        letters.len(),
        "{}",
        out.dump_text
    );
    out
}

#[test]
fn c4_a_program_that_homes_ends_at_zero_with_every_axis_homed() {
    homing_program(false, "c4");
}

#[test]
#[ignore = "anjs criterion 4: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c4_a_program_that_homes_ends_at_zero_with_every_axis_homed_on_the_built_simulator() {
    let out = homing_program(true, "c4-real");
    // On the real firmware `MPos` agrees with the machine after homing.
    assert_eq!(
        out.dump["firmware"]["status"]["mpos"],
        serde_json::json!([0.0, 0.0, 0.0])
    );
}

/// Criterion 5: before each press the axis made exactly the steps to its switch, none after it.
fn presses_on_the_step(events: &str) {
    // The first seek: Z from -50 to the switch at +1 (51 mm), X from 150 to -1 and Y from 100 to -1, at 250 steps/mm.
    let mut counts = [0_i64; 3];
    let mut first_press = [None; 3];
    for line in events.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.get(1) {
            Some(&"S") => {
                let (mask, dir): (u8, u8) = (words[2].parse().unwrap(), words[3].parse().unwrap());
                for (axis, count) in counts.iter_mut().enumerate() {
                    if mask >> axis & 1 == 1 {
                        *count += if dir >> axis & 1 == 1 { -1 } else { 1 };
                    }
                }
            }
            Some(&"N") if words[2] != "-" => {
                for (axis, letter) in ["X", "Y", "Z"].into_iter().enumerate() {
                    if words[2].contains(letter) && first_press[axis].is_none() {
                        first_press[axis] = Some(counts[axis]);
                    }
                }
            }
            _ => {}
        }
    }
    assert_eq!(first_press, [Some(-37_750), Some(-25_250), Some(12_750)]);
}

#[test]
fn c5_each_axis_stops_on_the_step_that_presses_its_switch() {
    let out = homing_program(false, "c5");
    presses_on_the_step(&out.events);
}

#[test]
#[ignore = "anjs criterion 5: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c5_each_axis_stops_on_the_step_that_presses_its_switch_on_the_built_simulator() {
    let out = homing_program(true, "c5-real");
    presses_on_the_step(&out.events);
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

#[test]
#[ignore = "anjs criterion 6: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c6_two_runs_one_under_load_have_the_same_steps_inputs_and_dump() {
    let quiet = run(
        "c6-a",
        true,
        &["$H"],
        &["--scenario", HOME, "--tcp", "49714"],
    );
    let loaded = {
        let _load = Load::start();
        run(
            "c6-b",
            true,
            &["$H"],
            &["--scenario", HOME, "--tcp", "49714"],
        )
    };
    let keep = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|line| matches!(line.split_whitespace().nth(1), Some("S" | "N" | "H")))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(keep(&quiet.rebased), keep(&loaded.rebased));
    assert_eq!(quiet.dump_text, loaded.dump_text);
}

fn hard_limit(real: bool, name: &str) {
    let out = run(name, real, &["$H", "G0 X-5"], &["--scenario", HARD]);
    let alarms = out.dump["alarms"].as_array().unwrap();
    assert_eq!(alarms.len(), 1, "{}", out.dump_text);
    assert_eq!(alarms[0]["code"], 1);
    let states = out.dump["states"].as_array().unwrap();
    assert_eq!(states.last().unwrap()["state"], "alarm", "{states:?}");
    assert_eq!(out.dump["firmware"]["status"]["pins"], "X");
    near(&out.dump["position"]["x"], -1.0);
    // The last step of the run is the one that pressed the switch.
    let last = out
        .events
        .lines()
        .rfind(|line| line.split_whitespace().nth(1) == Some("S"))
        .unwrap();
    let before_alarm: Vec<&str> = out.events.lines().collect();
    let at = before_alarm.iter().position(|line| *line == last).unwrap();
    assert!(
        before_alarm[at + 1].ends_with(" N X"),
        "{:?}",
        &before_alarm[at..]
    );
}

#[test]
fn c8_a_move_into_a_switch_with_hard_limits_is_alarm_1_on_the_last_step() {
    hard_limit(false, "c8");
}

#[test]
#[ignore = "anjs criterion 8: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c8_a_move_into_a_switch_with_hard_limits_is_alarm_1_on_the_last_step_on_the_built_simulator() {
    hard_limit(true, "c8-real");
}

fn passes_the_switch(real: bool, name: &str) {
    let out = run(name, real, &["$H", "G0 X-5"], &["--scenario", HOME]);
    assert_eq!(out.dump["alarms"], serde_json::json!([]));
    near(&out.dump["position"]["x"], -5.0);
    let warnings = out.dump["warnings"].as_array().unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w["kind"] == "out_of_travel" && w["axis"] == "x"),
        "{warnings:?}"
    );
}

#[test]
fn c9_without_hard_limits_the_machine_passes_the_switch() {
    passes_the_switch(false, "c9");
}

#[test]
#[ignore = "anjs criterion 9: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c9_without_hard_limits_the_machine_passes_the_switch_on_the_built_simulator() {
    passes_the_switch(true, "c9-real");
}

#[test]
#[ignore = "anjs criterion 10: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c10_soft_limits_after_homing_refuse_a_move_and_no_switch_changes() {
    let out = run(
        "c10-real",
        true,
        &["$H", "$20=1", "G0 X400"],
        &["--scenario", HOME],
    );
    let n_after_homing = tagged(&out.events, "N").len();
    assert_eq!(
        n_after_homing, 9,
        "no switch changes after the homing: {}",
        out.events
    );
    // The firmware's soft limit: ALARM:2 (or error:15 for a jog; the program is not a jog).
    let codes: Vec<i64> = out.dump["alarms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["code"].as_i64().unwrap())
        .collect();
    assert_eq!(codes, [2], "{}", out.dump_text);
}

fn vf1_program(real: bool, name: &str) {
    let out = run(
        name,
        real,
        &["$H", "G0 X100 Y100"],
        &["--machine", "db:unclephil-volksfraese-vf1"],
    );
    assert_eq!(out.dump["homed"], serde_json::json!(["x", "y", "z"]));
    near(&out.dump["position"]["x"], 100.0);
    near(&out.dump["position"]["y"], 100.0);
    near(&out.dump["position"]["z"], 0.0);
    assert_eq!(out.dump["alarms"], serde_json::json!([]));
}

#[test]
fn c35_homing_works_in_the_program_source_on_the_volksfraese() {
    vf1_program(false, "c35");
}

#[test]
#[ignore = "anjs criterion 35: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c35_homing_works_in_the_program_source_on_the_volksfraese_on_the_built_simulator() {
    vf1_program(true, "c35-real");
}

fn without_switches(real: bool, name: &str) {
    // A search distance of 1.5 x 2 mm keeps the run short; the built-in machine has no switch.
    let out = run(
        name,
        real,
        &["$H"],
        &["--setup", "$22=9", "--setup", "$132=2"],
    );
    let alarms = out.dump["alarms"].as_array().unwrap();
    assert_eq!(alarms.len(), 1, "{}", out.dump_text);
    assert_eq!(alarms[0]["code"], 9);
}

/// Frage 8jfp: the built-in machine has no home switches, so its setup turns homing off and the firmware refuses `$H`.
fn homing_is_off(real: bool, name: &str) {
    // In the program source the refused line ends the run with the firmware's answer; no step was made.
    let (status, stderr, dir) = launch(name, real, &["$H"], &[]);
    assert!(!status.success(), "{stderr}");
    assert!(
        stderr.contains("the firmware rejected `$H`: error:5"),
        "{stderr}"
    );
    let events = std::fs::read_to_string(dir.join("e.txt")).unwrap_or_default();
    assert!(tagged(&events, "S").is_empty(), "{events}");
    assert!(tagged(&events, "A").is_empty(), "{events}");
}

#[test]
fn c7_a_machine_without_switches_has_homing_off_and_does_not_move_on_h() {
    homing_is_off(false, "c7-off");
}

#[test]
#[ignore = "anjs criterion 7: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c7_a_machine_without_switches_has_homing_off_and_does_not_move_on_h_on_the_built_simulator() {
    homing_is_off(true, "c7-off-real");
}

#[test]
fn c7_homing_a_machine_without_switches_ends_in_alarm_9() {
    without_switches(false, "c7");
}

#[test]
#[ignore = "anjs criterion 7: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c7_homing_a_machine_without_switches_ends_in_alarm_9_on_the_built_simulator() {
    without_switches(true, "c7-real");
}

/// Review finding (power-on limit levels): a switch that is pressed at the power-on position is active from the first tick on:
/// the event file's first `N` line lies at tick 0, and the firmware's pins in the dump show it before any step.
fn pressed_at_power_on(real: bool, name: &str) {
    let dir = scratch(name);
    let config = dir.join("config");
    let copied = Command::new("cp")
        .arg("-r")
        .arg(root().join("config"))
        .arg(&dir)
        .status()
        .unwrap();
    assert!(copied.success());
    let machine = config.join("machines/limits-router.toml");
    let text = std::fs::read_to_string(&machine).unwrap();
    assert!(text.contains("start = 150"));
    // X starts on its switch (-1 mm), Y and Z where they were.
    std::fs::write(&machine, text.replace("start = 150", "start = -1")).unwrap();
    let scenario = dir.join("on.toml");
    std::fs::write(
        &scenario,
        format!(
            "format_version = 1\nconfig = \"{}\"\nmachine = \"limits-router\"\njob = \"limits-demo\"\n",
            config.display()
        ),
    )
    .unwrap();
    let out = run(
        &format!("{name}-run"),
        real,
        &["G4 P0"],
        &["--scenario", scenario.to_str().unwrap()],
    );
    let first = tagged(&out.events, "N");
    assert!(!first.is_empty(), "an N line at power-on: {}", out.events);
    assert!(
        first[0].ends_with(" N X"),
        "the first input change is X: {}",
        first[0]
    );
    // Before the program's first step, whatever the firmware's boot time.
    let first_step = out
        .events
        .lines()
        .position(|l| l.split_whitespace().nth(1) == Some("S"));
    let first_n = out
        .events
        .lines()
        .position(|l| l.split_whitespace().nth(1) == Some("N"))
        .unwrap();
    assert!(
        first_step.is_none_or(|step| first_n < step),
        "{}",
        out.events
    );
    if real {
        // The tap evaluates the switches in driver_init: the rebased event file has them at tick 0.
        let rebased = tagged(&out.rebased, "N");
        assert!(rebased[0].starts_with("0 N X"), "{}", out.rebased);
    }
    let inputs = out.dump["inputs"].as_array().unwrap();
    if real {
        assert_eq!(inputs[0]["time_ns"], 0, "{}", out.dump_text);
    }
    assert_eq!(
        inputs[0]["active"],
        serde_json::json!(["x"]),
        "{}",
        out.dump_text
    );
    assert!(
        out.dump["firmware"]["status"]["pins"]
            .to_string()
            .to_lowercase()
            .contains('x'),
        "the firmware's pins show X: {}",
        out.dump["firmware"]["status"]
    );
}

#[test]
fn a_switch_pressed_at_the_power_on_position_is_active_from_tick_0() {
    pressed_at_power_on(false, "pwr");
}

#[test]
#[ignore = "anjs power-on limit levels: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_switch_pressed_at_the_power_on_position_is_active_from_tick_0_on_the_built_simulator() {
    pressed_at_power_on(true, "pwr-real");
}
