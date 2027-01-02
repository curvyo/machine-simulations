//! Acceptance tests of spec zr2q part B (`specs/zr2q-grblhal-tool-change-sequences`, criteria 18 to 25): a macro changer against
//! the magazine of `atc-router`, Frage wap6 default D. The tests that need the built simulator are `#[ignore]`d (nightly); the
//! others run on the stand-in (the setup lines, the refusals) and on the recorded runs (`tool_change_macro_zr2q_b` in the core's
//! tests). The sequence is run by the real grblHAL and its macro plugin, never by our code. Expected values are the spec's.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::too_many_lines
)]

mod kbc_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use kbc_support::dialog::Load;
use kbc_support::*;
use serde_json::Value;

const PER_MM: f64 = 250.0;
/// Tolerance of the criterion: 0.02 mm, 5 steps.
const TOLERANCE: f64 = 0.02;

fn scenario() -> PathBuf {
    root().join("tests/fixtures/scenarios/tool-change-macro.toml")
}

fn program() -> PathBuf {
    root().join("tests/fixtures/tool-change-macro.nc")
}

/// One `machsim-ctl run --gcode` of the demo, with the files it wrote.
struct Done {
    ok: bool,
    stderr: String,
    raw: PathBuf,
    rebased: Vec<String>,
    dump: Value,
}

fn run_program(name: &str, scenario: &Path, real: bool) -> Done {
    let dir = scratch_in("zr2q-b", name);
    let (raw, rebased, dump) = (
        dir.join("raw.txt"),
        dir.join("rebased.txt"),
        dir.join("dump.json"),
    );
    let mut command = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"));
    command
        .args([
            "run",
            "--events",
            &text(&raw),
            "--rebased",
            &text(&rebased),
            "--dump",
            &text(&dump),
        ])
        .args(["--scenario", &text(scenario), "--gcode", &text(&program())])
        .args(["--speed", "0", "--exit-when-idle"])
        .current_dir(root());
    if !real {
        command.args(["--firmware", &text(&stand_in())]);
    }
    let output = command.output().unwrap();
    Done {
        ok: output.status.success(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        rebased: if rebased.exists() {
            read_lines(&rebased)
        } else {
            Vec::new()
        },
        dump: if dump.exists() {
            read_json(&dump)
        } else {
            Value::Null
        },
        raw,
    }
}

fn tag(line: &str) -> &str {
    line.split_whitespace().nth(1).unwrap_or("")
}

/// The machine position in mm after every step line (the machine powers on at 0, 0, 0).
fn path(events: &[String]) -> Vec<[f64; 3]> {
    let mut steps = [0_i64; 3];
    let mut out = Vec::new();
    for line in events.iter().filter(|line| tag(line) == "S") {
        let f: Vec<&str> = line.split_whitespace().collect();
        let (mask, dir): (u32, u32) = (f[2].parse().unwrap(), f[3].parse().unwrap());
        for (axis, at) in steps.iter_mut().enumerate() {
            if mask >> axis & 1 == 1 {
                *at += if dir >> axis & 1 == 1 { -1 } else { 1 };
            }
        }
        out.push(steps.map(|s| s as f64 / PER_MM));
    }
    out
}

/// The index after `from` of the first position within `TOLERANCE` of `target`.
fn reach(path: &[[f64; 3]], from: usize, target: [f64; 3]) -> usize {
    path.iter()
        .enumerate()
        .skip(from)
        .find(|(_, at)| (0..3).all(|axis| (at[axis] - target[axis]).abs() <= TOLERANCE))
        .unwrap_or_else(|| panic!("{target:?} is never reached after step {from}"))
        .0
}

fn lines_of(events: &[String], tags: &[&str]) -> Vec<String> {
    events
        .iter()
        .filter(|line| tags.contains(&tag(line)))
        .cloned()
        .collect()
}

/// What two runs must share (spec, "two runs"): the `T`, `U`, `A`, `R`, `P` and `W` lines, the steps and the end position.
fn story(done: &Done) -> (Vec<String>, usize, [f64; 3]) {
    let steps = path(&done.rebased);
    (
        lines_of(&done.rebased, &["T", "U", "A", "R", "P", "W"]),
        steps.len(),
        steps.last().copied().unwrap_or([0.0; 3]),
    )
}

/// A copy of `config/` in `dir` with `rack_x` of `atc-router` changed to `rack_x`, and a scenario that uses it.
fn moved_rack(dir: &Path, rack_x: &str) -> PathBuf {
    let config = config_with_ed3f_atc(dir);
    let shipped = fs::read_to_string(root().join("config/machines/atc-router.toml")).unwrap();
    fs::write(
        config.join("machines/atc-router.toml"),
        shipped.replace("rack_x = 150", &format!("rack_x = {rack_x}")),
    )
    .unwrap();
    let body = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"atc-router\"\ntools = \"atc-tools\"\n",
        config.display()
    );
    scenario_as(dir, "scenario.toml", &body)
}

// ------------------------------------------------------------------------------------------------------------------
// Criteria 18, 19 and 25 on the stand-in (no firmware needed).
// ------------------------------------------------------------------------------------------------------------------

#[test]
fn c18_c19_the_harness_sends_the_racks_parameters_after_the_settings_and_no_341() {
    let done = run_program("c19-stand-in", &scenario(), false);
    assert!(done.ok, "{}", done.stderr);
    let sent = read_lines(&received_path(&done.raw));
    assert!(
        sent.iter().all(|line| !line.starts_with("$341")),
        "{sent:?}"
    );
    let first = sent
        .iter()
        .position(|line| line.starts_with('#'))
        .expect("parameter lines");
    let expected = [
        "#<_tc_rack_x>=150",
        "#<_tc_rack_y>=380",
        "#<_tc_rack_z>=0",
        "#<_tc_pitch>=50",
        "#1001=1",
        "#1002=2",
        "#1003=3",
        "#1004=4",
        "#1005=5",
        "#1006=6",
    ];
    assert_eq!(sent[first..first + 10], expected, "{sent:?}");
    assert!(
        sent[..first].iter().all(|line| !line.starts_with('#')),
        "parameter lines come after the settings: {sent:?}"
    );
}

#[test]
fn c18_a_scenario_that_sets_341_fails_at_load_naming_file_line_and_column() {
    let dir = scratch_in("zr2q-b", "c18-341");
    let body = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"atc-router\"\nsettings = [\"$22=0\", \"$341=3\"]\n",
        root().join("config").display()
    );
    let scenario = scenario_as(&dir, "scenario.toml", &body);
    let done = run_program("c18-341-run", &scenario, false);
    assert!(!done.ok);
    let column = body.lines().nth(3).unwrap().find("\"$341").unwrap() + 1;
    let want = format!("scenario.toml:4:{column}: ");
    assert!(
        done.stderr.contains(&want) && done.stderr.contains("macro"),
        "{}",
        done.stderr
    );
}

#[test]
fn c25_a_macro_folder_without_tc_macro_fails_at_load_naming_the_key() {
    let dir = scratch_in("zr2q-b", "c25-folder");
    let config = config_with_ed3f_atc(&dir);
    let shipped = fs::read_to_string(root().join("config/machines/atc-router.toml")).unwrap();
    fs::write(config.join("machines/atc-router.toml"), &shipped).unwrap();
    fs::remove_file(config.join("macros/atc-router/tc.macro")).unwrap();
    let body = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"atc-router\"\n",
        config.display()
    );
    let scenario = scenario_as(&dir, "scenario.toml", &body);
    let done = run_program("c25-folder-run", &scenario, false);
    assert!(!done.ok);
    let (row, column) = shipped
        .lines()
        .enumerate()
        .find_map(|(i, line)| line.find("\"atc-router\"").map(|c| (i + 1, c + 1)))
        .unwrap();
    assert!(
        done.stderr
            .contains(&format!("atc-router.toml:{row}:{column}: "))
            && done.stderr.contains("tc.macro"),
        "{}",
        done.stderr
    );
}

#[test]
fn c25_a_macro_on_a_manual_machine_fails_at_load_naming_the_key() {
    let dir = scratch_in("zr2q-b", "c25-manual");
    let config = config_with_ed3f_atc(&dir);
    let hobby = fs::read_to_string(root().join("config/machines/hobby-router.toml")).unwrap();
    let changed = hobby.replacen("[changer]\n", "[changer]\nmacro = \"atc-router\"\n", 1);
    fs::write(config.join("machines/hobby-router.toml"), &changed).unwrap();
    let body = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"hobby-router\"\n",
        config.display()
    );
    let done = run_program(
        "c25-manual-run",
        &scenario_as(&dir, "scenario.toml", &body),
        false,
    );
    assert!(!done.ok);
    assert!(
        done.stderr.contains("hobby-router.toml:")
            && done.stderr.contains("`macro` is only for kind"),
        "{}",
        done.stderr
    );
}

// ------------------------------------------------------------------------------------------------------------------
// The real firmware (ignored): criteria 18 to 20, 22 to 24.
// ------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "criterion 18: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c18_the_firmware_reports_an_atc_and_has_the_racks_numbers() {
    let dir = scratch_in("zr2q-b", "c18-real");
    let mut ctl = Ctl::start(&dir, &scenario(), true, &["--tcp", "0", "--speed", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    let info = sender.command("$I");
    assert!(info.iter().any(|line| line.contains("ATC=1")), "{info:?}");
    // The firmware holds what the harness sent: `(print, ...)` writes a parameter as a message.
    let reply = sender
        .command("(print,#<_tc_rack_x> #<_tc_rack_y> #<_tc_rack_z> #<_tc_pitch> #1001 #1006)");
    assert!(
        reply
            .iter()
            .any(|line| line == "[MSG:150.000 380.000 0.000 50.000 1.000 6.000]"),
        "{reply:?}"
    );
    sender.raw(&[0x06]);
    ctl.stop();
}

/// The waypoints of criterion 20 in order, as indexes into the path; returns the index of the last one.
fn waypoints(path: &[[f64; 3]], rack_x: f64) -> usize {
    let (slot1, slot2) = (rack_x, rack_x + 50.0);
    let mut at = reach(path, 0, [300.0, 300.0, -20.0]);
    for target in [
        [slot1, 380.0, 0.0],
        [slot1, 380.0, 15.0],
        [slot2, 380.0, 0.0],
        [slot2, 380.0, 15.0],
        [420.0, 330.0, 15.0],
        [420.0, 330.0, -90.0],
        [420.0, 330.0, 15.0],
        [300.0, 300.0, -20.0],
    ] {
        at = reach(path, at, target);
    }
    at
}

#[test]
#[ignore = "criterion 20: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c20_c22_c24_a_change_with_t1_in_the_spindle_drops_picks_measures_and_returns() {
    let done = run_program("c20", &scenario(), true);
    assert!(done.ok, "{}", done.stderr);
    let path = path(&done.rebased);
    let last = waypoints(&path, 150.0);
    // T 2 comes after the macro's last move and none before its first.
    let t2 = done
        .rebased
        .iter()
        .position(|line| line.ends_with(" T 2"))
        .expect("T 2");
    let steps_before: usize = done.rebased[..t2]
        .iter()
        .filter(|line| tag(line) == "S")
        .count();
    assert!(
        steps_before > last,
        "T 2 came with step {steps_before}, the return ended at {last}"
    );
    let t1 = done
        .rebased
        .iter()
        .position(|line| line.ends_with(" T 1"))
        .expect("T 1 of M61");
    assert!(t1 < t2);
    assert_eq!(done.dump["tool"], 2);
    // `?` never said `Tool`: the firmware never entered that state, and the file writes no `R tool`.
    assert!(done.rebased.iter().all(|line| !line.ends_with(" R tool")));
    assert!(
        done.dump
            .get("states")
            .is_none_or(|states| states.to_string().find("tool").is_none())
    );
    // Criterion 22.
    let changer = &done.dump["changer"];
    assert_eq!(changer["in_spindle"], 2);
    assert_eq!(changer["source"], "model");
    let slots = changer["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 6);
    for (index, slot) in slots.iter().enumerate() {
        assert_eq!(slot["present"], index != 1, "{slots:?}");
    }
    // Criterion 24: the macro's own step names, in order, one per step.
    assert_eq!(
        done.dump["messages"],
        serde_json::json!(["drop", "pick", "measure", "return"])
    );
}

#[test]
#[ignore = "criterion 19: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c19_a_rack_moved_by_50_mm_moves_the_slot_moves_by_50_mm_with_the_macro_unchanged() {
    let dir = scratch_in("zr2q-b", "c19-moved");
    let scenario = moved_rack(&dir, "200");
    let moved = run_program("c19-moved-run", &scenario, true);
    assert!(moved.ok, "{}", moved.stderr);
    waypoints(&path(&moved.rebased), 200.0);
    let macro_text = |config: &Path| fs::read(config.join("macros/atc-router/tc.macro")).unwrap();
    assert_eq!(
        macro_text(&dir.join("config")),
        macro_text(&root().join("config")),
        "the macro is the shipped one"
    );
}

#[test]
#[ignore = "criterion 20, 1: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c20_two_runs_one_beside_eight_busy_loops_write_the_same_story() {
    let quiet = run_program("c20-quiet", &scenario(), true);
    let loaded = {
        let _load = Load::start(8);
        run_program("c20-load", &scenario(), true)
    };
    assert!(quiet.ok && loaded.ok, "{} {}", quiet.stderr, loaded.stderr);
    assert_eq!(story(&quiet), story(&loaded));
    assert_eq!(quiet.dump["messages"], loaded.dump["messages"]);
    assert_eq!(quiet.dump["changer"], loaded.dump["changer"]);
}

fn failing_scenario(name: &str, level: &str) -> PathBuf {
    let dir = scratch_in("zr2q-b", name);
    // `line = 3`: the third line a sender sends is the `T2 M6`, as in the part A-ii scenarios.
    let body = format!(
        "format_version = 1\n\nconfig = \"{}\"\nmachine = \"atc-router\"\ntools = \"atc-tools\"\n\n[[fault]]\nid = \"setter-{level}\"\nkind = \"input\"\npin = \"probe\"\nlevel = \"{level}\"\nline = 3\n",
        root().join("config").display()
    );
    scenario_as(&dir, "scenario.toml", &body)
}

/// A test sender over TCP: `M61 Q1`, a move, `T2 M6`; returns the firmware's reply to the change and the files of the run.
fn sender_run(name: &str, scenario: &Path) -> (Vec<String>, Done) {
    let dir = scratch_in("zr2q-b", name);
    let rebased = dir.join("rebased.txt");
    let mut ctl = Ctl::start(
        &dir,
        scenario,
        true,
        &["--tcp", "0", "--speed", "0", "--rebased", &text(&rebased)],
    );
    let mut sender = Sender::connect(ctl.tcp());
    // The change is about a hundred seconds of wall time (the simulator's pace), longer than the default wait.
    sender.writer.set_read_timeout(Some(LONG)).unwrap();
    assert_eq!(
        sender.command("M61 Q1").last().map(String::as_str),
        Some("ok")
    );
    assert_eq!(
        sender
            .command("G90 G0 X300 Y300 Z-20")
            .last()
            .map(String::as_str),
        Some("ok")
    );
    let reply = sender.command("T2 M6");
    let dump = ctl.dump_now();
    sender.raw(&[0x06]);
    ctl.stop();
    let done = Done {
        ok: true,
        stderr: String::new(),
        raw: ctl.events.clone(),
        rebased: read_lines(&rebased),
        dump,
    };
    (reply, done)
}

#[test]
#[ignore = "criterion 23: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c23_a_setter_that_is_closed_is_alarm_4_and_one_that_is_never_hit_is_alarm_5_and_error_9() {
    for (level, alarm) in [("on", 4), ("off", 5)] {
        let scenario = failing_scenario(&format!("c23-{level}"), level);
        let (reply, quiet) = sender_run(&format!("c23-{level}-quiet"), &scenario);
        let (loaded_reply, loaded) = {
            let _load = Load::start(8);
            sender_run(&format!("c23-{level}-load"), &scenario)
        };
        for (reply, done) in [(&reply, &quiet), (&loaded_reply, &loaded)] {
            assert_eq!(
                reply.last().map(String::as_str),
                Some("error:9"),
                "{reply:?}"
            );
            assert!(reply.contains(&format!("ALARM:{alarm}")), "{reply:?}");
            assert_eq!(
                done.dump["alarms"].as_array().unwrap().len(),
                1,
                "{}",
                done.dump["alarms"]
            );
            assert_eq!(done.dump["alarms"][0]["code"], alarm);
            assert_eq!(done.dump["faults"][0]["fired"], true);
            assert_eq!(done.dump["faults"][0]["effect"], "firmware");
            assert_eq!(done.dump["tool"], 1, "T2 never came");
            let messages = done.dump["messages"].as_array().unwrap();
            let warned = messages
                .iter()
                .any(|m| m == "Warning: error 9 in macro P99.macro");
            assert_eq!(warned, alarm == 5 || alarm == 4, "{messages:?}");
            assert!(done.rebased.iter().all(|line| !line.ends_with(" T 2")));
        }
        if level == "off" {
            // The machine stands at the setter's search end: X 420, Y 330, Z at the end of the probe travel (-120).
            let p = &quiet.dump["position"];
            assert_eq!(
                (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap()),
                (420.0, 330.0)
            );
            assert!((p["z"].as_f64().unwrap() - -120.0).abs() <= 0.01, "{p}");
        }
        assert_eq!(story(&quiet), story(&loaded), "level {level}");
        assert_eq!(quiet.dump["messages"], loaded.dump["messages"]);
    }
}
