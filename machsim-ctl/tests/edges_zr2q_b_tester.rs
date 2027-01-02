//! Edge tests of zr2q part B (the macro changer of `atc-router`), written after the black-box acceptance tests of
//! `acceptance_zr2q_b_tester.rs` and after reading `git diff main...HEAD`. Inputs the spec does not name: `T2 M6` with T2 in the
//! spindle, a tool in no slot, `T0 M6`, a one-slot magazine, rack values at and past the travel limit, an alarm followed by a
//! soft reset, `$X` and another `M6`, a macro on another controller, and a manual machine's dump. The default tests read
//! files and refusals; the `#[ignore]` tests run the built simulator (`scripts/build_grblhal.sh`).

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
use std::process::Command;
use std::time::Duration;

use kbc_support::dialog::Run;
use kbc_support::*;
use serde_json::Value;

const MM: f64 = 0.02;
const PER_MM: f64 = 250.0;

/// Program lines of tests/fixtures/tool-change-macro.nc with a changed tool and a travel at the end.
fn program(dir: &Path, name: &str, body: &str) -> PathBuf {
    scenario_as(dir, name, body)
}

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

fn config_copy(dir: &Path) -> PathBuf {
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    config
}

/// A scenario for atc-router with the given config folder and extra lines after the header.
fn atc_scenario(dir: &Path, name: &str, config: &Path, extra: &str) -> PathBuf {
    let body = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"atc-router\"\ntools = \"atc-tools\"\n{extra}",
        config.display()
    );
    scenario_as(dir, name, &body)
}

fn refused_with(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--events", "/dev/null"])
        .args(args)
        .current_dir(root())
        .output()
        .unwrap();
    assert!(!output.status.success(), "{args:?} was accepted");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The machine file with one slot: the blocks of slots 2 and up are left out, the rest of the file stays.
fn one_slot(body: &str) -> String {
    let from = body.find("[[changer.slot]]\nslot = 2").unwrap();
    let to = body.find("# A 680 x 520").unwrap();
    format!("{}{}", &body[..from], &body[to..])
}

fn tag(line: &str) -> &str {
    line.split_whitespace().nth(1).unwrap_or("")
}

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

/// Whether the machine stands at `target` at some step of `path`.
fn visits(path: &[[f64; 3]], target: [f64; 3]) -> bool {
    path.iter()
        .any(|at| (0..3).all(|axis| (at[axis] - target[axis]).abs() <= MM))
}

fn messages(dump: &Value) -> Vec<String> {
    dump.get("messages")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |all| {
            all.iter().map(|m| m.as_str().unwrap().to_owned()).collect()
        })
}

struct Demo {
    rebased: Vec<String>,
    dump: Value,
}

fn demo(dir: &Path, scenario: &Path, gcode: &Path) -> Demo {
    let rebased = dir.join("run.txt");
    let dump = dir.join("end.json");
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--scenario", scenario.to_str().unwrap()])
        .args(["--gcode", gcode.to_str().unwrap(), "--speed", "0"])
        .args([
            "--exit-when-idle",
            "--events",
            dir.join("raw.txt").to_str().unwrap(),
        ])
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
        rebased: read_lines(&rebased),
        dump: read_json(&dump),
    }
}

fn demo_scenario() -> PathBuf {
    root().join("tests/fixtures/scenarios/tool-change-macro.toml")
}

// ------------------------------------------------------------------------------------------------------------------
// Default suite: files and refusals.
// ------------------------------------------------------------------------------------------------------------------

#[test]
fn edge_a_manual_machine_dump_has_no_changer_key() {
    // A recorded run of a manual machine (limits-setter-router): the key is left out, older dumps are unchanged.
    let dump = read_json(&root().join("tests/fixtures/tool-change-mode3.dump.json"));
    assert!(
        dump.get("changer").is_none(),
        "a manual changer has no changer key"
    );
}

#[test]
fn edge_a_macro_changer_refuses_a_macro_on_another_controller_in_one_line() {
    let gcode = root().join("tests/fixtures/tool-change-macro.nc");
    for controller in ["fluidnc", "linuxcnc", "g2core"] {
        let text = refused_with(&[
            "--controller",
            controller,
            "--machine",
            "atc-router",
            "--tools",
            "atc-tools",
            "--gcode",
            gcode.to_str().unwrap(),
        ]);
        assert_eq!(text.lines().count(), 1, "{controller}: one line: {text}");
        assert!(text.contains("macro"), "{controller}: {text}");
    }
}

#[test]
fn edge_a_one_slot_magazine_loads_and_its_macro_needs_no_other_slots() {
    let dir = scratch_in("edge-b-one", "load");
    let config = config_copy(&dir);
    let machine = config.join("machines/atc-router.toml");
    let body = fs::read_to_string(&machine).unwrap();
    // Keep the first [[changer.slot]] block only.
    fs::write(&machine, one_slot(&body)).unwrap();
    let scenario = atc_scenario(&dir, "scenario.toml", &config, "");
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--events", "/dev/null", "--print-scenario"])
        .args(["--scenario", scenario.to_str().unwrap()])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "a one-slot magazine is refused: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// ------------------------------------------------------------------------------------------------------------------
// The built simulator (ignored).
// ------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn edge_t2_m6_with_t2_in_the_spindle_does_nothing() {
    let dir = scratch_in("edge-b-same", "demo");
    let gcode = program(
        &dir,
        "same.nc",
        "M61 Q2\nG90 G0 X300 Y300 Z-20\nT2 M6\nG0 X120\n",
    );
    let done = demo(&dir, &demo_scenario(), &gcode);
    assert!(
        messages(&done.dump).is_empty(),
        "no macro step ran: {:?}",
        messages(&done.dump)
    );
    assert_eq!(
        done.rebased.iter().filter(|l| tag(l) == "T").count(),
        1,
        "one T event, M61"
    );
    let path = path(&done.rebased);
    assert!(!visits(&path, [150.0, 380.0, 0.0]), "no slot was visited");
    assert_eq!(done.dump["tool"], 2);
    assert_eq!(done.dump["changer"]["in_spindle"], 2);
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn edge_t0_m6_runs_no_macro_and_the_model_says_so() {
    // Observation, not a criterion: grblHAL runs no macro for T0 (`macros.c:224-229`). The firmware's tool is 0 and no move
    // of a drop was made. The changer model must not say that tool 1 went back to its slot: T1 stays in the spindle.
    let dir = scratch_in("edge-b-t0", "demo");
    let gcode = program(
        &dir,
        "t0.nc",
        "M61 Q1\nG90 G0 X300 Y300 Z-20\nT0 M6\nG0 X120\n",
    );
    let done = demo(&dir, &demo_scenario(), &gcode);
    let path = path(&done.rebased);
    assert!(
        !visits(&path, [150.0, 380.0, 0.0]),
        "no slot was visited for T0"
    );
    assert!(messages(&done.dump).is_empty(), "no drop message for T0");
    assert_eq!(done.dump["tool"], 0);
    assert_eq!(
        done.dump["changer"]["in_spindle"], 1,
        "the model's spindle after T0: {}",
        done.dump["changer"]
    );
    assert_eq!(done.dump["changer"]["slots"][0]["present"], false);
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn edge_a_tool_in_no_slot_is_not_picked_from_a_phantom_slot() {
    // Expectation (Proposal, not in the spec): a tool that is in no slot must not be picked from a place where no slot is.
    // The macro refuses the change before it moves (`#[1000 + tool]` is 0): the firmware answers `error:2` to the `M6` line, and
    // `machsim-ctl run` stops at a line the firmware rejects, so the program never reaches its `G0 X120`.
    let dir = scratch_in("edge-b-noslot", "demo");
    let gcode = program(
        &dir,
        "t9.nc",
        "M61 Q1\nG90 G0 X300 Y300 Z-20\nT9 M6\nG0 X120\n",
    );
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--scenario", demo_scenario().to_str().unwrap()])
        .args(["--gcode", gcode.to_str().unwrap(), "--speed", "0"])
        .args(["--exit-when-idle", "--events"])
        .arg(dir.join("raw.txt"))
        .args(["--rebased"])
        .arg(dir.join("run.txt"))
        .current_dir(root())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && text.contains("T9 M6") && text.contains("error:2"),
        "T9 M6 is rejected by the firmware: {text}"
    );
    let path = path(&read_lines(&dir.join("run.txt")));
    assert!(
        !visits(&path, [100.0, 380.0, 0.0]),
        "the macro picked T9 from slot 0 at X 100, where no slot stands"
    );
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn edge_one_slot_t1_m6_with_t1_in_the_spindle_does_nothing() {
    let dir = scratch_in("edge-b-one", "demo");
    let config = config_copy(&dir);
    let machine = config.join("machines/atc-router.toml");
    let body = fs::read_to_string(&machine).unwrap();
    fs::write(&machine, one_slot(&body)).unwrap();
    let scenario = atc_scenario(&dir, "scenario.toml", &config, "");
    let gcode = program(
        &dir,
        "one.nc",
        "M61 Q1\nG90 G0 X300 Y300 Z-20\nT1 M6\nG0 X120\n",
    );
    let done = demo(&dir, &scenario, &gcode);
    assert_eq!(messages(&done.dump), Vec::<String>::new());
    assert_eq!(
        done.dump["changer"]["slots"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(done.dump["changer"]["slots"][0]["present"], false);
    assert_eq!(done.dump["tool"], 1);
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn edge_rack_at_the_travel_limit_picks_from_slot_6_at_x_600() {
    // rack_x 350: slot 6 stands at X 600, the X travel maximum. rack_z stays 0: the macro's measure starts at rack_z + 15, which must
    // stand above the setter's top (Z -90); with rack_z -120 the probe starts inside the pad and alarms at once (ALARM:4).
    let dir = scratch_in("edge-b-limit", "demo");
    let config = config_copy(&dir);
    let machine = config.join("machines/atc-router.toml");
    let body = fs::read_to_string(&machine).unwrap();
    assert!(body.contains("rack_x = 150"));
    fs::write(&machine, body.replace("rack_x = 150", "rack_x = 350")).unwrap();
    let scenario = atc_scenario(&dir, "scenario.toml", &config, "");
    let gcode = program(
        &dir,
        "t6.nc",
        "M61 Q1\nG90 G0 X300 Y300 Z-20\nT6 M6\nG0 X120\n",
    );
    let done = demo(&dir, &scenario, &gcode);
    let path = path(&done.rebased);
    assert!(
        visits(&path, [600.0, 380.0, 0.0]),
        "slot 6 at the travel limit"
    );
    assert_eq!(done.dump["tool"], 6);
    assert_eq!(done.dump["changer"]["slots"][5]["present"], false);
    assert!(
        done.dump["warnings"].as_array().is_none_or(Vec::is_empty),
        "no out-of-travel warning at the limit: {}",
        done.dump["warnings"]
    );
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn edge_rack_past_the_travel_limit_is_reported_as_out_of_travel() {
    // rack_x 400: slot 6 would stand at X 650, past the X travel maximum of 600. The machine must not do that silently.
    let dir = scratch_in("edge-b-past", "demo");
    let config = config_copy(&dir);
    let machine = config.join("machines/atc-router.toml");
    let body = fs::read_to_string(&machine).unwrap();
    fs::write(&machine, body.replace("rack_x = 150", "rack_x = 400")).unwrap();
    let scenario = atc_scenario(&dir, "scenario.toml", &config, "");
    let gcode = program(
        &dir,
        "t6.nc",
        "M61 Q1\nG90 G0 X300 Y300 Z-20\nT6 M6\nG0 X120\n",
    );
    let done = demo(&dir, &scenario, &gcode);
    let warnings = done.dump["warnings"].to_string();
    assert!(warnings.contains("out_of_travel"), "{warnings}");
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn edge_an_alarm_then_soft_reset_unlock_and_another_m6_completes_the_change() {
    // The closed setter alarms during the first change; 0x18, the unlock message, `$X`, the modal state and a second
    // `T2 M6` (the pin is released to the rules at line 7) must end with `T 2` once, and the macro's four messages.
    let dir = scratch_in("edge-b-recover", "files");
    let scenario = atc_scenario(
        &dir,
        "scenario.toml",
        &root().join("config"),
        "\n[[fault]]\nid = \"setter-closed\"\nkind = \"input\"\npin = \"probe\"\nlevel = \"on\"\nline = 6\n\n\
         [[fault]]\nid = \"setter-auto\"\nkind = \"input\"\npin = \"probe\"\nlevel = \"auto\"\nline = 7\n",
    );
    let mut run = Run::start("edge-b-recover", "run", &scenario, "0");
    let nc = fs::read_to_string(root().join("tests/fixtures/tool-change-macro.nc")).unwrap();
    let mut alarm = Vec::new();
    for line in nc.lines() {
        if line == "T2 M6" {
            run.dialog
                .sender
                .reader
                .get_ref()
                .set_read_timeout(Some(LONG))
                .unwrap();
            run.dialog.sender.send(&format!("{line}\n"));
            loop {
                let next = run.dialog.line();
                let end = next.starts_with("ALARM:");
                alarm.push(next);
                if end {
                    break;
                }
            }
            break;
        }
        let _ = run.dialog.command(line);
    }
    assert!(alarm.iter().any(|l| l == "ALARM:4"), "{alarm:?}");
    let _ = run.dialog.quiet(Duration::from_millis(500));
    run.dialog.raw(&[0x18]);
    let _ = run.dialog.until("unlock");
    assert_eq!(
        run.dialog.command("$X").last().map(String::as_str),
        Some("ok")
    );
    assert_eq!(
        run.dialog.command("G90").last().map(String::as_str),
        Some("ok")
    );
    assert_eq!(
        run.dialog.command("G21").last().map(String::as_str),
        Some("ok")
    );
    assert_eq!(
        run.dialog.command("G94").last().map(String::as_str),
        Some("ok")
    );
    run.dialog
        .sender
        .reader
        .get_ref()
        .set_read_timeout(Some(LONG))
        .unwrap();
    run.dialog.sender.send("T2 M6\n");
    let mut second = Vec::new();
    loop {
        let next = run.dialog.line();
        let end = next == "ok" || next.starts_with("error:") || next.starts_with("ALARM:");
        second.push(next);
        if end {
            break;
        }
    }
    assert_eq!(second.last().map(String::as_str), Some("ok"), "{second:?}");
    let finished = run.finish();
    assert_eq!(finished.dump["tool"], 2);
    assert_eq!(
        finished
            .rebased
            .iter()
            .filter(|l| l.ends_with(" T 2"))
            .count(),
        1
    );
    let messages = messages(&finished.dump);
    assert_eq!(
        messages[messages.len() - 4..],
        ["drop", "pick", "measure", "return"].map(str::to_owned),
        "the second change ran all four steps: {messages:?}"
    );
}

// ------------------------------------------------------------------------------------------------------------------
// Review findings of the macro itself: the modal state of the program around a change (ignored, built simulator).
// ------------------------------------------------------------------------------------------------------------------

/// A live run of `atc-router` (its scenario, plus `extra` after the header) whose lines are sent one by one; every line's reply
/// is kept. A change takes a while, so a reply may take two minutes.
fn driven(
    name: &str,
    extra: &str,
    lines: &[&str],
) -> (kbc_support::dialog::Run, Vec<(String, Vec<String>)>) {
    let dir = scratch_in(name, "files");
    let scenario = atc_scenario(&dir, "scenario.toml", &root().join("config"), extra);
    let mut run = Run::start(name, "run", &scenario, "0");
    run.dialog
        .sender
        .reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(120)))
        .unwrap();
    let mut replies = Vec::new();
    for line in lines {
        let reply = run.dialog.command(line);
        replies.push(((*line).to_owned(), reply));
    }
    (run, replies)
}

fn reply<'a>(replies: &'a [(String, Vec<String>)], line: &str) -> &'a [String] {
    &replies
        .iter()
        .rev()
        .find(|(sent, _)| sent == line)
        .unwrap()
        .1
}

fn ok(replies: &[(String, Vec<String>)]) {
    for (line, reply) in replies {
        assert_eq!(
            reply.last().map(String::as_str),
            Some("ok"),
            "{line}: {reply:?}"
        );
    }
}

/// The `[GC:...]` line the firmware answered to `$G`.
fn parser(replies: &[(String, Vec<String>)]) -> String {
    reply(replies, "$G")
        .iter()
        .find(|line| line.starts_with("[GC:"))
        .cloned()
        .unwrap()
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn review_an_inch_program_changes_the_tool_in_millimetres_and_stays_in_inches() {
    let (run, replies) = driven(
        "review-b-inch",
        "",
        &[
            "M61 Q1",
            "G90 G0 X300 Y300 Z-20",
            "G20",
            "T2 M6",
            "$G",
            "G0 X2",
        ],
    );
    ok(&replies);
    assert!(parser(&replies).contains("G20"), "{}", parser(&replies));
    let mut run = run;
    run.dialog.wait_state("Idle", None);
    let done = run.finish();
    let path = path(&done.rebased);
    assert!(visits(&path, [150.0, 380.0, 0.0]), "slot 1 was visited");
    assert!(visits(&path, [200.0, 380.0, 0.0]), "slot 2 was visited");
    assert!(
        path.iter()
            .any(|at| (at[0] - 420.0).abs() <= MM && (at[1] - 330.0).abs() <= MM),
        "the setter was visited"
    );
    assert_eq!(
        messages(&done.dump),
        ["drop", "pick", "measure", "return"].map(str::to_owned)
    );
    let x = done.dump["position"]["x"].as_f64().unwrap();
    assert!((x - 50.8).abs() < 0.05, "G0 X2 in inches is 50.8 mm: {x}");
    assert_eq!(done.dump["tool"], 2);
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn review_the_motion_mode_and_the_feed_of_the_program_are_back_after_a_change() {
    let (run, replies) = driven(
        "review-b-modal",
        "",
        &[
            "M61 Q1",
            "G90 G0 X300 Y300 Z-20",
            "G1 X290 F300",
            "T2 M6",
            "$G",
        ],
    );
    ok(&replies);
    let state = parser(&replies);
    assert!(state.starts_with("[GC:G1 "), "still G1: {state}");
    assert!(state.contains("F300"), "the program's feed: {state}");
    run.finish();
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn review_without_a_feed_before_the_change_the_feed_is_still_undefined_after_it() {
    let (run, replies) = driven(
        "review-b-nofeed",
        "",
        &["M61 Q1", "G90 G0 X300 Y300 Z-20", "T2 M6", "G1 X10"],
    );
    let last = &replies.last().unwrap().1;
    assert_eq!(
        last.last().map(String::as_str),
        Some("error:22"),
        "undefined feed rate: {last:?}"
    );
    run.finish();
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn review_spindle_and_coolant_are_off_while_the_macro_moves() {
    let (run, replies) = driven(
        "review-b-spindle",
        "",
        &[
            "M61 Q1",
            "G90 G0 X300 Y300 Z-20",
            "M3 S10000",
            "M8",
            "T2 M6",
            "$G",
        ],
    );
    ok(&replies);
    let state = parser(&replies);
    assert!(
        state.contains("M5") && state.contains("M9"),
        "spindle and coolant stopped: {state}"
    );
    let done = run.finish();
    assert_eq!(done.dump["spindle"]["on"], false);
    assert_eq!(done.dump["coolant"]["flood"], false);
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn review_a_failed_probe_leaves_the_parser_in_absolute_distance() {
    let (mut run, mut replies) = driven(
        "review-b-g91",
        "\n[[fault]]\nid = \"setter-open\"\nkind = \"input\"\npin = \"probe\"\nlevel = \"off\"\nline = 3\n",
        &["M61 Q1", "G90 G0 X300 Y300 Z-20"],
    );
    run.dialog.sender.send("T2 M6\n");
    let mut seen = Vec::new();
    loop {
        let next = run.dialog.line();
        let end = next.starts_with("ALARM:");
        seen.push(next);
        if end {
            break;
        }
    }
    assert!(seen.iter().any(|l| l == "ALARM:5"), "{seen:?}");
    let _ = run.dialog.quiet(Duration::from_millis(500));
    for line in ["$X", "$G"] {
        let reply = run.dialog.command(line);
        replies.push((line.to_owned(), reply));
    }
    let state = parser(&replies);
    assert!(
        state.contains("G90") && !state.contains("G91"),
        "after $X the parser is in G90: {state}"
    );
    run.finish();
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn review_a_tool_in_no_slot_is_refused_and_the_firmware_keeps_the_tool_it_had() {
    let (run, replies) = driven(
        "review-b-noslot",
        "",
        &["M61 Q1", "G90 G0 X300 Y300 Z-20", "T9 M6", "$G"],
    );
    let refusal = reply(&replies, "T9 M6");
    assert!(
        refusal.iter().any(|l| l.starts_with("error:")),
        "T9 M6 is refused: {refusal:?}"
    );
    assert!(parser(&replies).contains("T1"), "{}", parser(&replies));
    let done = run.finish();
    assert!(!visits(&path(&done.rebased), [100.0, 380.0, 0.0]));
    assert_eq!(done.dump["changer"]["in_spindle"], 1);
}

// ------------------------------------------------------------------------------------------------------------------
// Review findings, second round: the tool that is physically in the spindle when the firmware's tool is not the same.
// ------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn review_t0_then_t2_drops_the_tool_that_stayed_in_the_spindle() {
    // `T0 M6` runs no macro, so the firmware's tool is 0 and T1 stays in the spindle. The next change has `_current_tool` 0: the
    // macro must still put T1 back into slot 1 before it picks T2 (two tools are never in the spindle). T1 came by a change: the
    // macro notes what it left in the spindle (a tool set by `M61 Q1` alone is unknown to it, as `T0` hides it from the firmware).
    let dir = scratch_in("review-b-t0-t2", "demo");
    let gcode = program(
        &dir,
        "t0t2.nc",
        "G90 G0 X300 Y300 Z-20\nT1 M6\nT0 M6\nT2 M6\nG0 X120\n",
    );
    let done = demo(&dir, &demo_scenario(), &gcode);
    assert_eq!(
        messages(&done.dump),
        [
            "pick", "measure", "return", "drop", "pick", "measure", "return"
        ],
        "T1 was picked, then T2 dropped it and picked its own"
    );
    assert_eq!(done.dump["changer"]["in_spindle"], 2);
    assert_eq!(done.dump["changer"]["slots"][0]["present"], true);
    assert_eq!(done.dump["changer"]["slots"][1]["present"], false);
}

#[test]
#[ignore = "edge: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn review_a_tool_in_the_spindle_with_no_slot_is_not_replaced_and_nothing_moves() {
    // `M61 Q9` says tool 9 is in the spindle; no slot holds it, so it cannot be dropped. Picking T2 anyway would put two tools
    // in the spindle: the change is refused before any move with the firmware's `error:2`, the tool stays 9.
    let (run, replies) = driven(
        "review-b-spindle-no-slot",
        "",
        &["M61 Q9", "G90 G0 X300 Y300 Z-20", "T2 M6", "$G"],
    );
    let refusal = reply(&replies, "T2 M6");
    assert!(
        refusal.iter().any(|l| l.starts_with("error:")),
        "T2 M6 is refused: {refusal:?}"
    );
    assert!(parser(&replies).contains("T9"), "{}", parser(&replies));
    let done = run.finish();
    assert!(
        !visits(&path(&done.rebased), [200.0, 380.0, 0.0]),
        "slot 2 was not visited"
    );
    assert_eq!(done.dump["changer"]["in_spindle"], 9);
}
