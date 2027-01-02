//! Spec ds2m part A (`specs/ds2m-lost-steps-rate-and-acceleration-limits/specification.md`) for `machsim-ctl`: criteria 6, 6a, 9
//! to 13 on the built grblHAL (`#[ignore]`, nightly) and the refusals of criterion 12 (no firmware starts). Expected values are
//! the spec's, written by hand; every recorded run is also compared with the core's reading of its fixture.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

mod kbc_support;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use kbc_support::*;
use machsim_core::config::parse_machine;
use machsim_core::dump::{self, Input, LineCounts, Reads, Reason, Transport};
use machsim_core::{ClockRate, parse_events};
use serde_json::Value;

const CONFIG: &str = "tests/fixtures/lost-steps-config";
const LEVELS: &str = "tests/fixtures/scenarios/lost-steps-levels.toml";
const HOME: &str = "tests/fixtures/scenarios/lost-steps-home.toml";

/// What a run of `machsim-ctl run` left.
struct Outcome {
    dump: Value,
    rebased: String,
}

/// `machsim-ctl run --gcode <program> --speed 0 --exit-when-idle` with `extra` flags, in the scratch folder `name`.
fn run(name: &str, program: &Path, extra: &[&str]) -> Outcome {
    let dir = scratch_in("ds2m", name);
    let (dump, rebased) = (dir.join("d.json"), dir.join("r.txt"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--speed", "0", "--exit-when-idle", "--events"])
        .arg(dir.join("e.txt"))
        .arg("--rebased")
        .arg(&rebased)
        .arg("--dump")
        .arg(&dump)
        .arg("--gcode")
        .arg(program)
        .args(extra)
        .current_dir(root())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(300);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < end, "machsim-ctl did not end");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "{status}: {}", read_stderr(&mut child));
    Outcome {
        dump: read_json(&dump),
        rebased: std::fs::read_to_string(rebased).unwrap(),
    }
}

fn read_stderr(child: &mut std::process::Child) -> String {
    let mut text = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        std::io::Read::read_to_string(&mut stderr, &mut text).unwrap();
    }
    text
}

/// A program file in the scratch folder `name`.
fn program(name: &str, lines: &[&str]) -> PathBuf {
    let path = scratch_in("ds2m-p", name).join("p.nc");
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    path
}

fn warnings(dump: &Value) -> Vec<Value> {
    dump["warnings"].as_array().unwrap().clone()
}

/// The core's reading of a committed recording on `machine` (`<CONFIG>/machines/<machine>.toml`).
fn core_dump(recording: &str, machine: &str) -> Value {
    let text =
        std::fs::read_to_string(root().join(CONFIG).join(format!("machines/{machine}.toml")))
            .unwrap();
    let machine = parse_machine(machine, &text).unwrap().machine;
    let gz = root().join(format!("tests/fixtures/{recording}.events.txt.gz"));
    let text = Command::new("gzip")
        .arg("-dc")
        .arg(gz)
        .output()
        .unwrap()
        .stdout;
    let events = parse_events(&String::from_utf8(text).unwrap(), ClockRate::GRBLHAL_SIM).unwrap();
    let dump = dump::build(&Input {
        reason: Reason::End,
        scenario: None,
        job: None,
        machine: &machine,
        events: &events,
        reads: &Reads::default(),
        lines: LineCounts::default(),
        transport: Transport::default(),
        tools: &machsim_core::cut::ToolTable::new(),
        sheet: None,
    });
    serde_json::from_str(&dump.to_line()).unwrap()
}

fn count(dump: &Value, kind: &str, axis: &str) -> usize {
    warnings(dump)
        .iter()
        .filter(|w| w["kind"] == kind && w["axis"] == axis)
        .count()
}

/// Criteria 6 and 7: a fresh run of the five levels has the warnings of the committed recording, every field exactly.
#[test]
#[ignore = "ds2m criterion 6: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c06_the_five_levels_of_a_fresh_run_warn_and_lose_steps_as_the_recording_does() {
    let fresh = run(
        "c06",
        &root().join("tests/fixtures/lost-steps-levels.nc"),
        &["--scenario", LEVELS],
    );
    let kept = core_dump("lost-steps-levels", "model-accel");
    assert_eq!(warnings(&fresh.dump), warnings(&kept));
    let all = warnings(&fresh.dump);
    assert_eq!(all.len(), 10);
    assert_eq!(all[0]["cause"], "accel");
    assert_eq!(all[0]["value"], 36.023);
    assert_eq!(all[1]["value"], 900.496);
    assert_eq!(all[5]["kind"], "lost_steps");
    assert_eq!(
        (all[5]["steps"].as_i64(), all[5]["value"].as_f64()),
        (Some(-128), Some(40.201))
    );
    assert_eq!(all[8]["steps"], 64);
    assert_eq!(fresh.dump["lost_steps"]["x"], -64);
    assert_eq!(fresh.dump["commanded"]["x"], 100.0);
    assert_eq!(fresh.dump["position"]["x"], 99.744);
}

/// Criterion 6a, the demo: Curvyo's pattern at three levels.
#[test]
#[ignore = "ds2m criterion 6a: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c06a_curvyos_pattern_is_silent_at_781_warns_at_976_and_loses_steps_at_1220() {
    let expect = [(781, 0, 0), (976, 12, 0), (1220, 12, 12)];
    for (level, near, lost) in expect {
        let fresh = run(
            &format!("c06a-{level}"),
            &root().join(format!("tests/fixtures/lost-steps-pattern-{level}.nc")),
            &["--config", CONFIG, "--machine", "model"],
        );
        for axis in ["x", "y"] {
            assert_eq!(
                count(&fresh.dump, "near_limit", axis),
                near,
                "{level} {axis}"
            );
            assert_eq!(
                count(&fresh.dump, "lost_steps", axis),
                lost,
                "{level} {axis}"
            );
        }
        let kept = core_dump(&format!("lost-steps-pattern-{level}"), "model");
        assert_eq!(warnings(&fresh.dump), warnings(&kept), "{level}");
        assert_eq!(fresh.dump["position"], kept["position"], "{level}");
        if level == 1220 {
            assert_eq!(
                fresh.dump["lost_steps"],
                serde_json::json!({"x": -384, "y": -384, "z": 0})
            );
            assert_eq!(fresh.dump["commanded"]["x"], 100.0);
            assert_eq!(fresh.dump["position"]["x"], 98.464);
            assert_eq!(fresh.dump["position"]["y"], 98.464);
        }
    }
}

/// Criterion 9: `$H` alone on the limits model stalls once per axis and ends with no offset; with a limit of 900 it does not.
#[test]
#[ignore = "ds2m criterion 9: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c09_homing_reports_one_stall_per_axis_and_ends_with_no_offset() {
    let home = program("c09", &["$H"]);
    let fresh = run("c09", &home, &["--scenario", HOME]);
    let lost: Vec<Value> = warnings(&fresh.dump)
        .into_iter()
        .filter(|w| w["kind"] == "lost_steps")
        .collect();
    let by_axis = |axis: &str| lost.iter().find(|w| w["axis"] == axis).unwrap().clone();
    for (axis, steps) in [("x", 64), ("y", 64), ("z", -128)] {
        assert_eq!(by_axis(axis)["steps"], steps, "{axis}");
        assert_eq!(by_axis(axis)["cause"], "rate");
        assert_eq!(by_axis(axis)["value"], 400.241);
    }
    assert_eq!(lost.len(), 3);
    assert_eq!(
        fresh.dump["lost_steps"],
        serde_json::json!({"x": 0, "y": 0, "z": 0})
    );
    assert_eq!(fresh.dump["position"], fresh.dump["commanded"]);

    let config = config_with_rate(&scratch_in("ds2m-c9", "config"), "limits-model", 900);
    let quiet = run(
        "c09-900",
        &home,
        &["--scenario", HOME, "--config", config.to_str().unwrap()],
    );
    assert!(
        warnings(&quiet.dump)
            .iter()
            .all(|w| w["kind"] != "lost_steps" && w["kind"] != "near_limit")
    );
}

/// A copy of the fixture config's machines in `dir/machines`, each passed through `edit` (its file stem and text).
fn copy_config(dir: &Path, edit: impl Fn(&str, String) -> String) -> PathBuf {
    let machines = dir.join("machines");
    std::fs::create_dir_all(&machines).unwrap();
    for entry in std::fs::read_dir(root().join(CONFIG).join("machines")).unwrap() {
        let path = entry.unwrap().path();
        let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let text = edit(&stem, std::fs::read_to_string(&path).unwrap());
        std::fs::write(machines.join(path.file_name().unwrap()), text).unwrap();
    }
    dir.to_path_buf()
}

/// A copy of the fixture config in `dir` whose `machine` has `max_rate = <rate>` where it had a limit.
fn config_with_rate(dir: &Path, machine: &str, rate: u32) -> PathBuf {
    copy_config(dir, |stem, text| {
        if stem != machine {
            return text;
        }
        let lines: Vec<String> = text
            .lines()
            .map(|line| {
                if line.starts_with("max_rate") {
                    format!("max_rate = {rate}")
                } else {
                    line.to_owned()
                }
            })
            .collect();
        lines.join("\n") + "\n"
    })
}

/// A copy of the fixture config in `dir` with the machine `plain`: `machine` without its `max_rate` and `max_accel` keys.
fn config_without_keys(dir: &Path, machine: &str, plain: &str) -> PathBuf {
    let config = copy_config(dir, |_, text| text);
    let text =
        std::fs::read_to_string(root().join(CONFIG).join(format!("machines/{machine}.toml")))
            .unwrap();
    let kept: Vec<&str> = text
        .lines()
        .filter(|line| !line.starts_with("max_rate") && !line.starts_with("max_accel"))
        .collect();
    std::fs::write(
        config.join(format!("machines/{plain}.toml")),
        kept.join("\n") + "\n",
    )
    .unwrap();
    config
}

/// Polls `?` until the firmware is idle at `x` (an `MPos` text such as `20.000`).
fn wait_idle_at(sender: &mut Sender, x: &str) {
    let end = Instant::now() + Duration::from_secs(60);
    while !sender.status().contains(&format!("<Idle|MPos:{x},")) {
        assert!(Instant::now() < end, "never idle at {x}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Criterion 9, the live half: a sender's `0x18` keeps the offset, `machsim-ctl reset` starts a run with none.
#[test]
#[ignore = "ds2m criterion 9: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c09_a_senders_reset_keeps_the_offset_and_machsim_ctl_reset_clears_it() {
    let dir = scratch_in("ds2m", "c09-reset");
    let scenario = root().join(HOME);
    let ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0", "--speed", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("$110=1000"), "ok");
    assert_eq!(sender.reply("G1 X20 F1000"), "ok");
    wait_idle_at(&mut sender, "20.000");
    assert_eq!(ctl.dump_now()["lost_steps"]["x"], -128);
    sender.raw(&[0x18]);
    sender.until("GrblHAL");
    assert_eq!(
        ctl.dump_now()["lost_steps"]["x"],
        -128,
        "a soft reset of the sender keeps the offset"
    );
    ctl.reset_ok();
    let after = ctl.dump_now();
    assert_eq!(
        after["lost_steps"],
        serde_json::json!({"x": 0, "y": 0, "z": 0})
    );
    assert_eq!(after["position"], after["commanded"]);
}

/// Criterion 10: each axis of a diagonal has its own stretch and is judged by its own rate and acceleration.
#[test]
#[ignore = "ds2m criterion 10: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c10_a_diagonal_is_judged_per_axis() {
    let leg = |name: &str, accel: u32, move_line: &str| {
        let (a, b) = (format!("$120={accel}"), format!("$121={accel}"));
        let file = program(name, &["$110=1220", "$111=1220", &a, &b, move_line]);
        run(
            name,
            &file,
            &["--config", CONFIG, "--machine", "model-accel"],
        )
    };
    let stalls = |outcome: &Outcome| -> Vec<Value> {
        warnings(&outcome.dump)
            .into_iter()
            .filter(|w| w["kind"] == "lost_steps")
            .collect()
    };
    let diagonal = leg("c10-diag-35", 35, "G1 X50 Y50 F1220");
    assert!(
        stalls(&diagonal).is_empty(),
        "{:?}",
        warnings(&diagonal.dump)
    );
    let straight = leg("c10-x-35", 35, "G1 X50 F1220");
    let lost = stalls(&straight);
    assert_eq!(lost.len(), 1, "{lost:?}");
    assert_eq!(
        (lost[0]["cause"].as_str(), lost[0]["value"].as_f64()),
        (Some("rate"), Some(1000.447))
    );
    let fast = stalls(&leg("c10-diag-47", 47, "G1 X50 Y50 F1220"));
    for axis in ["x", "y"] {
        let stall = fast
            .iter()
            .find(|w| w["axis"] == axis)
            .unwrap_or_else(|| panic!("no stall on {axis}: {fast:?}"));
        assert_eq!(stall["cause"], "accel");
    }
}

/// Criterion 11: the model changes nothing the firmware, the tap and the switches do.
#[test]
#[ignore = "ds2m criterion 11: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c11_the_limit_keys_change_no_event_step_or_tap_result() {
    let config = config_without_keys(&scratch_in("ds2m-c11", "config"), "model", "model-plain");
    let pattern = root().join("tests/fixtures/lost-steps-pattern-1220.nc");
    let config_text = config.to_str().unwrap();
    let with = run(
        "c11-with",
        &pattern,
        &["--config", CONFIG, "--machine", "model"],
    );
    let without = run(
        "c11-without",
        &pattern,
        &["--config", config_text, "--machine", "model-plain"],
    );
    assert_eq!(with.rebased, without.rebased);
    assert_eq!(with.dump["steps"], without.dump["steps"]);
    assert_eq!(without.dump.get("lost_steps"), None);
    assert_eq!(without.dump["position"], with.dump["commanded"]);
    let tap_only = |dump: &Value| -> Vec<Value> {
        warnings(dump)
            .into_iter()
            .filter(|w| w["kind"] != "near_limit" && w["kind"] != "lost_steps")
            .collect()
    };
    assert_eq!(tap_only(&with.dump), tap_only(&without.dump));

    // Homing, switches and the shut-off: the limits router with and without the limit of the limits model.
    let home = program("c11-home", &["$H"]);
    let plain = config_without_keys(
        &scratch_in("ds2m-c11", "config-home"),
        "limits-model",
        "limits-plain",
    );
    let scenario = root().join(HOME);
    let home_with = run("c11-hw", &home, &["--scenario", scenario.to_str().unwrap()]);
    let home_without = run(
        "c11-hp",
        &home,
        &[
            "--scenario",
            scenario.to_str().unwrap(),
            "--config",
            plain.to_str().unwrap(),
            "--machine",
            "limits-plain",
        ],
    );
    assert_eq!(home_with.rebased, home_without.rebased);
    assert_eq!(home_with.dump["homed"], home_without.dump["homed"]);
    assert_eq!(home_with.dump["steps"], home_without.dump["steps"]);
    assert_eq!(home_with.dump["inputs"], home_without.dump["inputs"]);
}

/// Criterion 12: a machine file with a limit key and another controller is refused with one line, before any process starts.
#[test]
fn c12_another_controller_is_refused_with_the_key_and_the_controller() {
    for controller in ["fluidnc", "linuxcnc", "g2core"] {
        let dir = scratch_in("ds2m", &format!("c12-{controller}"));
        let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
            .args([
                "run",
                "--controller",
                controller,
                "--config",
                CONFIG,
                "--machine",
                "model",
                "--events",
            ])
            .arg(dir.join("e.txt"))
            .args([
                "--firmware",
                "/nonexistent/firmware",
                "--gcode",
                "tests/fixtures/lost-steps-levels.nc",
            ])
            .current_dir(root())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{controller}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let lines: Vec<&str> = stderr.lines().collect();
        assert_eq!(lines.len(), 1, "{controller}: {stderr}");
        assert!(
            lines[0].contains("`max_rate`") && lines[0].contains(controller),
            "{controller}: {stderr}"
        );
        assert!(
            !dir.join("e.txt").exists(),
            "{controller}: a process wrote events"
        );
    }
}

/// Criterion 12: a bad key is one line `<file>:<line>:<column>: <message>` and no process starts.
#[test]
fn c12_a_bad_key_in_the_machine_file_is_one_line_with_a_place() {
    let dir = scratch_in("ds2m", "c12-bad");
    let machines = dir.join("config/machines");
    std::fs::create_dir_all(&machines).unwrap();
    std::fs::write(
        machines.join("bad.toml"),
        "format_version = 1\nname = \"bad\"\n[axis.x]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 200\nlost_plus = 5\n[axis.y]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 200\n[axis.z]\nsteps_per_mm = 250\ntravel_min = -100\ntravel_max = 0\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--config"])
        .arg(dir.join("config"))
        .args(["--machine", "bad", "--events"])
        .arg(dir.join("e.txt"))
        .current_dir(root())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(
        stderr.contains("bad.toml:7:13") && stderr.contains("`lost_plus`"),
        "{stderr}"
    );
    assert!(!dir.join("e.txt").exists());
}

/// Criterion 13: two runs of level 5, one beside seven busy loops, write the same dump but for the TCP port.
#[test]
#[ignore = "ds2m criterion 13: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c13_a_run_beside_busy_loops_writes_the_same_dump() {
    let levels = root().join("tests/fixtures/lost-steps-levels.nc");
    let at_rest = run("c13-rest", &levels, &["--scenario", LEVELS]);
    let loaded = {
        let _load = kbc_support::dialog::Load::start(7);
        run("c13-load", &levels, &["--scenario", LEVELS])
    };
    let strip = |mut dump: Value| {
        dump["transport"]["tcp"] = Value::Null;
        serde_json::to_string(&dump).unwrap()
    };
    assert_eq!(at_rest.rebased, loaded.rebased);
    assert_eq!(strip(at_rest.dump.clone()), strip(loaded.dump));
    let again = core_dump("lost-steps-levels", "model-accel");
    assert_eq!(warnings(&at_rest.dump), warnings(&again));
}
