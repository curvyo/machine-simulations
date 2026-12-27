//! Edge tests of zr2q part A-ii (`specs/zr2q-grblhal-tool-change-sequences/specification.md`, criteria 12 to 15), written by
//! the tester after the acceptance tests of `acceptance_zr2q_a2_tester.rs`, before the implementation was read. Real-firmware
//! tests are `#[ignore]` and need `scripts/build_grblhal.sh`; the load errors need no firmware.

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

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use kbc_support::*;
use serde_json::Value;

/// Tolerance of a position in mm (one step is 0.004 mm on limits-setter-router).
const MM: f64 = 0.02;

/// The homing settings of tests/fixtures/scenarios/limits-home.toml.
const HOMING: &[&str] = &[
    "$22=9", "$23=3", "$24=100", "$25=1000", "$26=25", "$27=1", "$130=300", "$131=200", "$132=100",
];

const DEMO_GCODE: &str = "tests/fixtures/tool-change-mode3.nc";

// ---------------------------------------------------------------- scenarios and faults

/// A scenario for limits-setter-router with probe-tools, `$341=<mode>`, `$342=30` and the given fault tables.
fn scenario(dir: &Path, mode: u32, faults: &str) -> PathBuf {
    let mut settings: Vec<String> = HOMING.iter().map(|s| format!("\"{s}\"")).collect();
    settings.push(format!("\"$341={mode}\""));
    settings.push("\"$342=30\"".to_owned());
    let text = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"limits-setter-router\"\ntools = \"probe-tools\"\nsettings = [{}]\n{faults}",
        root().join("config").display(),
        settings.join(", ")
    );
    scenario_as(dir, "scenario.toml", &text)
}

/// One `[[fault]]` table of kind `input` with the pin, the level and the trigger (`line = 3`, `position = {...}`).
fn input_fault(pin: &str, level: &str, trigger: &str) -> String {
    format!("\n[[fault]]\nkind = \"input\"\npin = \"{pin}\"\nlevel = \"{level}\"\n{trigger}\n")
}

fn probe_at(level: &str, line: u32) -> String {
    input_fault("probe", level, &format!("line = {line}"))
}

/// A scenario text with the settings of the zr2q tests (mode 3) and the given fault tables.
fn scenario_text(faults: &str) -> String {
    let mut settings: Vec<String> = HOMING.iter().map(|s| format!("\"{s}\"")).collect();
    settings.push("\"$341=3\"".to_owned());
    settings.push("\"$342=30\"".to_owned());
    format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"limits-setter-router\"\ntools = \"probe-tools\"\nsettings = [{}]\n{faults}",
        root().join("config").display(),
        settings.join(", ")
    )
}

// ---------------------------------------------------------------- sessions over TCP

struct Session {
    events: Vec<String>,
    dump: Value,
    status: String,
    offsets: Vec<String>,
}

/// A grblHAL run with the TCP sender of the test; `body` drives it and returns the status and the `$#` lines to keep.
fn session(
    name: &str,
    faults: &str,
    mode: u32,
    body: impl FnOnce(&mut Sender) -> (String, Vec<String>),
) -> Session {
    let dir = scratch_in("tester-zr2q-a2-edges", name);
    let scenario = scenario(&dir, mode, faults);
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0", "--speed", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    let out = body(&mut s);
    ctl.stop();
    Session {
        events: read_lines(&ctl.events),
        dump: ctl.dump_file(),
        status: out.0,
        offsets: out.1,
    }
}

/// The touch-off of a change: the `Tool` state, then 0xA3 and `~` (the built-in sender's answers).
fn start_touch_off(s: &mut Sender) {
    wait_status(s, "tool", |st| head(st) == "Tool");
    s.raw(&[0xA3]);
    s.raw(b"~");
}

fn wait_status(s: &mut Sender, what: &str, mut ok: impl FnMut(&str) -> bool) -> String {
    let end = Instant::now() + WITHIN;
    loop {
        let status = s.status();
        if ok(&status) {
            return status;
        }
        assert!(Instant::now() < end, "{what}: last status {status}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn home(s: &mut Sender) {
    assert_eq!(s.command("$H").last().unwrap(), "ok");
    wait_status(s, "homed", |st| head(st) == "Idle");
}

fn move_to(s: &mut Sender, line: &str) {
    assert_eq!(s.command(line).last().unwrap(), "ok");
    wait_status(s, "moved", |st| head(st) == "Idle");
}

fn change_to(s: &mut Sender, tool: u32) {
    assert_eq!(s.command(&format!("T{tool} M6")).last().unwrap(), "ok");
    wait_status(s, "tool", |st| head(st) == "Tool");
    s.raw(&[0xA3]);
    s.raw(b"~");
    wait_status(s, "idle after the change", |st| head(st) == "Idle");
}

/// The alarm of a change: `T<n> M6`, then the wait until the machine is in `Alarm`.
fn change_to_alarm(s: &mut Sender, tool: u32) -> String {
    assert_eq!(s.command(&format!("T{tool} M6")).last().unwrap(), "ok");
    {
        start_touch_off(s);
        wait_status(s, "alarm", |st| head(st) == "Alarm")
    }
}

/// A soft reset and the welcome line, then `$X` (must be `ok`).
fn reset_and_unlock(s: &mut Sender) {
    s.raw(&[0x18]);
    let _welcome = s.until("Grbl");
    assert_eq!(s.command("$X").last().unwrap(), "ok");
}

// ---------------------------------------------------------------- reading status, `$#`, events and dumps

fn parts(status: &str) -> Vec<String> {
    status
        .trim_start_matches('<')
        .trim_end_matches('>')
        .split('|')
        .map(str::to_owned)
        .collect()
}

fn head(status: &str) -> String {
    parts(status).into_iter().next().unwrap_or_default()
}

fn field(status: &str, key: &str) -> Option<String> {
    parts(status)
        .into_iter()
        .find_map(|p| p.strip_prefix(key).map(str::to_owned))
}

fn mpos(status: &str) -> [f64; 3] {
    let v = field(status, "MPos:").unwrap_or_else(|| panic!("no MPos in {status}"));
    let n: Vec<f64> = v.split(',').map(|x| x.parse().unwrap()).collect();
    [n[0], n[1], n[2]]
}

fn prb(lines: &[String]) -> Option<(Vec<f64>, String)> {
    let line = lines.iter().find(|l| l.starts_with("[PRB:"))?;
    let body = line.trim_start_matches("[PRB:").trim_end_matches(']');
    let mut parts = body.split(':');
    let xyz: Vec<f64> = parts
        .next()?
        .split(',')
        .map(|v| v.parse().unwrap())
        .collect();
    Some((xyz, parts.next()?.to_owned()))
}

fn tagged(events: &[String]) -> Vec<String> {
    events
        .iter()
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            (f.len() >= 2 && ["U", "A", "T", "W"].contains(&f[1])).then(|| f[1..].join(" "))
        })
        .collect()
}

fn ticks(events: &[String], tag: &str, rest: &str) -> Vec<u64> {
    events
        .iter()
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            (f.len() >= 2 && f[1] == tag && f[2..].join(" ") == rest).then(|| f[0].parse().unwrap())
        })
        .collect()
}

fn alarm_codes(dump: &Value) -> Vec<u64> {
    dump.get("alarms")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| {
            a.iter().map(|x| x["code"].as_u64().unwrap()).collect()
        })
}

fn fired(dump: &Value, index: usize) -> bool {
    dump["faults"][index]["fired"].as_bool().unwrap()
}

// ---------------------------------------------------------------- load errors (no firmware)

fn position_of(text: &str, key: &str) -> (u32, u32) {
    for (i, line) in text.lines().enumerate() {
        if let Some(col) = line.find(key) {
            return (i as u32 + 1, col as u32 + 1);
        }
    }
    panic!("{key} not in the text");
}

fn names_position(stderr: &str, file: &str, line: u32, col: u32) -> bool {
    stderr.contains(file)
        && (stderr.contains(&format!("{file}:{line}:{col}"))
            || (stderr.contains(&format!("line {line}"))
                && stderr.contains(&format!("column {col}")))
            || stderr.contains(&format!("{line}:{col}")))
}

/// The stderr names the key `key` of `text` by its column or by the column of its value (`key = value`).
fn names_key(stderr: &str, text: &str, key: &str) -> bool {
    let (line, col) = position_of(text, key);
    names_position(stderr, "scenario.toml", line, col)
        || names_position(stderr, "scenario.toml", line, col + key.len() as u32 + 3)
}

/// `machsim-ctl run` with a scenario that must fail at load: a failed exit, no event file, the stderr returned.
fn refused_at_load(name: &str, text: &str) -> String {
    let dir = scratch_in("tester-zr2q-a2-edges", name);
    let scenario = scenario_as(&dir, "scenario.toml", text);
    let events = dir.join("events.txt");
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args([
            "run",
            "--events",
            &kbc_support::text(&events),
            "--scenario",
            &kbc_support::text(&scenario),
            "--gcode",
            &kbc_support::text(&root().join(DEMO_GCODE)),
            "--firmware",
            &kbc_support::text(&stand_in()),
            "--exit-when-idle",
        ])
        .current_dir(root())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(!out.status.success(), "the scenario ran");
    assert!(!events.exists(), "an event file was written: {stderr}");
    stderr
}

// ---------------------------------------------------------------- criterion 12 and 13 edges

#[test]
#[ignore = "needs the built grblHAL simulator (edge: probe forced closed before the change starts, T2 M6 on line 2)"]
fn e01_probe_closed_before_the_change_starts_is_alarm_4() {
    let run = session("e01-before", &probe_at("on", 2), 3, |s| {
        home(s);
        let status = change_to_alarm(s, 2);
        (status, s.command("$#"))
    });
    assert_eq!(alarm_codes(&run.dump), vec![4]);
    assert!(fired(&run.dump, 0));
    assert!(!tagged(&run.events).iter().any(|l| l == "T 2"));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: probe forced closed between the first and the second probe of the touch-off)"]
fn e02_closed_between_the_first_and_second_probe_is_alarm_4() {
    // Reference: where the second probe of a clean change stops (the last [PRB:] Z).
    let reference = session("e02-reference", "", 3, |s| {
        home(s);
        change_to(s, 2);
        (String::new(), s.command("$#"))
    });
    let (contact, _) = prb(&reference.offsets).expect("no [PRB:] in the reference");
    // The pull-off stands 2 mm above the first contact, at the setter's X and Y; the box covers that stand.
    let lo = contact[2] + 1.5;
    let hi = contact[2] + 2.5;
    let faults = input_fault(
        "probe",
        "on",
        &format!("position = {{ x = [240, 260], y = [140, 160], z = [{lo:.3}, {hi:.3}] }}"),
    );
    let run = session("e02-pull-off", &faults, 3, |s| {
        home(s);
        let status = change_to_alarm(s, 2);
        (status, s.command("$#"))
    });
    assert_eq!(alarm_codes(&run.dump), vec![4], "{:?}", run.dump["alarms"]);
    assert!(fired(&run.dump, 0), "the pull-off box did not fire");
    assert!(!tagged(&run.events).iter().any(|l| l == "T 2"));
}

#[test]
fn e03_forced_open_with_a_duration_shorter_than_the_probe_move_fails_at_load() {
    let faults = input_fault("probe", "off", "duration = 0.01\nline = 2");
    let text = scenario_text(&faults);
    let stderr = refused_at_load("e03-duration", &text);
    assert!(
        names_key(&stderr, &text, "duration"),
        "no file, line and column of duration: {stderr}"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: probe on, then auto before the change: the touch-off runs with the rules again)"]
fn e04_auto_after_on_lets_the_change_succeed() {
    // Lines: $H 1, G0 2 (on), G0 3 (auto), T2 M6 4.
    let faults = format!("{}{}", probe_at("on", 2), probe_at("auto", 3));
    let run = session("e04-auto", &faults, 3, |s| {
        home(s);
        move_to(s, "G90 G0 X100 Y60 Z-20");
        move_to(s, "G90 G0 X100 Y60 Z-20");
        change_to(s, 2);
        (String::new(), s.command("$#"))
    });
    assert!(
        alarm_codes(&run.dump).is_empty(),
        "{:?}",
        run.dump["alarms"]
    );
    assert!(fired(&run.dump, 0) && fired(&run.dump, 1));
    assert_eq!(
        ticks(&run.events, "T", "2").len(),
        1,
        "{:?}",
        tagged(&run.events)
    );
    let (_, flag) = prb(&run.offsets).expect("no [PRB:]");
    assert_eq!(flag, "1");
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: probe off on a Z position box during the touch-off is ALARM:5)"]
fn e05_probe_off_on_a_z_box_during_the_touch_off_is_alarm_5() {
    let faults = input_fault("probe", "off", "position = { z = [-60, -45] }");
    let run = session("e05-z-box", &faults, 3, |s| {
        home(s);
        let status = change_to_alarm(s, 2);
        (status, s.command("$#"))
    });
    assert_eq!(alarm_codes(&run.dump), vec![5], "{:?}", run.dump["alarms"]);
    assert!(fired(&run.dump, 0), "the Z box did not fire");
    let z = run.dump["faults"][0]["position"]["z"].as_f64().unwrap();
    assert!((-60.0..=-45.0).contains(&z), "fired at Z {z}");
    assert!(!tagged(&run.events).iter().any(|l| l == "T 2"));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: probe forced while idle shows Pn:P in ? and raises no alarm)"]
fn e06a_probe_forced_while_idle_shows_pn_p_and_no_alarm() {
    let run = session("e06a-idle", &probe_at("on", 2), 3, |s| {
        home(s);
        move_to(s, "G90 G0 X100 Y60 Z-20");
        let status = s.status();
        (status, Vec::new())
    });
    assert!(
        alarm_codes(&run.dump).is_empty(),
        "{:?}",
        run.dump["alarms"]
    );
    assert_eq!(head(&run.status), "Idle", "{}", run.status);
    assert_eq!(
        field(&run.status, "Pn:").as_deref(),
        Some("P"),
        "{}",
        run.status
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: probe forced open during a plain G38.2 is ALARM:5 at the target)"]
fn e06b_probe_forced_open_during_a_plain_g38_2_is_alarm_5() {
    // Lines: $H 1, G0 2, G38.2 3 (probe off).
    let run = session("e06b-g38", &probe_at("off", 3), 3, |s| {
        home(s);
        move_to(s, "G90 G0 X100 Y60 Z-20");
        assert_eq!(s.command("G38.2 Z-80 F100").last().unwrap(), "ok");
        let status = wait_status(s, "alarm", |st| head(st) == "Alarm");
        (status, s.command("$#"))
    });
    assert_eq!(alarm_codes(&run.dump), vec![5], "{:?}", run.dump["alarms"]);
    assert!(fired(&run.dump, 0));
    assert!(
        tagged(&run.events).iter().all(|l| !l.starts_with("U ")),
        "{:?}",
        tagged(&run.events)
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a probe fault at a line the run never reaches is listed as not fired)"]
fn e07_a_fault_never_reached_is_listed_as_not_fired() {
    let run = session("e07-never", &probe_at("on", 99), 3, |s| {
        home(s);
        change_to(s, 2);
        (String::new(), Vec::new())
    });
    assert!(!fired(&run.dump, 0), "a fault past the end fired");
    assert_eq!(run.dump["faults"][0]["effect"], "firmware");
    assert_eq!(alarm_codes(&run.dump), Vec::<u64>::new());
    assert_eq!(ticks(&run.events, "T", "2").len(), 1);
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: two probe faults on one line both fire; file order decides, the later off wins)"]
fn e08_two_faults_at_the_same_tick_both_fire_and_the_later_one_wins() {
    // Two probe faults with the same position box fire at the same step. A pair on one line is refused at load
    // (`one fault per line`), so the same tick is made by two triggers. Verify: the file order decides.
    let box_z = "position = { z = [-60, -45] }";
    let faults = format!(
        "{}{}",
        input_fault("probe", "on", box_z),
        input_fault("probe", "off", box_z)
    );
    let run = session("e08-two", &faults, 3, |s| {
        home(s);
        move_to(s, "G90 G0 X100 Y60 Z-20");
        let status = change_to_alarm(s, 2);
        (status, Vec::new())
    });
    assert!(
        fired(&run.dump, 0) && fired(&run.dump, 1),
        "{:?}",
        run.dump["faults"]
    );
    let f0 = ticks(&run.events, "F", "0");
    let f1 = ticks(&run.events, "F", "1");
    assert!(!f0.is_empty() && f0 == f1, "F 0 at {f0:?}, F 1 at {f1:?}");
    assert_eq!(alarm_codes(&run.dump), vec![5], "{:?}", run.dump["alarms"]);
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a soft reset during the alarm, then $X: the welcome line, ok, no change)"]
fn e09_a_reset_during_the_alarm_then_unlock_leaves_no_change() {
    let run = session("e09-reset", &probe_at("on", 2), 3, |s| {
        home(s);
        move_to(s, "G90 G0 X100 Y60 Z-20");
        let _ = change_to_alarm(s, 2);
        s.raw(&[0x18]);
        let welcome = s.until("Grbl");
        assert!(welcome.last().unwrap().contains("Grbl"), "{welcome:?}");
        assert_eq!(s.command("$X").last().unwrap(), "ok");
        let status = wait_status(s, "idle after the unlock", |st| head(st) == "Idle");
        (status, Vec::new())
    });
    assert!(
        alarm_codes(&run.dump).len() <= 2,
        "{:?}",
        run.dump["alarms"]
    );
    assert!(
        !tagged(&run.events).iter().any(|l| l == "T 2"),
        "{:?}",
        tagged(&run.events)
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge, characterisation: $X alone ends the next change at once with T 2, no touch-off, no probe after the alarm)"]
fn e10_char_unlock_without_reset_ends_the_next_change_without_touch_off() {
    // Lines: $H 1, G0 2 (on), T2 M6 3 (alarm), $X 4 (auto), T2 M6 5, G0 Z-10 6.
    let faults = format!("{}{}", probe_at("on", 2), probe_at("auto", 4));
    let run = session("e10-quirk", &faults, 3, |s| {
        home(s);
        move_to(s, "G90 G0 X100 Y60 Z-20");
        let _ = change_to_alarm(s, 2);
        assert_eq!(s.command("$X").last().unwrap(), "ok");
        assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
        s.raw(&[0xA3]);
        s.raw(b"~");
        wait_status(s, "idle after the quirk change", |st| head(st) == "Idle");
        move_to(s, "G90 G0 Z-10");
        let status = s.status();
        (status, Vec::new())
    });
    let events = &run.events;
    let alarm_tick = *ticks(events, "A", "4").last().expect("no A 4");
    assert_eq!(
        ticks(events, "U", "2")
            .iter()
            .filter(|t| **t > alarm_tick)
            .count(),
        0,
        "a touch-off after the alarm: {:?}",
        tagged(events)
    );
    assert!(
        !ticks(events, "T", "2").is_empty(),
        "no T 2: {:?}",
        tagged(events)
    );
    // Spec criterion 14 said the next G0 Z-10 also moves X, Y back to those of the first M6 (100, 60). The real firmware moves
    // Z only: X, Y stay at the setter (250, 150, limits-setter-router), where the change left them (adrs.md, 2026-12-27).
    let m = mpos(&run.status);
    assert!(
        (m[0] - 250.0).abs() <= MM && (m[1] - 150.0).abs() <= MM && (m[2] + 10.0).abs() <= MM,
        "after G0 Z-10: {m:?}"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: the change repeated after full recovery, T2 then T1)"]
fn e11_the_change_repeated_after_full_recovery_succeeds_twice() {
    let faults = format!("{}{}", probe_at("on", 2), probe_at("auto", 4));
    let run = session("e11-repeat", &faults, 3, |s| {
        home(s);
        move_to(s, "G90 G0 X100 Y60 Z-20");
        let _ = change_to_alarm(s, 2);
        reset_and_unlock(s);
        change_to(s, 2);
        change_to(s, 1);
        (String::new(), Vec::new())
    });
    assert_eq!(alarm_codes(&run.dump), vec![4], "{:?}", run.dump["alarms"]);
    let t = tagged(&run.events);
    let at2 = t.iter().position(|l| l == "T 2").expect("no T 2");
    let at1 = t.iter().rposition(|l| l == "T 1").expect("no T 1");
    assert!(at1 > at2, "{t:?}");
    assert_eq!(run.dump["tool"].as_u64(), Some(1));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: mode 0 with the same probe fault: no touch-off, no alarm, T 2 at the ~)"]
fn e13_mode_0_with_the_same_scenario_has_no_alarm_and_t_at_the_tilde() {
    let run = session("e13-mode0", &probe_at("on", 3), 0, |s| {
        home(s);
        move_to(s, "G90 G0 X100 Y60 Z-20");
        assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
        wait_status(s, "tool", |st| head(st) == "Tool");
        s.raw(b"~");
        wait_status(s, "idle", |st| head(st) == "Idle");
        (String::new(), Vec::new())
    });
    assert!(
        alarm_codes(&run.dump).is_empty(),
        "{:?}",
        run.dump["alarms"]
    );
    assert!(fired(&run.dump, 0), "the fault did not fire in mode 0");
    assert_eq!(
        ticks(&run.events, "T", "2").len(),
        1,
        "{:?}",
        tagged(&run.events)
    );
    assert!(tagged(&run.events).iter().all(|l| !l.starts_with("U ")));
}

// ---------------------------------------------------------------- criterion 15 edges (no firmware)

#[test]
fn e12_an_unknown_level_fails_at_load_with_file_line_and_column() {
    let faults = input_fault("probe", "maybe", "line = 2");
    let text = scenario_text(&faults);
    let stderr = refused_at_load("e12-level", &text);
    assert!(
        names_key(&stderr, &text, "level"),
        "no file, line and column of level: {stderr}"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a probe forced closed reaches the firmware on a machine without setter or touch plate, spec A-ii scope)"]
fn e13_a_probe_forced_closed_reaches_the_firmware_without_any_contact_rule() {
    // limits-router has no setter and no touch plate: the inputs file holds no probe rule.
    let dir = scratch_in("tester-zr2q-a2-edges", "e13-no-rules");
    let mut settings: Vec<String> = HOMING.iter().map(|s| format!("\"{s}\"")).collect();
    settings.push("\"$341=0\"".to_owned());
    let text = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"limits-router\"\nsettings = [{}]\n{}",
        root().join("config").display(),
        settings.join(", "),
        probe_at("on", 3)
    );
    let scenario = scenario_as(&dir, "scenario.toml", &text);
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0", "--speed", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    home(&mut s);
    move_to(&mut s, "G90 G0 X100 Y60 Z-5");
    // Line 3: the probe is closed already at the start of the move, so the firmware raises ALARM:4.
    assert_eq!(s.command("G38.2 Z-20 F100").last().unwrap(), "ok");
    let status = wait_status(&mut s, "alarm", |st| head(st) == "Alarm");
    ctl.stop();
    assert_eq!(alarm_codes(&ctl.dump_file()), vec![4]);
    assert!(
        field(&status, "Pn:").is_some_and(|p| p.contains('P')),
        "? does not show Pn:P: {status}"
    );
}
