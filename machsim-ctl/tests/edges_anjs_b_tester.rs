//! Edge tests of anjs part B (`specs/anjs-limit-home-door-estop-inputs`, criteria 16 to 24 and the tester's edge list of
//! 2026-12-25): door while idle, during a jog and during homing; a door that closes without `~`; `~` while the door is
//! open; e-stop while in an alarm and its release with the recovery sequence; reset during a hold; two inputs at one
//! tick; an input whose trigger is never reached; bad input keys; inputs files of header versions 1 to 3 with the new
//! firmware; `machsim-ctl reset` with another scenario. Written from the specification, then checked against the diff.
//! Real-firmware tests are `#[ignore]`; the others use the stand-in or no firmware.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]

mod kbc_support;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use kbc_support::*;
use serde_json::Value;

const PER_MM: i64 = 250;

fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures/scenarios").join(name)
}

fn fields(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

fn tagged<'a>(events: &'a [String], tag: &str) -> Vec<&'a String> {
    events
        .iter()
        .filter(|line| {
            let f = fields(line);
            f.len() >= 2 && f[1] == tag
        })
        .collect()
}

/// Every `S` line as (tick, X position in steps after it).
fn x_steps(events: &[String]) -> Vec<(u64, i64)> {
    let mut x = 0i64;
    let mut out = Vec::new();
    for line in tagged(events, "S") {
        let f = fields(line);
        let bits: u32 = f[2].parse().unwrap();
        let dir: u32 = f[3].parse().unwrap();
        if bits & 1 != 0 {
            x += if dir & 1 != 0 { -1 } else { 1 };
        }
        out.push((f[0].parse().unwrap(), x));
    }
    out
}

fn n_lines(events: &[String]) -> Vec<(u64, String)> {
    tagged(events, "N")
        .into_iter()
        .map(|line| {
            let f = fields(line);
            (f[0].parse().unwrap(), f[2].to_owned())
        })
        .collect()
}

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

fn pins(status: &str) -> String {
    parts(status)
        .into_iter()
        .find_map(|p| p.strip_prefix("Pn:").map(str::to_owned))
        .unwrap_or_default()
}

fn mpos_x(status: &str) -> f64 {
    let mpos = parts(status)
        .into_iter()
        .find_map(|p| p.strip_prefix("MPos:").map(str::to_owned))
        .unwrap_or_else(|| panic!("no MPos in {status}"));
    mpos.split(',').next().unwrap().parse().unwrap()
}

fn wait_for(sender: &mut Sender, what: &str, mut ok: impl FnMut(&str) -> bool) -> String {
    let end = Instant::now() + WITHIN;
    loop {
        let status = sender.status();
        if ok(&status) {
            return status;
        }
        assert!(Instant::now() < end, "{what}: last status {status}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Reads whatever arrives within `for_`.
fn quiet(sender: &mut Sender, for_: Duration) -> Vec<String> {
    sender
        .reader
        .get_ref()
        .set_read_timeout(Some(for_))
        .unwrap();
    let mut out = Vec::new();
    while let Some(line) = sender.try_line() {
        out.push(line);
    }
    sender
        .reader
        .get_ref()
        .set_read_timeout(Some(WITHIN))
        .unwrap();
    out
}

fn input_fault(id: &str, pin: &str, level: &str, trigger: &str) -> String {
    format!(
        "\n[[fault]]\nid = \"{id}\"\nkind = \"input\"\npin = \"{pin}\"\nlevel = \"{level}\"\n{trigger}\n"
    )
}

/// A scenario on limits-router with the settings of `limits-home.toml` (homing on) and the given fault tables.
fn limits_scenario(faults: &str) -> String {
    format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"limits-router\"\njob = \"limits-demo\"\n\
         settings = [\"$22=9\", \"$23=3\", \"$24=100\", \"$25=1000\", \"$26=25\", \"$27=1\", \
         \"$130=300\", \"$131=200\", \"$132=100\"]\n{faults}",
        text(&root().join("config"))
    )
}

/// A door-like input that goes off again after `duration` seconds of the firmware's clock.
fn input_fault_for(id: &str, pin: &str, trigger: &str, duration: &str) -> String {
    format!(
        "\n[[fault]]\nid = \"{id}\"\nkind = \"input\"\npin = \"{pin}\"\nlevel = \"on\"\nduration = {duration}\n{trigger}\n"
    )
}

fn setup(name: &str, body: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = scratch_in("tester-anjs-b-edges", name);
    let scenario = scenario_as(&dir, "scenario.toml", body);
    let rebased = dir.join("rebased.txt");
    (dir, scenario, rebased)
}

fn start_run(dir: &Path, scenario: &Path, rebased: &Path, real: bool, speed: &str) -> Ctl {
    Ctl::start(
        dir,
        scenario,
        real,
        &["--tcp", "0", "--speed", speed, "--rebased", &text(rebased)],
    )
}

fn events_of(ctl: &Ctl, rebased: &Path) -> Vec<String> {
    if rebased.exists() {
        read_lines(rebased)
    } else {
        read_lines(&ctl.events)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The door: while idle, during a jog, during homing; closing without `~`; `~` while the door is open.
// ---------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL simulator (edge: door opens while idle before line 1; the move waits behind it until `~`)"]
fn edge_door_opens_while_idle_and_the_move_waits_for_cycle_start() {
    let (dir, _, rebased) = setup("idle-door", "");
    let scenario = dir.join("scenario.toml");
    std::fs::write(
        &scenario,
        format!(
            "format_version = 1{}{}",
            input_fault("door-idle", "door", "on", "line = 1"),
            input_fault("door-idle-off", "door", "off", "line = 2")
        ),
    )
    .unwrap();
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    s.send("G1 X10 F600\n");
    wait_for(&mut s, "door open while idle", |st| pins(st).contains('D'));
    s.send("G4 P0.01\n");
    wait_for(&mut s, "door closed", |st| head(st) == "Door:0");
    let held = quiet(&mut s, Duration::from_millis(400));
    assert!(
        !held.iter().any(|l| l == "ok"),
        "line 1 answered behind an open door: {held:?}"
    );
    let st = s.status();
    assert!(mpos_x(&st).abs() < 0.0005, "moved behind the door: {st}");
    s.raw(b"~");
    let oks = s.until_reply();
    assert_eq!(oks.last().unwrap(), "ok");
    wait_for(&mut s, "idle at X 10", |st| {
        head(st) == "Idle" && (mpos_x(st) - 10.0).abs() < 0.0005
    });
    ctl.stop();
    let events = events_of(&ctl, &rebased);
    let presses = n_lines(&events)
        .into_iter()
        .filter(|(_, l)| l.contains('D'))
        .count();
    assert_eq!(presses, 1, "one door press: {:?}", n_lines(&events));
    assert_eq!(x_steps(&events).last().unwrap().1, 10 * PER_MM);
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: door opens during a jog at X 20: the jog stops at the door, nothing moves after it closes without `~`, no alarm)"]
fn edge_door_opens_during_a_jog_and_nothing_alarms() {
    let (dir, _, rebased) = setup("jog-door", "");
    let scenario = dir.join("scenario.toml");
    std::fs::write(
        &scenario,
        format!(
            "format_version = 1{}",
            input_fault_for("door-jog", "door", "position = { x = [20, 300] }", "2.0")
        ),
    )
    .unwrap();
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    s.send("$J=G91 X100 F600\n");
    wait_for(&mut s, "door during the jog", |st| pins(st).contains('D'));
    // The jog stops at the door: the position stands still for a while with the door open.
    let end = Instant::now() + WITHIN;
    let mut prev = mpos_x(&s.status());
    let stopped = loop {
        quiet(&mut s, Duration::from_millis(200));
        let now = s.status();
        if (mpos_x(&now) - prev).abs() < 0.0005 {
            break now;
        }
        prev = mpos_x(&now);
        assert!(Instant::now() < end, "the jog did not stop: {now}");
    };
    assert!(
        !head(&stopped).starts_with("Alarm"),
        "alarm during a jog with a door: {stopped}"
    );
    let at = mpos_x(&stopped);
    assert!((20.0..100.0).contains(&at), "stopped at {at}");
    // The door closes after 2 s of the firmware's clock; nothing moves without `~`.
    wait_for(&mut s, "door closed", |st| !pins(st).contains('D'));
    quiet(&mut s, Duration::from_millis(300));
    let st = s.status();
    assert_eq!(
        mpos_x(&st),
        at,
        "moved after the door closed without `~`: {st}"
    );
    assert!(
        !head(&st).starts_with("Alarm"),
        "alarm after the door closed: {st}"
    );
    s.raw(b"~");
    let after = quiet(&mut s, Duration::from_millis(600));
    assert!(!after.iter().any(|l| l.starts_with("ALARM")), "{after:?}");
    ctl.stop();
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a door opened during homing: the firmware's own ALARM:7, no successful homing)"]
fn edge_door_opens_during_homing_gives_the_firmwares_alarm_7() {
    let body = limits_scenario(&input_fault_for(
        "door-homing",
        "door",
        "position = { x = [50, 300] }",
        "2.0",
    ));
    let (dir, scenario, rebased) = setup("homing-door", &body);
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    s.send("$H\n");
    let alarm = s.until("ALARM:7");
    assert!(alarm.last().unwrap().contains("ALARM:7"), "{alarm:?}");
    ctl.stop();
    let raw = read_lines(&ctl.events);
    assert!(
        tagged(&raw, "A").iter().any(|l| fields(l)[2] == "7"),
        "no A 7 event"
    );
    let homed_ok = tagged(&raw, "H")
        .into_iter()
        .any(|l| fields(l).last() == Some(&"1"));
    assert!(!homed_ok, "homing completed although the door opened in it");
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: the door closes without `~`; nothing moves until the cycle start)"]
fn edge_door_closes_without_cycle_start_and_the_machine_waits() {
    let (dir, _, rebased) = setup("closes-no-start", "");
    let scenario = fixture("door.toml");
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
    wait_for(&mut s, "door closed", |st| head(st) == "Door:0");
    let at = mpos_x(&s.status());
    quiet(&mut s, Duration::from_millis(1000));
    let st = s.status();
    assert_eq!(head(&st), "Door:0", "left the door state without `~`: {st}");
    assert_eq!(mpos_x(&st), at, "moved without `~`");
    ctl.stop();
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: `~` while the door is still open does not resume; the next `~` after it closed does)"]
fn edge_cycle_start_while_the_door_is_open_does_not_resume() {
    let (dir, _, rebased) = setup("start-open-door", "");
    let scenario = fixture("door.toml");
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "1");
    let mut s = Sender::connect(ctl.tcp());
    s.send("G1 X100 F600\n");
    wait_for(&mut s, "door open", |st| head(st).starts_with("Door:1"));
    s.raw(b"~");
    let during = quiet(&mut s, Duration::from_millis(200));
    assert!(
        !during.iter().any(|l| l == "ok" || l.starts_with("error")),
        "{during:?}"
    );
    let st = s.status();
    assert!(
        head(&st).starts_with("Door"),
        "resumed with the door open: {st}"
    );
    wait_for(&mut s, "door closed", |st| head(st) == "Door:0");
    let at = mpos_x(&s.status());
    quiet(&mut s, Duration::from_millis(300));
    assert_eq!(
        mpos_x(&s.status()),
        at,
        "moved after the door closed without a new `~`"
    );
    ctl.stop();
}

// ---------------------------------------------------------------------------------------------------------------------
// The e-stop: while in an alarm, the release and the recovery sequence.
// ---------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL simulator (edge: e-stop pressed while the firmware is already in ALARM:3 from a reset input)"]
fn edge_estop_while_in_alarm_shows_e_and_stays_alarmed() {
    let faults = format!(
        "{}{}",
        input_fault(
            "reset-in-motion",
            "reset",
            "on",
            "position = { x = [30, 300] }"
        ),
        input_fault("estop-in-alarm", "estop", "on", "line = 2")
    );
    let body = format!("format_version = 1{faults}");
    let (dir, scenario, rebased) = setup("estop-in-alarm", &body);
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
    s.until("ALARM:3");
    s.send("G1 X0 F600\n");
    wait_for(&mut s, "e-stop shown in alarm", |st| {
        head(st).starts_with("Alarm") && pins(st).contains('E')
    });
    let unlock = s.reply("$X");
    assert!(
        unlock.starts_with("error:"),
        "unlock accepted with the e-stop on: {unlock}"
    );
    ctl.stop();
    let events = events_of(&ctl, &rebased);
    assert_eq!(
        x_steps(&events).last().unwrap().1,
        30 * PER_MM,
        "a step after the reset"
    );
    assert!(n_lines(&events).iter().any(|(_, l)| l.contains('E')));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: e-stop released before line 4, then 0x18 and $X give Idle)"]
fn edge_estop_release_then_soft_reset_and_unlock_recover() {
    let (dir, _, rebased) = setup("estop-release", "");
    let scenario = fixture("estop-release.toml");
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
    s.until("ALARM:10");
    // Lines 2 to 4 go to the broker; it releases the e-stop before line 4 and the firmware stays in its alarm.
    s.send("G4 P0.01\nG4 P0.01\nG4 P0.01\n");
    wait_for(&mut s, "e-stop released", |st| !pins(st).contains('E'));
    s.raw(&[0x18]);
    let welcome = quiet(&mut s, Duration::from_millis(500));
    assert!(
        welcome.iter().any(|l| l.starts_with("Grbl")),
        "no welcome line after 0x18: {welcome:?}"
    );
    let reply = s.command("$X");
    assert_eq!(reply.last().unwrap(), "ok", "{reply:?}");
    wait_for(&mut s, "idle after unlock", |st| head(st) == "Idle");
    ctl.stop();
}

// ---------------------------------------------------------------------------------------------------------------------
// Reset input during a hold; two inputs at one tick.
// ---------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL simulator (edge: reset input during a feed hold: no step after the reset, nothing resumes)"]
fn edge_reset_input_during_a_hold_leaves_no_step_after_it() {
    let faults = format!(
        "{}{}",
        input_fault("hold-at-30", "hold", "on", "position = { x = [30, 300] }"),
        input_fault("reset-in-hold", "reset", "on", "line = 2")
    );
    let body = format!("format_version = 1{faults}");
    let (dir, scenario, rebased) = setup("reset-in-hold", &body);
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
    s.send("G4 P0.01\n");
    quiet(&mut s, Duration::from_millis(500));
    let st = s.status();
    assert!(!head(&st).starts_with("Run"), "still moving: {st}");
    quiet(&mut s, Duration::from_millis(300));
    ctl.stop();
    let events = events_of(&ctl, &rebased);
    let reset_tick = tagged(&events, "F")
        .into_iter()
        .find(|l| fields(l).get(2) == Some(&"reset-in-hold"))
        .map(|l| l.split_whitespace().next().unwrap().parse::<u64>().unwrap());
    let last_step = x_steps(&events).last().unwrap().0;
    if let Some(tick) = reset_tick {
        assert!(
            last_step <= tick,
            "a step after the reset: {last_step} > {tick}"
        );
    }
    let states: Vec<String> = tagged(&events, "R")
        .into_iter()
        .map(|l| fields(l)[2].to_owned())
        .collect();
    assert!(states.iter().any(|s| s == "hold"), "no hold: {states:?}");
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: an input and the X limit switch on the same step: one N line with X and D, ALARM:1)"]
fn edge_an_input_and_a_limit_switch_on_the_same_step_share_one_change() {
    // No homing: the homing cycle would pass the box too. Hard limits on ($21=1), so the press is the firmware's ALARM:1.
    let faults = input_fault_for(
        "door-at-switch",
        "door",
        "position = { x = [-2.0, -1.0] }",
        "2.0",
    );
    let body = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"limits-router\"\njob = \"limits-demo\"\n\
         settings = [\"$21=1\", \"$22=9\", \"$23=3\", \"$27=1\", \"$130=300\", \"$131=200\", \"$132=100\"]\n{faults}",
        text(&root().join("config"))
    );
    let (dir, scenario, rebased) = setup("door-and-switch", &body);
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    s.send("G0 X-160\n");
    let alarm = s.until("ALARM:1");
    assert!(alarm.last().unwrap().contains("ALARM:1"), "{alarm:?}");
    let st = wait_for(&mut s, "switch and door shown", |st| {
        pins(st).contains("XD")
    });
    assert!(pins(&st).contains("XD"), "{st}");
    ctl.stop();
    let events = events_of(&ctl, &rebased);
    let both: Vec<(u64, String)> = n_lines(&events)
        .into_iter()
        .filter(|(_, l)| l.contains('X') && l.contains('D'))
        .collect();
    assert_eq!(
        both.len(),
        1,
        "one change with both: {:?}",
        n_lines(&events)
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: door and e-stop at X 30 on the same step: one N line with both letters, alarm 10)"]
fn edge_two_inputs_at_the_same_step_are_one_change_with_both_letters() {
    let faults = format!(
        "{}{}",
        input_fault("door-at-30", "door", "on", "position = { x = [30, 300] }"),
        input_fault("estop-at-30", "estop", "on", "position = { x = [30, 300] }")
    );
    let body = format!("format_version = 1{faults}");
    let (dir, scenario, rebased) = setup("two-at-30", &body);
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
    s.until("ALARM:10");
    let st = wait_for(&mut s, "both inputs shown", |st| {
        pins(st).contains('D') && pins(st).contains('E')
    });
    assert!(head(&st).starts_with("Alarm"), "{st}");
    ctl.stop();
    let events = events_of(&ctl, &rebased);
    let n = n_lines(&events);
    let on: Vec<&(u64, String)> = n
        .iter()
        .filter(|(_, l)| l.contains('D') && l.contains('E'))
        .collect();
    assert_eq!(on.len(), 1, "one line with both letters: {n:?}");
    let at_30 = x_steps(&events)
        .into_iter()
        .find(|(_, x)| *x >= 30 * PER_MM)
        .unwrap()
        .0;
    assert_eq!(on[0].0, at_30);
}

// ---------------------------------------------------------------------------------------------------------------------
// Triggers that are never reached; bad keys; reset with another scenario.
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn edge_an_input_whose_position_is_never_reached_is_listed_as_not_fired() {
    let body = format!(
        "format_version = 1{}",
        input_fault("door-far", "door", "on", "position = { x = [250, 300] }")
    );
    let (dir, scenario, rebased) = setup("never", &body);
    let mut ctl = start_run(&dir, &scenario, &rebased, false, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
    wait_for(&mut s, "idle", |st| {
        head(st) == "Idle" && (mpos_x(st) - 100.0).abs() < 0.0005
    });
    ctl.stop();
    let dump = ctl.dump_file();
    let fault = &dump["faults"][0];
    assert_eq!(fault["fired"], Value::Bool(false), "{fault}");
    // Lead's correction (review finding): the dump schema leaves `inputs` out when no input changed (spec anjs part A1,
    // docs/config-formats.md "inputs, states, homed ... left out when empty, so older dumps are unchanged"); `alarms` is
    // the only one of these keys that is always there. An empty `inputs` list would change every older dump.
    assert_eq!(
        dump.get("inputs"),
        None,
        "the dump leaves `inputs` out when no input changed"
    );
    assert_eq!(
        n_lines(&events_of(&ctl, &rebased)),
        Vec::new(),
        "no input change in the events"
    );
}

#[test]
fn edge_input_keys_of_the_wrong_type_fail_the_load() {
    let cases = [
        (
            "duration-text",
            "pin = \"door\"\nlevel = \"on\"\nduration = \"2\"\nline = 1\n",
        ),
        ("level-bool", "pin = \"door\"\nlevel = true\nline = 1\n"),
        ("no-trigger", "pin = \"door\"\nlevel = \"on\"\n"),
    ];
    for (name, keys) in cases {
        let dir = scratch_in("tester-anjs-b-edges", name);
        let body =
            format!("format_version = 1\n\n[[fault]]\nid = \"bad\"\nkind = \"input\"\n{keys}");
        let scenario = scenario_as(&dir, "scenario.toml", &body);
        let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
            .args([
                "run",
                "--events",
                &text(&dir.join("events.txt")),
                "--scenario",
                &text(&scenario),
                "--firmware",
                &text(&stand_in()),
                "--tcp",
                "0",
            ])
            .current_dir(root())
            .output()
            .unwrap();
        assert!(!out.status.success(), "{name}: loaded");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            stderr.lines().filter(|l| !l.is_empty()).count(),
            1,
            "{name}: {stderr}"
        );
    }
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: machsim-ctl reset with estop.toml after door.toml: the door is gone, the e-stop is in)"]
fn edge_reset_with_another_scenario_replaces_the_inputs() {
    let (dir, _, rebased) = setup("reset-other", "");
    let mut ctl = start_run(&dir, &fixture("door.toml"), &rebased, true, "0");
    let (status, _, stderr) = ctl.reset(Some(&fixture("estop.toml")));
    assert!(status.success(), "reset failed: {stderr}");
    let dump = ctl.dump_now();
    let ids: Vec<&str> = dump["faults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["estop-presses"], "{dump}");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
    s.until("ALARM:10");
    let st = wait_for(&mut s, "e-stop shown", |st| pins(st).contains('E'));
    assert!(
        !pins(&st).contains('D'),
        "the door of the old scenario fired: {st}"
    );
    ctl.stop();
    let events = events_of(&ctl, &rebased);
    assert!(n_lines(&events).iter().all(|(_, l)| !l.contains('D')));
    assert_eq!(x_steps(&events).last().unwrap().1, 30 * PER_MM);
}

// ---------------------------------------------------------------------------------------------------------------------
// Inputs files of header versions 1 to 3 with the new firmware.
// ---------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL simulator (edge: limits-router writes the version 1 inputs file: $H still homes to 0)"]
fn edge_header_1_limits_router_still_homes() {
    let (dir, _, rebased) = setup("header1", "");
    let scenario = dir.join("scenario.toml");
    std::fs::write(&scenario, limits_scenario("")).unwrap();
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("$H").last().unwrap(), "ok");
    wait_for(&mut s, "homed", |st| {
        head(st) == "Idle" && mpos_x(st).abs() < 0.0005
    });
    ctl.stop();
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: the VF1 file, version 2 with shut-off lines, homes with the new firmware)"]
fn edge_header_2_vf1_still_homes_to_zero() {
    let (dir, _, rebased) = setup("header2", "");
    let scenario = dir.join("scenario.toml");
    std::fs::write(
        &scenario,
        "format_version = 1\nmachine = \"db:unclephil-volksfraese-vf1\"\n",
    )
    .unwrap();
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("$H").last().unwrap(), "ok");
    wait_for(&mut s, "homed", |st| {
        head(st) == "Idle" && mpos_x(st).abs() < 0.0005
    });
    ctl.stop();
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a delay fault on a time trigger, version 3 with gap and at lines: homing still completes)"]
fn edge_header_3_delay_fault_with_homing_still_completes() {
    let body = limits_scenario(
        "\n[[fault]]\nid = \"slow-reply\"\nkind = \"delay\"\ntime = 0.5\ndelay = 0.2\n",
    );
    let (dir, scenario, rebased) = setup("header3", &body);
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("$H").last().unwrap(), "ok");
    wait_for(&mut s, "homed", |st| {
        head(st) == "Idle" && mpos_x(st).abs() < 0.0005
    });
    ctl.stop();
    assert_eq!(ctl.dump_file()["faults"][0]["fired"], Value::Bool(true));
}
