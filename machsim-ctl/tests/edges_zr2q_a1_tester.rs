//! Edge tests of zr2q part A-i (the core's touch-off of `$341` 1 to 3, spec `specs/zr2q-grblhal-tool-change-sequences`),
//! written by the tester after the acceptance tests (`acceptance_zr2q_a1_tester.rs`) and after reading the branch's diff.
//! Real-firmware tests are `#[ignore]`; the others run on the stand-in or without a firmware.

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
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use kbc_support::reap;
use kbc_support::*;

const MM: f64 = 0.02;

const HOMING: &[&str] = &[
    "$22=9", "$23=3", "$24=100", "$25=1000", "$26=25", "$27=1", "$130=300", "$131=200", "$132=100",
];

const DEMO_GCODE: &str = "tests/fixtures/tool-change-mode3.nc";

// ---------------------------------------------------------------- scenarios and processes

fn argv_owned(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// A scenario in `dir` with the homing settings and `$341=<mode>`, the machine and tool table as given.
fn scenario_for(dir: &Path, config: &Path, machine: &str, tools: &str, mode: u32) -> PathBuf {
    let mut settings: Vec<String> = HOMING.iter().map(|s| (*s).to_owned()).collect();
    settings.push(format!("$341={mode}"));
    let list = settings
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let body = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"{machine}\"\ntools = \"{tools}\"\nsettings = [{list}]\n",
        config.display()
    );
    scenario_as(dir, "scenario.toml", &body)
}

/// The setter's scenario: limits-setter-router with probe-tools, in a fresh directory named `name`.
fn setter_run(name: &str, mode: u32) -> (PathBuf, PathBuf) {
    let dir = scratch_in("tester-zr2q-a1-edges", name);
    let scenario = scenario_for(
        &dir,
        &root().join("config"),
        "limits-setter-router",
        "probe-tools",
        mode,
    );
    (dir, scenario)
}

struct Exit {
    status: ExitStatus,
    stderr: String,
}

fn spawn_capture(dir: &Path, args: Vec<String>) -> Exit {
    let stderr_path = dir.join("stderr.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(&args)
        .current_dir(root())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(fs::File::create(&stderr_path).unwrap()))
        .spawn()
        .unwrap();
    let end = Instant::now() + WITHIN;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            let stderr = fs::read_to_string(&stderr_path).unwrap_or_default();
            return Exit { status, stderr };
        }
        if Instant::now() > end {
            reap::kill_tree(&mut child);
            panic!("machsim-ctl did not exit within {WITHIN:?}: {args:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

// ---------------------------------------------------------------- events, status, `$#`

fn fields(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

fn rows<'a>(events: &'a [String], tag: &str) -> Vec<(u64, Vec<&'a str>)> {
    events
        .iter()
        .filter_map(|line| {
            let f = fields(line);
            (f.len() >= 2 && f[1] == tag).then(|| (f[0].parse().unwrap(), f[2..].to_vec()))
        })
        .collect()
}

fn tool_events(events: &[String]) -> Vec<(u64, u32)> {
    rows(events, "T")
        .into_iter()
        .map(|(tick, f)| (tick, f[0].parse().unwrap()))
        .collect()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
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

fn bracket(lines: &[String], key: &str) -> Option<Vec<f64>> {
    let prefix = format!("[{key}:");
    let line = lines.iter().find(|l| l.contains(&prefix))?;
    let rest = &line[line.find(&prefix)? + prefix.len()..];
    let body = &rest[..rest.find(']')?];
    let body = body.split(':').next()?;
    Some(body.split(',').map(|x| x.parse().unwrap()).collect())
}

/// A TCP change to tool `tool`: `ok`, the `Tool` state, 0xA3, `~`, the return to `Idle`.
fn change_to(s: &mut Sender, tool: u32) -> String {
    assert_eq!(s.command(&format!("T{tool} M6")).last().unwrap(), "ok");
    wait_status(s, "tool", |st| head(st) == "Tool");
    s.raw(&[0xA3]);
    s.raw(b"~");
    wait_status(s, "idle after the change", |st| head(st) == "Idle")
}

// ---------------------------------------------------------------- edges

/// The `T` of the tool already in the spindle does nothing: no `Tool` state, no probe, no `T` event.
#[test]
#[ignore = "needs the built grblHAL simulator (edge: T of the tool already in the spindle)"]
fn e01_the_tool_already_in_the_spindle_does_nothing() {
    let (dir, scenario) = setter_run("e01", 3);
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    home(&mut s);
    change_to(&mut s, 2);
    let offsets = s.command("$#");
    assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(head(&s.status()), "Idle", "the change started again");
    }
    let after: Vec<String> = s
        .command("$#")
        .into_iter()
        .filter(|l| l.starts_with('['))
        .collect();
    assert_eq!(
        after,
        offsets
            .iter()
            .filter(|l| l.starts_with('['))
            .cloned()
            .collect::<Vec<_>>(),
        "the offsets changed"
    );
    ctl.stop();
    let events = read_lines(&ctl.events);
    assert_eq!(tool_events(&events).len(), 1, "a second T event");
    assert!(
        rows(&events, "U").len() == 1,
        "a second touch-off model change"
    );
}

/// A tool number outside the table: the run neither hangs nor leaves the machine in `Tool`.
#[test]
#[ignore = "needs the built grblHAL simulator (edge: a tool number outside the table)"]
fn e02_a_tool_outside_the_table_ends_in_idle() {
    let (dir, scenario) = setter_run("e02", 3);
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    home(&mut s);
    let reply = s.command("T9 M6");
    let last = reply.last().unwrap().clone();
    if last == "ok" {
        wait_status(&mut s, "tool 9 waits or is idle", |st| {
            head(st) == "Tool" || head(st) == "Idle"
        });
        if head(&s.status()) == "Tool" {
            s.raw(&[0xA3]);
            s.raw(b"~");
        }
    }
    wait_status(&mut s, "idle", |st| {
        head(st) == "Idle" || head(st) == "Alarm"
    });
    ctl.stop();
    let events = read_lines(&ctl.events);
    eprintln!("e02 reply {last}, T events {:?}", tool_events(&events));
}

/// `M6` without a `T` word: the run neither hangs nor leaves the machine in `Tool`.
#[test]
#[ignore = "needs the built grblHAL simulator (edge: M6 without T)"]
fn e03_m6_without_a_tool_word_ends_in_idle() {
    let (dir, scenario) = setter_run("e03", 3);
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    home(&mut s);
    let reply = s.command("M6");
    let last = reply.last().unwrap().clone();
    if last == "ok" {
        let st = wait_status(&mut s, "tool or idle", |st| {
            head(st) == "Tool" || head(st) == "Idle"
        });
        if head(&st) == "Tool" {
            s.raw(&[0xA3]);
            s.raw(b"~");
            wait_status(&mut s, "idle", |st| head(st) == "Idle");
        }
    }
    ctl.stop();
    let events = read_lines(&ctl.events);
    eprintln!("e03 reply {last}, T events {:?}", tool_events(&events));
}

/// `$341=3` on a machine without a tool setter fails at load, naming the `$341` setting.
#[test]
fn e04_mode_3_without_a_tool_setter_fails_at_load() {
    let dir = scratch_in("tester-zr2q-a1-edges", "e04");
    let scenario = scenario_for(
        &dir,
        &root().join("config"),
        "limits-router",
        "probe-tools",
        3,
    );
    let body = fs::read_to_string(&scenario).unwrap();
    let line = body.lines().position(|l| l.contains("$341=")).unwrap() as u32 + 1;
    let col = body
        .lines()
        .nth(line as usize - 1)
        .unwrap()
        .find("$341")
        .unwrap() as u32
        + 1;
    let exit = spawn_capture(
        &dir,
        argv_owned(&[
            "run",
            "--events",
            &text(&dir.join("events.txt")),
            "--scenario",
            &text(&scenario),
            "--firmware",
            &text(&stand_in()),
            "--tcp",
            "0",
        ]),
    );
    assert!(!exit.status.success(), "limits-router with $341=3 loaded");
    assert!(exit.stderr.contains("tool_setter"), "{}", exit.stderr);
    let named = exit.stderr.contains(&format!("scenario.toml:{line}:{col}"))
        || exit
            .stderr
            .contains(&format!("scenario.toml:{line}:{}", col - 1));
    assert!(
        named,
        "not the $341 setting at {line}:{col}: {}",
        exit.stderr
    );
}

/// A feed hold during the touch-off: the change ends at the setter's return once the hold is released with `~`.
#[test]
#[ignore = "needs the built grblHAL simulator (edge: a feed hold during the touch-off)"]
fn e05_a_feed_hold_during_the_touch_off_is_released_by_cycle_start() {
    let (dir, scenario) = setter_run("e05", 3);
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    home(&mut s);
    assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
    wait_status(&mut s, "tool", |st| head(st) == "Tool");
    s.raw(&[0xA3]);
    s.raw(b"~");
    std::thread::sleep(Duration::from_millis(300));
    s.raw(b"!");
    std::thread::sleep(Duration::from_secs(2));
    let held = s.status();
    eprintln!("e05 status after the hold: {held}");
    s.raw(b"~");
    let released = s.status();
    eprintln!("e05 status after the release: {released}");
    wait_status(&mut s, "idle after the release", |st| head(st) == "Idle");
    let offsets = s.command("$#");
    let tlr = bracket(&offsets, "TLR").expect("no TLR after the held change");
    assert!(
        close(tlr[0], -57.5, MM),
        "TLR {tlr:?} after the held change"
    );
    ctl.stop();
    let events = read_lines(&ctl.events);
    assert_eq!(
        tool_events(&events).len(),
        1,
        "T events after the held change"
    );
}

/// Variant of e05: after the hold the sender sends 0xA3, then `~`, the resume a tool-change sender would use.
#[test]
#[ignore = "needs the built grblHAL simulator (edge: a feed hold during the touch-off, resumed with 0xA3 then ~ as a variant)"]
fn e05b_a_held_touch_off_resumes_with_0xa3_then_cycle_start() {
    let (dir, scenario) = setter_run("e05b", 3);
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    home(&mut s);
    assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
    wait_status(&mut s, "tool", |st| head(st) == "Tool");
    s.raw(&[0xA3]);
    s.raw(b"~");
    std::thread::sleep(Duration::from_millis(300));
    s.raw(b"!");
    let held = wait_status(&mut s, "hold", |st| head(st).starts_with("Hold"));
    eprintln!("e05b held at {held}");
    s.raw(&[0xA3]);
    s.raw(b"~");
    wait_status(&mut s, "idle after 0xA3 and ~", |st| head(st) == "Idle");
    let tlr = bracket(&s.command("$#"), "TLR").expect("no TLR after the held change");
    assert!(close(tlr[0], -57.5, MM), "TLR {tlr:?}");
    ctl.stop();
}

/// A reset during the touch-off and the next change after it: the reset ends the change (the tool stays T2), and after
/// `$X` (if the firmware alarmed) the next `T1 M6` touches off, with the tool length offset of T1 against T2.
#[test]
#[ignore = "needs the built grblHAL simulator (edge: a reset during the touch-off, then the next change)"]
fn e06_a_reset_during_the_touch_off_then_the_next_change_completes() {
    let (dir, scenario) = setter_run("e06", 3);
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    home(&mut s);
    change_to(&mut s, 2);
    assert_eq!(s.command("T1 M6").last().unwrap(), "ok");
    wait_status(&mut s, "tool", |st| head(st) == "Tool");
    s.raw(&[0xA3]);
    s.raw(b"~");
    std::thread::sleep(Duration::from_millis(150));
    s.raw(&[0x18]);
    let after = wait_status(&mut s, "after the reset", |st| {
        head(st) == "Idle" || head(st) == "Alarm"
    });
    if head(&after) == "Alarm" {
        assert_eq!(s.command("$X").last().unwrap(), "ok");
        wait_status(&mut s, "unlocked", |st| head(st) == "Idle");
    }
    // Observed on the built firmware: a reset leaves the machine unhomed (the next M6 is error:46), so it homes again first.
    home(&mut s);
    // Observed on the built firmware: a reset during the touch-off clears the tool length reference (`[TLR:` gone).
    // The spec's rule for the next change then applies: the first change sets the reference, a later one the offset.
    let mid = s.command("$#");
    let reference = bracket(&mid, "TLR").map(|v| v[0]);
    eprintln!("e06: after the reset the reference is {reference:?}; offsets {mid:?}");
    if let Some(tlr) = reference {
        assert!(close(tlr, -57.5, MM), "the reference changed: {tlr}");
    }
    // The next change: T1 touches off in full.
    change_to(&mut s, 1);
    let second = s.command("$#");
    let prb = bracket(&second, "PRB").expect("no PRB");
    assert!(
        close(prb[2], -50.0, MM),
        "T1's contact (gauge 40, pad top -90) is -50: {prb:?}"
    );
    let tlr_after = bracket(&second, "TLR").expect("no TLR after the next change")[0];
    match reference {
        Some(tlr) => {
            let tlo = bracket(&second, "TLO").expect("no TLO");
            assert!(
                close(tlo[2], prb[2] - tlr, 0.004),
                "TLO {tlo:?} is not PRB minus TLR"
            );
        }
        None => assert!(
            close(tlr_after, prb[2], MM),
            "the change after the reset set no reference: TLR {tlr_after}"
        ),
    }
    ctl.stop();
    let events = read_lines(&ctl.events);
    let t: Vec<u32> = tool_events(&events).into_iter().map(|(_, n)| n).collect();
    assert_eq!(t, vec![2, 1], "T events after the reset: {t:?}");
}

/// Two changes in a row, T2 then T1 then T2: the offset of T2 against itself is zero again.
#[test]
#[ignore = "needs the built grblHAL simulator (edge: two changes in a row, back to the first tool)"]
fn e07_two_changes_in_a_row_return_the_offset_to_zero() {
    let (dir, scenario) = setter_run("e07", 3);
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    home(&mut s);
    change_to(&mut s, 2);
    change_to(&mut s, 1);
    let one = s.command("$#");
    let tlo_one = bracket(&one, "TLO").expect("no TLO")[2];
    assert!(close(tlo_one, 7.5, 0.004), "TLO after T1: {tlo_one}");
    change_to(&mut s, 2);
    let two = s.command("$#");
    let tlo_two = bracket(&two, "TLO").expect("no TLO")[2];
    assert!(close(tlo_two, 0.0, 0.004), "TLO after T2 again: {tlo_two}");
    ctl.stop();
    let events = read_lines(&ctl.events);
    let t: Vec<u32> = tool_events(&events).into_iter().map(|(_, n)| n).collect();
    assert_eq!(t, vec![2, 1, 2], "T events: {t:?}");
    // Each change probed twice at the setter.
    let rising = rows(&events, "P")
        .into_iter()
        .filter(|(_, f)| f[0] == "1")
        .count();
    assert_eq!(rising, 6, "rising probe edges in three changes");
}

/// A program whose last line is a tool change: the built-in sender completes it (0xA3, `~`) and the run ends.
#[test]
#[ignore = "needs the built grblHAL simulator (edge: a program that ends in the Tool state)"]
fn e08_a_program_that_ends_in_the_tool_state_completes_the_change() {
    let (dir, scenario) = setter_run("e08", 3);
    let gcode = dir.join("ends-in-tool.nc");
    fs::write(&gcode, "$H\nT2 M6\n").unwrap();
    let events = dir.join("events.txt");
    let exit = spawn_capture(
        &dir,
        argv_owned(&[
            "run",
            "--events",
            &text(&events),
            "--scenario",
            &text(&scenario),
            "--gcode",
            &text(&gcode),
            "--dump",
            &text(&dir.join("dump.json")),
            "--exit-when-idle",
        ]),
    );
    assert!(exit.status.success(), "{}", exit.stderr);
    let lines = read_lines(&events);
    let t = tool_events(&lines);
    assert_eq!(
        t.iter().map(|(_, n)| *n).collect::<Vec<_>>(),
        vec![2],
        "T events: {t:?}"
    );
    let rising = rows(&lines, "P")
        .into_iter()
        .filter(|(_, f)| f[0] == "1")
        .count();
    assert_eq!(rising, 2, "rising probe edges");
    let dump = read_json(&dir.join("dump.json"));
    assert_eq!(dump["tool"], 2);
    assert_eq!(dump["firmware"]["status"]["state"], "Idle");
}

/// A scenario with `$341=3` and a later `--setup $341=0`: the last `$341` in force is 0, so no setup line. (A scenario
/// that sets `$341` twice is refused by the scenario reader: "every number once".)
#[test]
fn e09_the_last_341_wins_so_a_later_mode_0_sends_no_setup_line() {
    let (dir, scenario) = setter_run("e09", 3);
    let mut ctl = Ctl::start(&dir, &scenario, false, &["--tcp", "0", "--setup", "$341=0"]);
    let mut s = Sender::connect(ctl.tcp());
    assert_ne!(s.settings().len(), 0, "no settings reply");
    ctl.stop();
    let received = ctl.received();
    assert!(
        received.iter().all(|l| !l.starts_with("G10 L2 P9")),
        "a setup line after $341=0: {received:?}"
    );
}

/// The non-grblHAL controllers: a machine with a setter (and so its `touch_off_z`) is refused in one line (spec Out).
#[test]
fn e10_linuxcnc_with_a_touch_off_z_is_refused_in_one_line() {
    let dir = scratch_in("tester-zr2q-a1-edges", "e10");
    let events = dir.join("events.txt");
    let exit = spawn_capture(
        &dir,
        argv_owned(&[
            "run",
            "--events",
            &text(&events),
            "--controller",
            "linuxcnc",
            "--machine",
            "limits-setter-router",
            "--exit-when-idle",
        ]),
    );
    assert!(
        !exit.status.success(),
        "linuxcnc ran a machine with touch_off_z"
    );
    let lines: Vec<&str> = exit
        .stderr
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    assert_eq!(lines.len(), 1, "{}", exit.stderr);
    assert!(lines[0].contains("grblhal"), "{}", exit.stderr);
}

/// The stand-in without built firmware: the default run of mode 3 with the built-in sender ends with the touch-off
/// acknowledged. Runs on the stand-in only (no `firmware/` needed).
#[test]
fn e11_the_stand_in_run_of_mode_3_sends_the_ack_then_tilde_once() {
    let (dir, scenario) = setter_run("e11", 3);
    let events = dir.join("events.txt");
    let exit = spawn_capture(
        &dir,
        argv_owned(&[
            "run",
            "--events",
            &text(&events),
            "--scenario",
            &text(&scenario),
            "--gcode",
            &text(&root().join(DEMO_GCODE)),
            "--firmware",
            &text(&stand_in()),
            "--exit-when-idle",
        ]),
    );
    assert!(exit.status.success(), "{}", exit.stderr);
    let realtime = read_lines(&PathBuf::from(format!("{}.realtime", events.display())));
    assert_eq!(
        realtime.iter().filter(|l| *l == "0xA3").count(),
        1,
        "{realtime:?}"
    );
}
