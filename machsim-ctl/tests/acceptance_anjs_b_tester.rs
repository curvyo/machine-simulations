//! Black-box acceptance tests of anjs part B (`specs/anjs-limit-home-door-estop-inputs`, criteria 16 to 24, with the
//! dated notes of 2026-12-25 and the Amendment). Written from the specification before the implementation was read.
//! Runs over TCP (`--tcp 0`) with an `ok` handshake. Real-firmware tests are `#[ignore]` and need
//! `scripts/build_grblhal.sh`; the others run on the stand-in or without a firmware.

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

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use kbc_support::*;
use serde_json::Value;

/// Steps per mm of the built-in machine and of limits-router.
const PER_MM: i64 = 250;

/// The fixture scenarios of anjs part B (`tests/fixtures/scenarios`).
fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures/scenarios").join(name)
}

fn fields(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

fn tick_of(line: &str) -> u64 {
    fields(line)[0].parse().unwrap()
}

/// Every event line with the tag `tag`, in file order.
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
        assert_eq!(f.len(), 4, "{line}");
        let bits: u32 = f[2].parse().unwrap();
        let dir: u32 = f[3].parse().unwrap();
        if bits & 1 != 0 {
            x += if dir & 1 != 0 { -1 } else { 1 };
        }
        out.push((f[0].parse().unwrap(), x));
    }
    out
}

/// The `N` lines as (tick, letters); `-` means none.
fn n_lines(events: &[String]) -> Vec<(u64, String)> {
    tagged(events, "N")
        .into_iter()
        .map(|line| {
            let f = fields(line);
            (f[0].parse().unwrap(), f[2].to_owned())
        })
        .collect()
}

/// The `R` lines as (tick, state).
fn r_lines(events: &[String]) -> Vec<(u64, String)> {
    tagged(events, "R")
        .into_iter()
        .map(|line| {
            let f = fields(line);
            (f[0].parse().unwrap(), f[2].to_owned())
        })
        .collect()
}

/// The lines of the events that a rebased run must repeat exactly: steps, input changes and states.
fn same_kind(events: &[String]) -> Vec<String> {
    events
        .iter()
        .filter(|line| {
            let f = fields(line);
            f.len() >= 2 && matches!(f[1], "S" | "N" | "R")
        })
        .cloned()
        .collect()
}

/// The status line without `<` and `>`, split into its `|` fields.
fn parts(status: &str) -> Vec<String> {
    status
        .trim_start_matches('<')
        .trim_end_matches('>')
        .split('|')
        .map(str::to_owned)
        .collect()
}

/// The first field of a status line: `Idle`, `Door:1`, `Alarm:3`...
fn head(status: &str) -> String {
    parts(status).into_iter().next().unwrap_or_default()
}

/// The `Pn:` letters of a status line, `""` when none.
fn pins(status: &str) -> String {
    parts(status)
        .into_iter()
        .find_map(|p| p.strip_prefix("Pn:").map(str::to_owned))
        .unwrap_or_default()
}

/// The X of `MPos:` in millimetres.
fn mpos_x(status: &str) -> f64 {
    let mpos = parts(status)
        .into_iter()
        .find_map(|p| p.strip_prefix("MPos:").map(str::to_owned))
        .unwrap_or_else(|| panic!("no MPos in {status}"));
    mpos.split(',').next().unwrap().parse().unwrap()
}

/// Polls `?` until `ok` holds for the status line; fails after the guard time.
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

/// Reads whatever arrives within `for_` and returns it.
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

/// The `[[fault]]` table of part B's `input`: `pin`, `level`, optional `duration`, one trigger line.
fn input_fault(id: &str, pin: &str, level: &str, trigger: &str) -> String {
    format!(
        "\n[[fault]]\nid = \"{id}\"\nkind = \"input\"\npin = \"{pin}\"\nlevel = \"{level}\"\n{trigger}\n"
    )
}

/// A run's directory, the scenario file in it and the rebased event file path.
fn setup(name: &str, body: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = scratch_in("tester-anjs-b", name);
    let scenario = scenario_as(&dir, "scenario.toml", body);
    let rebased = dir.join("rebased.txt");
    (dir, scenario, rebased)
}

/// Starts a run on the built simulator (or the stand-in) with a TCP sender.
fn start_run(dir: &Path, scenario: &Path, rebased: &Path, real: bool, speed: &str) -> Ctl {
    Ctl::start(
        dir,
        scenario,
        real,
        &["--tcp", "0", "--speed", speed, "--rebased", &text(rebased)],
    )
}

/// Reads the rebased events if the run wrote them, else the raw events.
fn events_of(ctl: &Ctl, rebased: &Path) -> Vec<String> {
    if rebased.exists() {
        read_lines(rebased)
    } else {
        read_lines(&ctl.events)
    }
}

/// Runs `body` while `threads` busy loops share the host, then stops them and reaps them.
fn under_load(threads: usize, body: impl FnOnce()) {
    let mut loops: Vec<std::process::Child> = (0..threads)
        .map(|_| {
            Command::new("sh")
                .args(["-c", "while :; do :; done"])
                .spawn()
                .unwrap()
        })
        .collect();
    body();
    for child in &mut loops {
        child.kill().unwrap();
        child.wait().unwrap();
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 16: door at X 50 for 2 s, then `~`.
// ---------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 16: door at X 50, 2 s, cycle start after the door closed)"]
fn c16_door_at_x50_stops_the_move_and_cycle_start_completes_it() {
    let (dir, _, rebased) = setup("c16", "");
    let scenario = fixture("door.toml");
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
    // The door closes after 2 s of the firmware's clock and the machine waits for `~`.
    let closed = wait_for(&mut s, "door closed", |st| head(st) == "Door:0");
    assert!(
        mpos_x(&closed) < 100.0,
        "moved to the end while the door was open: {closed}"
    );
    assert_eq!(
        pins(&closed),
        "",
        "the door input is off once it closed: {closed}"
    );
    // Nothing moves while the door stays closed and no cycle start comes.
    let before = mpos_x(&closed);
    quiet(&mut s, Duration::from_millis(300));
    assert_eq!(mpos_x(&s.status()), before, "moved without `~`");
    s.raw(b"~");
    let done = wait_for(&mut s, "idle at X 100", |st| {
        head(st) == "Idle" && (mpos_x(st) - 100.0).abs() < 0.0005
    });
    assert!(head(&done).starts_with("Idle"));
    ctl.stop();

    let events = events_of(&ctl, &rebased);
    let steps = x_steps(&events);
    let door_on: Vec<_> = n_lines(&events)
        .into_iter()
        .filter(|(_, l)| l.contains('D'))
        .collect();
    assert_eq!(
        door_on.len(),
        1,
        "one door press in the events: {door_on:?}"
    );
    let first_at_50 = steps.iter().find(|(_, x)| *x >= 50 * PER_MM).unwrap().0;
    assert_eq!(
        door_on[0].0, first_at_50,
        "the door input changes at the first step at X 50.000"
    );
    let states: Vec<String> = r_lines(&events).into_iter().map(|(_, s)| s).collect();
    assert!(
        states.iter().any(|s| s == "door"),
        "no door state in {states:?}"
    );
    let dump = ctl.dump_file();
    let inputs = dump["inputs"].as_array().unwrap();
    assert_eq!(inputs.len(), 2, "two input changes in the dump: {inputs:?}");
    let fault = &dump["faults"][0];
    assert_eq!(fault["fired"], Value::Bool(true));
    assert!(
        (fault["position"]["x"].as_f64().unwrap() - 50.0).abs() < 0.01,
        "{fault}"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 16 at --speed 1: Door:2, Door:1 and Door:0 in turn)"]
fn c16_door_sub_states_are_seen_at_real_speed() {
    let (dir, _, rebased) = setup("c16-speed1", "");
    let scenario = fixture("door.toml");
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "1");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
    let mut seen: Vec<String> = Vec::new();
    let end = Instant::now() + WITHIN;
    loop {
        let st = head(&s.status());
        if seen.last() != Some(&st) {
            seen.push(st.clone());
        }
        if st == "Door:0" {
            break;
        }
        assert!(Instant::now() < end, "no Door:0: {seen:?}");
    }
    assert!(
        seen.contains(&"Door:2".to_owned()),
        "no slowing state: {seen:?}"
    );
    assert!(
        seen.contains(&"Door:1".to_owned()),
        "no stopped state with the door open: {seen:?}"
    );
    s.raw(b"~");
    wait_for(&mut s, "idle", |st| head(st) == "Idle");
    ctl.stop();
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 17: two runs of criterion 16, one under load.
// ---------------------------------------------------------------------------------------------------------------------

/// One run of criterion 16 that ends when the door has closed; returns its S, N and R lines up to the door's closing.
fn door_run(name: &str, loaded: bool) -> Vec<String> {
    let (dir, _, rebased) = setup(name, "");
    let scenario = fixture("door.toml");
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    let mut lines = Vec::new();
    let run = |s: &mut Sender| {
        assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
        wait_for(s, "door closed", |st| head(st) == "Door:0");
    };
    if loaded {
        under_load(3, || run(&mut s));
    } else {
        run(&mut s);
    }
    ctl.stop();
    let events = events_of(&ctl, &rebased);
    // Up to and including the N line that closes the door: the deceleration after it opened is part of it.
    let n: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, l)| fields(l).get(1) == Some(&"N"))
        .map(|(i, _)| i)
        .collect();
    let close = *n.last().expect("no N line");
    for line in same_kind(&events[..=close]) {
        lines.push(line);
    }
    lines
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 17: two runs, one under load, the same S, N and R lines up to the door closing)"]
fn c17_two_runs_one_under_load_have_the_same_events_up_to_the_door_closing() {
    let quiet_run = door_run("c17-quiet", false);
    let loaded_run = door_run("c17-load", true);
    assert!(
        quiet_run.iter().any(|l| l.contains(" N D")),
        "no door press"
    );
    assert_eq!(quiet_run.len(), loaded_run.len(), "run lengths differ");
    assert_eq!(quiet_run, loaded_run);
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 17 at --speed 1: the whole run is the same in two runs, one under load)"]
fn c17_whole_run_is_the_same_at_real_speed() {
    let run = |name: &str| {
        let (dir, _, rebased) = setup(name, "");
        let scenario = fixture("door.toml");
        let mut ctl = start_run(&dir, &scenario, &rebased, true, "1");
        let mut s = Sender::connect(ctl.tcp());
        assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
        wait_for(&mut s, "door closed", |st| head(st) == "Door:0");
        s.raw(b"~");
        wait_for(&mut s, "idle", |st| head(st) == "Idle");
        ctl.stop();
        same_kind(&events_of(&ctl, &rebased))
    };
    let quiet_run = run("c17-speed1-a");
    let mut loaded_run = Vec::new();
    under_load(4, || loaded_run = run("c17-speed1-b"));
    let runs = [quiet_run, loaded_run];
    assert_eq!(runs[0], runs[1]);
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 18: e-stop at X 30.
// ---------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 18: e-stop at X 30 stops at once with ALARM:10, E in Pn:, no unlock)"]
fn c18_estop_at_x30_stops_at_once_and_does_not_unlock_while_on() {
    let (dir, _, rebased) = setup("c18", "");
    let scenario = fixture("estop.toml");
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
    let mut alarm = s.until("ALARM:10");
    alarm.extend(quiet(&mut s, Duration::from_millis(300)));
    assert!(
        alarm.iter().any(|l| l.contains("Emergency stop")),
        "{alarm:?}"
    );
    let st = wait_for(&mut s, "alarm with E", |st| {
        head(st).starts_with("Alarm") && pins(st).contains('E')
    });
    assert!(pins(&st).contains('E'), "{st}");
    assert_eq!(s.reply("$X"), "error:79", "unlock while the e-stop is on");
    s.raw(&[0x18]);
    let after_reset = quiet(&mut s, Duration::from_millis(800));
    assert!(
        after_reset
            .iter()
            .all(|l| !l.contains("Grbl") && !l.starts_with("[MSG:'$H'")),
        "a soft reset gave a welcome line while the e-stop is on: {after_reset:?}"
    );
    ctl.stop();

    let events = events_of(&ctl, &rebased);
    let steps = x_steps(&events);
    assert_eq!(
        steps.last().unwrap().1,
        30 * PER_MM,
        "last step is not X 30.000"
    );
    let e = n_lines(&events);
    assert!(
        e.iter().any(|(_, l)| l.contains('E')),
        "no E in the N lines: {e:?}"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 19: reset input in motion at X 30.
// ---------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 19: reset input at X 30 in motion gives ALARM:3 at X 30.000, twice the same)"]
fn c19_reset_input_in_motion_is_alarm_3_at_x30_in_two_runs() {
    let mut runs = Vec::new();
    for name in ["c19-a", "c19-b"] {
        let (dir, _, rebased) = setup(name, "");
        let scenario = fixture("input-reset.toml");
        let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
        let mut s = Sender::connect(ctl.tcp());
        assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
        let lines = s.until("ALARM:3");
        assert!(lines.last().unwrap().contains("ALARM:3"));
        ctl.stop();
        let events = events_of(&ctl, &rebased);
        assert_eq!(
            x_steps(&events).last().unwrap().1,
            30 * PER_MM,
            "{name}: last step"
        );
        runs.push(same_kind(&events));
    }
    assert_eq!(runs[0], runs[1]);
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 20: feed hold at X 30, cycle start as an input.
// ---------------------------------------------------------------------------------------------------------------------

/// Runs criterion 20's program: `G1 X100 F600` and a dwell on line 2 that the start input lets through.
fn hold_run(name: &str) -> (Vec<String>, f64, Ctl) {
    let (dir, _, rebased) = setup(name, "");
    let scenario = fixture("input-hold-start.toml");
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
    // Line 2 waits in the broker until the machine stands in its hold; the start input is then pressed and line 2 goes on.
    assert_eq!(s.command("G4 P0.01").last().unwrap(), "ok");
    let done = wait_for(&mut s, "idle at X 100", |st| {
        head(st) == "Idle" && (mpos_x(st) - 100.0).abs() < 0.0005
    });
    let x = mpos_x(&done);
    ctl.stop();
    (events_of(&ctl, &rebased), x, ctl)
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 20: feed hold at X 30, then the start input; the move completes at X 100)"]
fn c20_hold_then_start_input_completes_the_move_in_two_runs() {
    let (events_a, x_a, ctl_a) = hold_run("c20-a");
    let (events_b, x_b, _ctl_b) = hold_run("c20-b");
    assert!((x_a - 100.0).abs() < 0.0005 && (x_b - 100.0).abs() < 0.0005);
    let states: Vec<String> = r_lines(&events_a).into_iter().map(|(_, s)| s).collect();
    let hold = states
        .iter()
        .position(|s| s == "hold")
        .expect("no hold state");
    assert!(
        states[hold..].iter().any(|s| s == "run"),
        "no run after the hold: {states:?}"
    );
    // The first steps after the start differ by a fraction of a millisecond between runs (notes of 2026-12-25), so the
    // runs are compared through the input and then the step count and the end position.
    let steps_a = x_steps(&events_a);
    let steps_b = x_steps(&events_b);
    assert_eq!(steps_a.len(), steps_b.len(), "step counts differ");
    assert_eq!(steps_a.last(), steps_b.last());
    assert_eq!(steps_a.last().unwrap().1, 100 * PER_MM);
    let letters = |e: &[String]| n_lines(e).into_iter().map(|(_, l)| l).collect::<Vec<_>>();
    assert_eq!(letters(&events_a), letters(&events_b));
    let _ = ctl_a;
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 21: door before line 3, closed before line 5.
// ---------------------------------------------------------------------------------------------------------------------

/// One run of criterion 21's five-line program; returns the events read after the run ended.
fn lines_run(name: &str) -> (Vec<String>, Vec<String>) {
    let (dir, _, rebased) = setup(name, "");
    let scenario = fixture("input-lines.toml");
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X10 F600").last().unwrap(), "ok");
    assert_eq!(s.command("G1 X20 F600").last().unwrap(), "ok");
    // Line 3 is taken in behind the open door and answered only after the cycle start.
    s.send("G1 X30 F600\n");
    wait_for(&mut s, "door open", |st| head(st).starts_with("Door:1"));
    s.send("G1 X40 F600\nG1 X50 F600\n");
    wait_for(&mut s, "door closed", |st| head(st) == "Door:0");
    s.raw(b"~");
    let oks: Vec<String> = (0..3).map(|_| s.until_reply().pop().unwrap()).collect();
    assert_eq!(oks, ["ok", "ok", "ok"]);
    wait_for(&mut s, "idle at X 50", |st| {
        head(st) == "Idle" && (mpos_x(st) - 50.0).abs() < 0.0005
    });
    ctl.stop();
    // The raw file keeps the idle markers `I`, which the rebased file leaves out.
    (events_of(&ctl, &rebased), read_lines(&ctl.events))
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 21: door before line 3 and off before line 5; no step behind the open door; the same in two runs)"]
fn c21_door_between_lines_two_and_five_queues_line_three_and_repeats() {
    let (a, raw_a) = lines_run("c21-a");
    let (b, _) = lines_run("c21-b");
    let n = n_lines(&a);
    assert_eq!(n.len(), 2, "two input changes: {n:?}");
    let (on, off) = (n[0].0, n[1].0);
    assert!(on <= off);
    // No step between the door opening and closing.
    assert!(
        x_steps(&a).iter().all(|(t, _)| *t <= on || *t >= off),
        "a step behind the open door"
    );
    // The N line lies in the idle group that follows line 2's move: the last idle marker before it is `I 1`.
    let raw_on = n_lines(&raw_a)
        .into_iter()
        .find(|(_, l)| l.contains('D'))
        .expect("no door press in the raw file")
        .0;
    let before: Vec<&String> = tagged(&raw_a, "I")
        .into_iter()
        .filter(|l| tick_of(l) <= raw_on)
        .collect();
    assert_eq!(
        fields(before.last().expect("no idle marker")).get(2),
        Some(&"1")
    );
    assert_eq!(same_kind(&a), same_kind(&b));
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 22: each input shows its letter in Pn:.
// ---------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 22: door D, reset R, hold H, start S, e-stop E in Pn:)"]
fn c22_each_input_shows_its_letter_in_pn() {
    for (pin, letter) in [
        ("door", 'D'),
        ("reset", 'R'),
        ("hold", 'H'),
        ("start", 'S'),
        ("estop", 'E'),
    ] {
        let dir = scratch_in("tester-anjs-b", &format!("c22-{pin}"));
        let body = format!(
            "format_version = 1{}",
            input_fault("pressed", pin, "on", "line = 1")
        );
        let scenario = scenario_as(&dir, "scenario.toml", &body);
        let rebased = dir.join("rebased.txt");
        let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
        let mut s = Sender::connect(ctl.tcp());
        s.send("G1 X0 F600\n");
        let st = wait_for(&mut s, pin, |st| pins(st).contains(letter));
        assert_eq!(pins(&st), letter.to_string(), "{pin}: {st}");
        ctl.stop();
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 23: bad input faults fail the load, one line, no simulator.
// ---------------------------------------------------------------------------------------------------------------------

/// Runs `machsim-ctl run` with a scenario body and returns its status and stderr lines; no firmware is started.
fn load_fails(name: &str, body: &str) -> (bool, Vec<String>, String) {
    let dir = scratch_in("tester-anjs-b", name);
    let scenario = scenario_as(&dir, "scenario.toml", body);
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args([
            "run",
            "--events",
            &text(&dir.join("events.txt")),
            "--dump",
            &text(&dir.join("dump.json")),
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
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr)
        .lines()
        .map(str::to_owned)
        .collect();
    (out.status.success(), stderr, stdout)
}

#[test]
fn c23_bad_input_faults_fail_the_load_with_one_line_naming_the_key() {
    let cases = [
        ("pin", "pin = \"buzzer\"\nlevel = \"on\"\nline = 1\n"),
        ("level", "pin = \"door\"\nlevel = \"up\"\nline = 1\n"),
        (
            "duration",
            "pin = \"door\"\nlevel = \"on\"\nduration = 0\nline = 1\n",
        ),
        ("level", "pin = \"door\"\nline = 1\n"),
    ];
    for (key, keys) in cases {
        let body =
            format!("format_version = 1\n\n[[fault]]\nid = \"bad\"\nkind = \"input\"\n{keys}");
        let (ok, stderr, stdout) = load_fails(&format!("c23-{key}-{}", keys.len()), &body);
        assert!(!ok, "{key}: the load succeeded");
        assert_eq!(stderr.len(), 1, "{key}: {stderr:?}");
        assert!(stderr[0].contains("scenario.toml:"), "{key}: {stderr:?}");
        assert!(stderr[0].contains(key), "{key} not named: {stderr:?}");
        assert!(
            !stdout.contains("control "),
            "{key}: a simulator was started: {stdout}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 24: CPU time with and without a door that never fires.
// ---------------------------------------------------------------------------------------------------------------------

/// The CPU ticks (1/100 s) of every child process of `parent`, from `/proc`.
fn child_cpu_ticks(parent: u32) -> u64 {
    let mut total = 0;
    for entry in fs::read_dir("/proc").unwrap().flatten() {
        let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        let Some(close) = stat.rfind(')') else {
            continue;
        };
        let f: Vec<&str> = stat[close + 2..].split_whitespace().collect();
        // Fields from the state (field 3) on: ppid is index 1, utime index 11, stime index 12.
        if f.len() > 12 && f[1].parse::<u32>().ok() == Some(parent) {
            total += f[11].parse::<u64>().unwrap() + f[12].parse::<u64>().unwrap();
        }
    }
    total
}

/// A short program on limits-router after `$H`, with an optional door input at X 290 to 300 (never reached).
fn spike_run(name: &str, with_door: bool) -> u64 {
    let fault = if with_door {
        input_fault("door-never", "door", "on", "position = { x = [290, 300] }")
    } else {
        String::new()
    };
    let body = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"limits-router\"\njob = \"limits-demo\"\n\
         settings = [\"$22=9\", \"$23=3\", \"$24=100\", \"$25=1000\", \"$26=25\", \"$27=1\", \
         \"$130=300\", \"$131=200\", \"$132=100\"]\n{fault}",
        text(&root().join("config"))
    );
    let (dir, _, rebased) = setup(name, &body);
    let scenario = dir.join("scenario.toml");
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("$H").last().unwrap(), "ok");
    wait_for(&mut s, "homed", |st| head(st) == "Idle");
    let before = child_cpu_ticks(ctl.child.id());
    for _ in 0..8 {
        for line in [
            "G1 X40 F600",
            "G1 Y30 F600",
            "G1 Z-10 F300",
            "G1 X0 Y0 F600",
            "G1 Z0 F300",
        ] {
            assert_eq!(s.command(line).last().unwrap(), "ok", "{line}");
        }
    }
    wait_for(&mut s, "idle again", |st| {
        head(st) == "Idle" && mpos_x(st).abs() < 0.0005
    });
    let after = child_cpu_ticks(ctl.child.id());
    ctl.stop();
    assert!(after > before, "no CPU time measured");
    after - before
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 24: CPU time with a door that never fires within 5 percent of without)"]
fn c24_a_door_that_never_fires_costs_no_more_than_5_percent_cpu() {
    let mut without = Vec::new();
    let mut with = Vec::new();
    for round in 0..3 {
        without.push(spike_run(&format!("c24-without-{round}"), false));
        with.push(spike_run(&format!("c24-with-{round}"), true));
    }
    let a = without.iter().sum::<u64>() as f64;
    let b = with.iter().sum::<u64>() as f64;
    assert!(
        (b - a).abs() <= 0.05 * a,
        "CPU ticks without {without:?} with {with:?}: more than 5 percent apart"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Round 2 (tester, after the fixes of the review): the broker's wait for a line-triggered press and the door wait.
// ---------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL simulator (round 2: a cycle start with the door still open keeps the lines behind it; the door off at line 5 closes it)"]
fn r2_a_cycle_start_with_the_door_still_open_keeps_the_lines_behind_it() {
    let (dir, _, rebased) = setup("r2-door-cycle-start", "");
    let scenario = fixture("input-lines.toml");
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X10 F600").last().unwrap(), "ok");
    assert_eq!(s.command("G1 X20 F600").last().unwrap(), "ok");
    s.send("G1 X30 F600\n");
    wait_for(&mut s, "door open", |st| head(st).starts_with("Door:1"));
    // The firmware ignores a cycle start while the door is ajar; the lines behind it wait for the door to close.
    s.raw(b"~");
    s.send("G1 X40 F600\nG1 X50 F600\n");
    wait_for(&mut s, "door closed by the input before line 5", |st| {
        head(st) == "Door:0"
    });
    s.raw(b"~");
    let oks: Vec<String> = (0..3).map(|_| s.until_reply().pop().unwrap()).collect();
    assert_eq!(oks, ["ok", "ok", "ok"]);
    wait_for(&mut s, "idle at X 50", |st| {
        head(st) == "Idle" && (mpos_x(st) - 50.0).abs() < 0.0005
    });
    ctl.stop();
    let events = events_of(&ctl, &rebased);
    let n = n_lines(&events);
    assert_eq!(n.len(), 2, "one press and one release: {n:?}");
    let (on, off) = (n[0].0, n[1].0);
    assert!(
        x_steps(&events).iter().all(|(t, _)| *t <= on || *t >= off),
        "a step behind the open door"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (round 2: a door press at line 2 behind a delay fault at X 20 waits until the machine is at rest at X 100)"]
fn r2_a_press_at_line_two_waits_for_rest_after_a_delay_fault_at_x20() {
    let body = "format_version = 1\n\
        [[fault]]\nid = \"slow-at-20\"\nkind = \"delay\"\ndelay = 0.5\nposition = { x = [20, 300] }\n\
        [[fault]]\nid = \"door-at-line-2\"\nkind = \"input\"\npin = \"door\"\nlevel = \"on\"\nduration = 1.0\nline = 2\n";
    let (dir, scenario, rebased) = setup("r2-delay-press", body);
    let mut ctl = start_run(&dir, &scenario, &rebased, true, "0");
    let mut s = Sender::connect(ctl.tcp());
    assert_eq!(s.command("G1 X100 F600").last().unwrap(), "ok");
    s.send("G1 X0 F600\n");
    wait_for(&mut s, "door closed after its duration", |st| {
        head(st) == "Door:0"
    });
    s.raw(b"~");
    assert_eq!(s.until_reply().pop().unwrap(), "ok");
    wait_for(&mut s, "idle at X 0", |st| {
        head(st) == "Idle" && mpos_x(st).abs() < 0.0005
    });
    ctl.stop();
    // The raw events: the rebased file leaves out the idle time, so the press and the last step share a tick there.
    let events = read_lines(&ctl.events);
    let press = n_lines(&events)
        .into_iter()
        .find(|(_, l)| l.contains('D'))
        .expect("no door press")
        .0;
    let before: Vec<(u64, i64)> = x_steps(&events)
        .into_iter()
        .filter(|(t, _)| *t < press)
        .collect();
    assert_eq!(
        before.last().map(|(_, x)| *x),
        Some(100 * PER_MM),
        "the press came before the move to X 100 was done (press at tick {press})"
    );
}
