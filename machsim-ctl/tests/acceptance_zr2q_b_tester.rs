//! Black-box acceptance tests of zr2q part B (`specs/zr2q-grblhal-tool-change-sequences/specification.md`, criteria 18 to 25
//! under Frage wap6 D and Frage kbxs A), written from the specification before the implementation was read. Criterion 21 (the
//! 3D scene) is not here: it needs the renderer. The default tests read refusals at load and the recorded dumps of the real
//! firmware; the `#[ignore]` tests run the built simulator (`scripts/build_grblhal.sh`) and the macro's moves.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::too_many_lines,
    clippy::needless_pass_by_value,
    clippy::similar_names
)]

mod kbc_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

use kbc_support::dialog::Run;
use kbc_support::*;
use serde_json::Value;

/// Tolerance of a position in mm (one step is 0.004 mm on atc-router).
const MM: f64 = 0.02;
/// Steps per mm of every axis of atc-router.
const PER_MM: f64 = 250.0;

/// The program of tests/fixtures/tool-change-macro.nc (the demo), and the scenario that runs it.
fn demo_program() -> PathBuf {
    root().join("tests/fixtures/tool-change-macro.nc")
}

fn demo_scenario() -> PathBuf {
    root().join("tests/fixtures/scenarios/tool-change-macro.toml")
}

// ------------------------------------------------------------------------------------------------------------------
// Helpers: files, refusals at load, the event file.
// ------------------------------------------------------------------------------------------------------------------

/// Copies a folder tree (the config of a test is changed in a copy, never in the repository).
fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            fs::copy(&path, &target).unwrap();
        }
    }
}

/// A copy of the repository's config folder in `dir/config`.
fn config_copy(dir: &Path) -> PathBuf {
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    config
}

/// A scenario for atc-router with `tools = "atc-tools"`, the given config folder and extra lines after the header.
fn atc_scenario(dir: &Path, name: &str, config: &Path, extra: &str) -> PathBuf {
    let body = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"atc-router\"\ntools = \"atc-tools\"\n{extra}",
        config.display()
    );
    scenario_as(dir, name, &body)
}

/// `run` on a scenario that must be refused at load (the refusal comes before any firmware starts): the stderr of it.
fn refused(scenario: &Path) -> String {
    let dir = scenario.parent().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args([
            "run",
            "--events",
            dir.join("refused-events.txt").to_str().unwrap(),
        ])
        .args(["--dump", dir.join("refused-dump.json").to_str().unwrap()])
        .args(["--scenario", scenario.to_str().unwrap()])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(!output.status.success(), "{} loaded", scenario.display());
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `run --print-scenario`: the scenario as the run would take it (a positive load check).
fn loads(scenario: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--events", "/dev/null", "--print-scenario"])
        .args(["--scenario", scenario.to_str().unwrap()])
        .current_dir(root())
        .output()
        .unwrap()
}

/// The 1-based line of the first line of `file` that contains `needle`.
fn line_of(file: &Path, needle: &str) -> usize {
    fs::read_to_string(file)
        .unwrap()
        .lines()
        .position(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("{needle} is not in {}", file.display()))
        + 1
}

fn fields(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

fn tag(line: &str) -> &str {
    fields(line).get(1).copied().unwrap_or("")
}

/// The machine position in mm after every `S` (step) line of an event file; the machine powers on at 0, 0, 0 (mask bit 0
/// X, 1 Y, 2 Z; a direction bit set is the negative way).
fn path(events: &[String]) -> Vec<[f64; 3]> {
    let mut steps = [0_i64; 3];
    let mut out = Vec::new();
    for line in events.iter().filter(|line| tag(line) == "S") {
        let f = fields(line);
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

/// The index after `from` of the first step at `target` (within `MM` on every axis); panics when it is never reached.
fn reach(path: &[[f64; 3]], from: usize, target: [f64; 3]) -> usize {
    path.iter()
        .enumerate()
        .skip(from)
        .find(|(_, at)| (0..3).all(|axis| (at[axis] - target[axis]).abs() <= MM))
        .unwrap_or_else(|| panic!("{target:?} is never reached after step {from}"))
        .0
}

/// The number of `S` lines before the line index `at` of an event file.
fn steps_before(events: &[String], at: usize) -> usize {
    events[..at].iter().filter(|line| tag(line) == "S").count()
}

/// The texts of the `W` lines (the firmware's messages as the event file has them).
fn w_texts(events: &[String]) -> Vec<String> {
    events
        .iter()
        .filter(|line| tag(line) == "W")
        .map(|line| line.splitn(3, ' ').nth(2).unwrap_or("").to_owned())
        .collect()
}

/// The lines of a recorded event file (a `.gz` one is decoded by `gzip`).
fn read_events(path: &Path) -> Vec<String> {
    if path.extension().is_some_and(|e| e == "gz") {
        let out = Command::new("gzip").arg("-dc").arg(path).output().unwrap();
        assert!(out.status.success(), "gzip -dc {}", path.display());
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_owned)
            .collect()
    } else {
        read_lines(path)
    }
}

/// The texts of a dump's `messages` array (a missing key is an empty list).
fn dump_messages(dump: &Value) -> Vec<String> {
    dump.get("messages")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |all| {
            all.iter().map(|m| m.as_str().unwrap().to_owned()).collect()
        })
}

// ------------------------------------------------------------------------------------------------------------------
// The demo: `machsim-ctl run` with `--gcode`, as the guide has it.
// ------------------------------------------------------------------------------------------------------------------

struct Demo {
    rebased: Vec<String>,
    dump: Value,
}

/// One run of `scenario` with the program `gcode`, the guide's command (speed 0, exit when idle), files in `dir`.
fn demo(dir: &Path, scenario: &Path, gcode: &Path) -> Demo {
    let raw = dir.join("raw.txt");
    let rebased = dir.join("run.txt");
    let dump = dir.join("end.json");
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--scenario", scenario.to_str().unwrap()])
        .args(["--gcode", gcode.to_str().unwrap(), "--speed", "0"])
        .args(["--exit-when-idle", "--events", raw.to_str().unwrap()])
        .args(["--rebased", rebased.to_str().unwrap()])
        .args(["--dump", dump.to_str().unwrap()])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "machsim-ctl run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Demo {
        rebased: read_events(&rebased),
        dump: read_json(&dump),
    }
}

/// The waypoints of the macro's moves of the demo, in the order the spec's criterion 20 names them (machine mm). The
/// program first moves to X 300 Y 300 Z -20, the macro lifts to Z 15 (`rack_z` plus 15), drops T1 at slot 1 (X 150, Y 380),
/// picks T2 at slot 2 (X 200), probes the setter (X 420, Y 330; contact at the pad's top, Z -90), returns to X 300, Y 300,
/// Z -20; the program then moves to X 120.
fn criterion_20_waypoints() -> Vec<[f64; 3]> {
    vec![
        [300.0, 300.0, -20.0],
        [300.0, 300.0, 15.0],
        [150.0, 380.0, 15.0],
        [150.0, 380.0, 0.0],
        [150.0, 380.0, 15.0],
        [200.0, 380.0, 15.0],
        [200.0, 380.0, 0.0],
        [200.0, 380.0, 15.0],
        [420.0, 330.0, 15.0],
        [420.0, 330.0, -90.0],
        [420.0, 330.0, 15.0],
        [300.0, 300.0, 15.0],
        [300.0, 300.0, -20.0],
        [120.0, 300.0, -20.0],
    ]
}

/// The slot table expected by criterion 22 after the demo (T2 in the spindle, slot 2 empty).
fn expected_changer() -> Value {
    let slots: Vec<Value> = (1..=6)
        .map(|n| serde_json::json!({ "slot": n, "tool": n, "present": n != 2 }))
        .collect();
    serde_json::json!({ "in_spindle": 2, "slots": slots, "source": "model" })
}

// ------------------------------------------------------------------------------------------------------------------
// Criterion 18 and 25 at load (default suite: no firmware needed).
// ------------------------------------------------------------------------------------------------------------------

#[test]
fn c18_a_341_setting_in_a_macro_scenario_is_refused_at_load_with_file_and_line() {
    let dir = scratch_in("c18-load", "a");
    let config = root().join("config");
    for value in ["$341=1", "$341=2", "$341=3"] {
        let scenario = atc_scenario(
            &dir,
            &format!("scenario-{}.toml", value.trim_start_matches("$341=")),
            &config,
            &format!("settings = [\"{value}\"]\n"),
        );
        let text = refused(&scenario);
        assert!(
            text.contains(&format!(
                "{}:5:",
                scenario.file_name().unwrap().to_str().unwrap()
            )),
            "{value}: the refusal names file and line 5: {text}"
        );
        assert!(text.contains("341"), "{value}: {text}");
    }
}

/// Spec criterion 18 says "a scenario that sets `$341` fails at load", without excepting `$341=0`.
#[test]
fn c18_a_scenario_that_sets_341_to_0_is_refused_at_load_too() {
    let dir = scratch_in("c18-load", "zero");
    let scenario = atc_scenario(
        &dir,
        "scenario-0.toml",
        &root().join("config"),
        "settings = [\"$341=0\"]\n",
    );
    let text = refused(&scenario);
    assert!(text.contains("341"), "{text}");
}

#[test]
fn c18_the_shipped_macro_scenario_loads_and_a_scenario_without_341_too() {
    let output = loads(&demo_scenario());
    assert!(
        output.status.success(),
        "the demo scenario is refused: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let dir = scratch_in("c18-load", "b");
    let scenario = atc_scenario(&dir, "plain.toml", &root().join("config"), "");
    assert!(loads(&scenario).status.success());
}

#[test]
fn c25_a_macro_folder_without_tc_macro_is_refused_at_load_naming_the_machine_line() {
    let dir = scratch_in("c25-load", "missing-tc");
    let config = config_copy(&dir);
    fs::remove_file(config.join("macros/atc-router/tc.macro")).unwrap();
    let scenario = atc_scenario(&dir, "scenario.toml", &config, "");
    let text = refused(&scenario);
    let machine = config.join("machines/atc-router.toml");
    let at = line_of(&machine, "macro = \"atc-router\"");
    assert!(
        text.contains("tc.macro"),
        "the refusal names the missing file: {text}"
    );
    assert!(
        text.contains(&format!("atc-router.toml:{at}:")),
        "the refusal names the file and line of `macro`: {text}"
    );
}

#[test]
fn c25_a_macro_key_on_a_manual_machine_is_refused_at_load_with_file_and_line() {
    let dir = scratch_in("c25-load", "manual");
    let config = config_copy(&dir);
    let machine = config.join("machines/hobby-router.toml");
    let body = fs::read_to_string(&machine).unwrap();
    assert!(
        body.contains("kind = \"manual\"\nchange_time_s = 0"),
        "hobby-router's [changer] is the one the test expects: {body:?}"
    );
    let edited = body.replacen(
        "kind = \"manual\"\nchange_time_s = 0",
        "kind = \"manual\"\nmacro = \"atc-router\"\nchange_time_s = 0",
        1,
    );
    fs::write(&machine, edited).unwrap();
    let scenario = scenario_as(
        &dir,
        "scenario.toml",
        &format!(
            "format_version = 1\nconfig = \"{}\"\nmachine = \"hobby-router\"\n",
            config.display()
        ),
    );
    let text = refused(&scenario);
    let at = line_of(&machine, "macro = \"atc-router\"");
    assert!(
        text.contains(&format!("hobby-router.toml:{at}:")),
        "the refusal names the file and line of `macro` on a manual machine: {text}"
    );
}

#[test]
fn c25_a_macro_name_without_a_folder_is_refused_at_load() {
    let dir = scratch_in("c25-load", "no-folder");
    let config = config_copy(&dir);
    let machine = config.join("machines/atc-router.toml");
    fs::write(
        &machine,
        fs::read_to_string(&machine)
            .unwrap()
            .replace("macro = \"atc-router\"", "macro = \"nowhere\""),
    )
    .unwrap();
    let scenario = atc_scenario(&dir, "scenario.toml", &config, "");
    let text = refused(&scenario);
    assert!(text.contains("nowhere"), "{text}");
}

// ------------------------------------------------------------------------------------------------------------------
// The recorded dumps of the real firmware (default suite): criteria 22, 24, 23 as recorded.
// ------------------------------------------------------------------------------------------------------------------

#[test]
fn c22_c24_the_recorded_demo_dump_has_the_changer_and_the_step_names() {
    let dump = read_json(&root().join("tests/fixtures/tool-change-macro.dump.json"));
    assert_eq!(dump["tool"], 2);
    assert_eq!(
        dump_messages(&dump),
        ["drop", "pick", "measure", "return"],
        "criterion 24: the messages in this order"
    );
    assert_eq!(dump["changer"], expected_changer(), "criterion 22");
    assert_eq!(dump["alarms"], serde_json::json!([]));
}

#[test]
fn c23_the_recorded_setter_failures_are_alarm_4_and_alarm_5_with_error_9_in_the_macro() {
    let closed = read_json(&root().join("tests/fixtures/tool-change-macro-closed.dump.json"));
    assert_eq!(closed["alarms"].as_array().map(Vec::len), Some(1));
    assert_eq!(closed["alarms"][0]["code"], 4);
    assert_eq!(closed["tool"], 1, "no T event after ALARM:4");
    let open = read_json(&root().join("tests/fixtures/tool-change-macro-open.dump.json"));
    assert_eq!(open["alarms"].as_array().map(Vec::len), Some(1));
    assert_eq!(open["alarms"][0]["code"], 5);
    assert_eq!(open["tool"], 1);
    assert!(
        dump_messages(&open).contains(&"Warning: error 9 in macro P99.macro".to_owned()),
        "{:?}",
        dump_messages(&open)
    );
    assert!(
        !dump_messages(&closed).contains(&"return".to_owned()),
        "the closed setter never reaches the return"
    );
}

#[test]
fn c20_the_recorded_demo_event_file_has_the_macro_moves_and_t2_after_the_return() {
    let events = read_events(&root().join("tests/fixtures/tool-change-macro.events.txt.gz"));
    let path = path(&events);
    let mut at = 0;
    for target in criterion_20_waypoints() {
        at = reach(&path, at, target) + 1;
    }
    let t2 = events
        .iter()
        .position(|l| l.ends_with(" T 2"))
        .expect("T 2");
    assert!(
        steps_before(&events, t2) > reach(&path, 0, [300.0, 300.0, -20.0]),
        "T 2 comes after the macro's return"
    );
    assert!(
        events.iter().all(|l| !l.ends_with(" R tool")),
        "`?` never says Tool"
    );
}

// ------------------------------------------------------------------------------------------------------------------
// Criteria 18 to 25 on the built simulator (ignored: nightly, `scripts/build_grblhal.sh` first).
// ------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "criterion 18: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c18_the_firmware_reports_atc_and_the_harness_sent_no_341() {
    let mut run = Run::start("c18-fw", "run", &demo_scenario(), "0");
    let info = run.dialog.command("$I");
    assert!(
        info.iter().any(|line| line.contains("ATC=1")),
        "criterion 18: $I says ATC=1: {info:?}"
    );
    // The firmware has no `$341` on a macro machine (`error:53`): a line of the harness that set it would have been refused.
    let value = run.dialog.command("$341");
    assert_eq!(
        value.last().map(String::as_str),
        Some("error:53"),
        "criterion 18: $341 is refused on a macro machine: {value:?}"
    );
    let _ = run.finish();
}

#[test]
#[ignore = "criterion 19 and 20: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c19_c20_the_rack_from_the_parameter_lines_and_the_moves_in_order() {
    let dir = scratch_in("c19-c20", "demo");
    let done = demo(&dir, &demo_scenario(), &demo_program());
    let path = path(&done.rebased);
    let mut at = 0;
    for target in criterion_20_waypoints() {
        at = reach(&path, at, target) + 1;
    }
    let t2 = done
        .rebased
        .iter()
        .position(|line| line.ends_with(" T 2"))
        .expect("T 2");
    assert!(
        steps_before(&done.rebased, t2) > reach(&path, 0, [300.0, 300.0, -20.0]),
        "T 2 after the return"
    );
    assert!(done.rebased.iter().all(|line| !line.ends_with(" R tool")));
    assert_eq!(done.dump["tool"], 2);
    assert!(
        done.dump
            .get("states")
            .is_none_or(|s| !s.to_string().contains("tool"))
    );
}

#[test]
#[ignore = "criterion 19: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c19_a_rack_moved_by_50_mm_in_x_moves_every_slot_by_50_mm_in_x() {
    let dir = scratch_in("c19-shift", "demo");
    let config = config_copy(&dir);
    let machine = config.join("machines/atc-router.toml");
    let body = fs::read_to_string(&machine).unwrap();
    assert!(body.contains("rack_x = 150"));
    fs::write(&machine, body.replace("rack_x = 150", "rack_x = 200")).unwrap();
    let scenario = atc_scenario(&dir, "scenario.toml", &config, "");
    let done = demo(&dir, &scenario, &demo_program());
    let path = path(&done.rebased);
    let drop_at = reach(&path, 0, [200.0, 380.0, 0.0]);
    let pick_at = reach(&path, drop_at + 1, [250.0, 380.0, 0.0]);
    assert!(pick_at > drop_at);
}

#[test]
#[ignore = "criterion 22 and 24: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c22_c24_the_dump_after_the_demo_has_the_slots_and_the_step_names() {
    let dir = scratch_in("c22-c24", "demo");
    let done = demo(&dir, &demo_scenario(), &demo_program());
    assert_eq!(
        dump_messages(&done.dump),
        ["drop", "pick", "measure", "return"]
    );
    assert_eq!(done.dump["changer"], expected_changer());
    let w = w_texts(&done.rebased);
    assert_eq!(
        w,
        ["drop", "pick", "measure", "return"],
        "the W lines in order"
    );
}

#[test]
#[ignore = "criterion 23: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c23_the_setter_closed_or_open_before_t2_m6_is_alarm_4_or_alarm_5_two_runs_each() {
    for (name, scenario_file, want) in [
        ("closed", "tool-change-macro-closed.toml", 4),
        ("open", "tool-change-macro-open.toml", 5),
    ] {
        let mut seen = Vec::new();
        for round in ["one", "two"] {
            let scenario = root().join("tests/fixtures/scenarios").join(scenario_file);
            let mut run = Run::start("c23", &format!("{name}-{round}"), &scenario, "0");
            // The program, line by line; the fault fires at its line 6 (`T2 M6`).
            let program = fs::read_to_string(demo_program()).unwrap();
            let mut reply = Vec::new();
            for line in program.lines() {
                if line.starts_with("T2 M6") {
                    run.dialog
                        .sender
                        .reader
                        .get_ref()
                        .set_read_timeout(Some(LONG))
                        .unwrap();
                    run.dialog.sender.send(&format!("{line}\n"));
                    loop {
                        let next = run.dialog.line();
                        let done = next.starts_with("error:")
                            || next == "ok"
                            || next.starts_with("ALARM:");
                        reply.push(next);
                        if done {
                            break;
                        }
                    }
                    break;
                }
                let _ = run.dialog.command(line);
            }
            // The firmware's own lines after the alarm (the macro's warning, the reply of the next line is `error:9`).
            let after = run.dialog.quiet(Duration::from_millis(1500));
            reply.extend(after);
            let _ = run.dialog.command("G0 X1");
            let lock = run.dialog.command("G4 P0");
            reply.extend(lock.clone());
            let status = run.dialog.status();
            assert!(status.starts_with("<Alarm"), "{name}: {status}");
            let finished = run.finish();
            let alarms = finished.dump["alarms"].clone();
            assert_eq!(alarms.as_array().map(Vec::len), Some(1), "{name}: {alarms}");
            assert_eq!(alarms[0]["code"], want, "{name}");
            assert_eq!(finished.dump["tool"], 1, "{name}: no T event");
            assert!(
                finished.rebased.iter().all(|l| !l.ends_with(" T 2")),
                "{name}: no T 2"
            );
            if want == 5 {
                assert!(
                    dump_messages(&finished.dump)
                        .contains(&"Warning: error 9 in macro P99.macro".to_owned()),
                    "{name}: {:?}",
                    dump_messages(&finished.dump)
                );
                assert!(
                    reply.iter().any(|l| l == "error:9") || lock.iter().any(|l| l == "error:9"),
                    "{name}: the lines after the alarm get error:9: {reply:?} / {lock:?}"
                );
                let at = &finished.dump["position"];
                assert!(
                    (at["z"].as_f64().unwrap() + 120.0).abs() <= MM,
                    "{name}: the search end: {at}"
                );
            }
            seen.push((
                finished.dump["alarms"][0]["code"].clone(),
                dump_messages(&finished.dump),
                path(&finished.rebased).len(),
            ));
        }
        assert_eq!(seen[0], seen[1], "{name}: two runs agree");
    }
}
