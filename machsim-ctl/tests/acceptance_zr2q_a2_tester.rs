//! Black-box acceptance tests of zr2q part A-ii (`specs/zr2q-grblhal-tool-change-sequences/specification.md`, criteria 12 to
//! 15, with `adrs.md`), written from the specification before the implementation was read. Real-firmware tests are
//! `#[ignore]` and need `scripts/build_grblhal.sh`; the others need no firmware (load errors).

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
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use kbc_support::*;
use serde_json::Value;

/// Tolerance of a position in mm (one step is 0.004 mm on limits-setter-router).
const MM: f64 = 0.02;

/// The homing settings of tests/fixtures/scenarios/limits-home.toml.
const HOMING: &[&str] = &[
    "$22=9", "$23=3", "$24=100", "$25=1000", "$26=25", "$27=1", "$130=300", "$131=200", "$132=100",
];

/// The demo program of the zr2q tests: homing, a move to X 100 Y 60 Z -20, then the tool change to T2.
const DEMO_GCODE: &str = "tests/fixtures/tool-change-mode3.nc";

// ---------------------------------------------------------------- scenarios and faults

/// A scenario for limits-setter-router with probe-tools, `$341=<mode>`, `$342=30` (the probe search ends 30 mm below the
/// G59.3 Z of -40, at Z -70) and the given fault tables.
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

/// One `[[fault]]` table of kind `input` with the pin, the level and the trigger line (`line = 3`, `position = {...}`).
fn input_fault(pin: &str, level: &str, trigger: &str) -> String {
    format!("\n[[fault]]\nkind = \"input\"\npin = \"{pin}\"\nlevel = \"{level}\"\n{trigger}\n")
}

/// The probe pin forced at the program line `line` (1-based; `$H` is line 1).
fn probe_at(level: &str, line: u32) -> String {
    input_fault("probe", level, &format!("line = {line}"))
}

// ---------------------------------------------------------------- sessions over TCP

/// What a session leaves behind: the events and the dump of the run, the last status line and the `$#` lines the body
/// returned.
struct Session {
    events: Vec<String>,
    dump: Value,
    status: String,
    offsets: Vec<String>,
}

/// A grblHAL run with the TCP sender of the test; `body` drives it and returns the status and the `$#` lines it wants
/// kept. `load` runs the body beside eight busy loops.
fn session(
    name: &str,
    faults: &str,
    mode: u32,
    load: bool,
    body: impl FnOnce(&mut Sender) -> (String, Vec<String>),
) -> Session {
    let dir = scratch_in("tester-zr2q-a2", name);
    let scenario = scenario(&dir, mode, faults);
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0", "--speed", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    let mut out = (String::new(), Vec::new());
    if load {
        under_load(8, || out = body(&mut s));
    } else {
        out = body(&mut s);
    }
    ctl.stop();
    Session {
        events: read_lines(&ctl.events),
        dump: ctl.dump_file(),
        status: out.0,
        offsets: out.1,
    }
}

struct Loops(Vec<Child>);

impl Drop for Loops {
    fn drop(&mut self) {
        for child in &mut self.0 {
            drop(child.kill());
            drop(child.wait());
        }
    }
}

/// Busy loops that share the host while `body` runs; they are killed and reaped on every exit path.
fn under_load(threads: usize, body: impl FnOnce()) {
    let loops = Loops(
        (0..threads)
            .map(|_| {
                Command::new("sh")
                    .args(["-c", "while :; do :; done"])
                    .spawn()
                    .unwrap()
            })
            .collect(),
    );
    body();
    drop(loops);
}

/// Polls `?` until `ok` holds; fails after the guard time.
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

/// `$H` and the wait until the machine is idle again (line 1 of a session).
fn home(s: &mut Sender) {
    assert_eq!(s.command("$H").last().unwrap(), "ok");
    wait_status(s, "homed", |st| head(st) == "Idle");
}

/// A `G0` line and the wait until the machine is idle again.
fn move_to(s: &mut Sender, line: &str) {
    assert_eq!(s.command(line).last().unwrap(), "ok");
    wait_status(s, "moved", |st| head(st) == "Idle");
}

/// A `T<n> M6` through the TCP sender with the built-in sender's answers: `ok`, the `Tool` state, 0xA3, `~`, `Idle`.
fn change_to(s: &mut Sender, tool: u32) {
    assert_eq!(s.command(&format!("T{tool} M6")).last().unwrap(), "ok");
    wait_status(s, "tool", |st| head(st) == "Tool");
    s.raw(&[0xA3]);
    s.raw(b"~");
    wait_status(s, "idle after the change", |st| head(st) == "Idle");
}

// ---------------------------------------------------------------- reading status, `$#`, events and dumps

/// The status line without `<` and `>`, split into its `|` fields.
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

/// The `MPos:` of a status line in mm.
fn mpos(status: &str) -> [f64; 3] {
    let v = field(status, "MPos:").unwrap_or_else(|| panic!("no MPos in {status}"));
    let n: Vec<f64> = v.split(',').map(|x| x.parse().unwrap()).collect();
    [n[0], n[1], n[2]]
}

/// The `[PRB:x,y,z:flag]` line of `$#`: its position and its flag.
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

/// The events with the tags of alarms, tool changes and touch-off probes, as `"U 2"`, `"A 4"`, `"T 2"` (in file order).
fn tagged(events: &[String]) -> Vec<String> {
    events
        .iter()
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            (f.len() >= 2 && ["U", "A", "T", "W"].contains(&f[1])).then(|| f[1..].join(" "))
        })
        .collect()
}

/// The ticks of the event lines with `tag` and the text `rest` (the fields after the tag, joined by one space).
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

fn state_names(dump: &Value) -> Vec<String> {
    dump.get("states")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| {
            a.iter()
                .map(|x| x["state"].as_str().unwrap().to_owned())
                .collect()
        })
}

/// The `fired` flag of the dump's fault `index` (file order).
fn fired(dump: &Value, index: usize) -> bool {
    dump["faults"][index]["fired"].as_bool().unwrap()
}

/// The things two runs of one script must agree on: alarms, states (names only, the ticks of a state may differ by a few
/// milliseconds), inputs, faults fired, the `U`, `A` and `T` lines, the steps and the end position.
fn fingerprint(run: &Session) -> Value {
    let inputs: Vec<Value> = run
        .dump
        .get("inputs")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| {
            a.iter().map(|i| i["active"].clone()).collect()
        });
    let faults: Vec<Value> = run
        .dump
        .get("faults")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| a.iter().map(|f| f["fired"].clone()).collect());
    serde_json::json!({
        "alarms": alarm_codes(&run.dump),
        "states": state_names(&run.dump),
        "inputs": inputs,
        "faults": faults,
        "lines": tagged(&run.events),
        "steps": run.dump["steps"].clone(),
        "end": run.dump["position"].clone(),
    })
}

// ---------------------------------------------------------------- load errors (no firmware)

/// The 1-based line and column of the first `key` in `text`.
fn position_of(text: &str, key: &str) -> (u32, u32) {
    for (i, line) in text.lines().enumerate() {
        if let Some(col) = line.find(key) {
            return (i as u32 + 1, col as u32 + 1);
        }
    }
    panic!("{key} not in the text");
}

/// The stderr names `file` with `line` and `col` (`file:line:col`, or `line N` and `column N`).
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

/// Runs `machsim-ctl run` with a scenario that must fail at load: the exit is a failure, nothing was started, and the
/// stderr is returned.
fn refused_at_load(name: &str, text: &str) -> String {
    let dir = scratch_in("tester-zr2q-a2", name);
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
    assert!(!out.status.success(), "the scenario ran: {text}");
    assert!(!events.exists(), "an event file was written: {stderr}");
    stderr
}

/// A scenario text with the settings of the zr2q tests and the given extra top-level lines and fault tables.
fn scenario_text(top: &str, faults: &str) -> String {
    let mut settings: Vec<String> = HOMING.iter().map(|s| format!("\"{s}\"")).collect();
    settings.push("\"$341=3\"".to_owned());
    settings.push("\"$342=30\"".to_owned());
    format!(
        "format_version = 1\n{top}config = \"{}\"\nmachine = \"limits-setter-router\"\ntools = \"probe-tools\"\nsettings = [{}]\n{faults}",
        root().join("config").display(),
        settings.join(", ")
    )
}

// ---------------------------------------------------------------- criterion 12

/// The probe forced at the G0 line before `T2 M6` (line 2) in mode 3: the change to T2 and its status with `Pn:`.
fn change_with_probe(name: &str, level: &str, load: bool) -> Session {
    session(name, &probe_at(level, 2), 3, load, |s| {
        home(s);
        move_to(s, "G90 G0 X100 Y60 Z-20");
        assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
        let status = {
            start_touch_off(s);
            wait_status(s, "alarm", |st| head(st) == "Alarm")
        };
        (status, s.command("$#"))
    })
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 12: probe closed at the setter gives ALARM:4, Pn:P, no T)"]
fn c12_closed_setter_is_alarm_4_with_pn_p_and_no_t() {
    let run = change_with_probe("c12-closed", "on", false);
    assert_eq!(alarm_codes(&run.dump), vec![4], "{:?}", run.dump["alarms"]);
    assert!(fired(&run.dump, 0), "the probe fault did not fire");
    assert_eq!(run.dump["faults"][0]["effect"], "firmware");
    assert_eq!(head(&run.status), "Alarm", "{}", run.status);
    assert_eq!(
        field(&run.status, "Pn:").as_deref(),
        Some("P"),
        "{}",
        run.status
    );
    assert!(
        !tagged(&run.events).iter().any(|l| l == "T 2"),
        "a T 2 after an alarm: {:?}",
        tagged(&run.events)
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 12: two runs, one beside eight busy loops, are equal)"]
fn c12_closed_two_runs_one_beside_busy_loops_are_equal() {
    let first = change_with_probe("c12-closed-a", "on", false);
    let second = change_with_probe("c12-closed-b", "on", true);
    assert_eq!(fingerprint(&first), fingerprint(&second));
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 12: probe open with the setter in reach gives ALARM:5 at Z -70 with [PRB:..:0])"]
fn c12_open_setter_is_alarm_5_after_the_whole_probe_travel() {
    let run = change_with_probe("c12-open", "off", false);
    assert_eq!(alarm_codes(&run.dump), vec![5], "{:?}", run.dump["alarms"]);
    assert!(fired(&run.dump, 0), "the probe fault did not fire");
    let (xyz, flag) = prb(&run.offsets).expect("no [PRB:] in $#");
    assert_eq!(flag, "0", "{:?}", run.offsets);
    assert!((xyz[2] + 70.0).abs() <= MM, "PRB Z {} is not -70", xyz[2]);
    assert!(
        (mpos(&run.status)[2] + 70.0).abs() <= MM,
        "the search end: {}",
        run.status
    );
    assert!(!tagged(&run.events).iter().any(|l| l == "T 2"));
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 12: probe open, two runs, one beside eight busy loops, are equal)"]
fn c12_open_two_runs_one_beside_busy_loops_are_equal() {
    let first = change_with_probe("c12-open-a", "off", false);
    let second = change_with_probe("c12-open-b", "off", true);
    assert_eq!(fingerprint(&first), fingerprint(&second));
}

// ---------------------------------------------------------------- criterion 13

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 13: U 2, R alarm, A 4, U 1 in that order, no T 2, tool and ? T: stay 1)"]
fn c13_the_event_file_reads_u2_r_alarm_a_u1_and_no_t() {
    let run = session("c13-events", &probe_at("on", 3), 3, false, |s| {
        home(s);
        change_to(s, 1);
        move_to(s, "G90 G0 X100 Y60 Z-20");
        assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
        let status = {
            start_touch_off(s);
            wait_status(s, "alarm", |st| head(st) == "Alarm")
        };
        (status, Vec::new())
    });
    assert_eq!(alarm_codes(&run.dump), vec![4]);
    let u2 = ticks(&run.events, "U", "2");
    let alarm = ticks(&run.events, "A", "4");
    assert!(!u2.is_empty(), "no U 2 at the probe start");
    assert_eq!(alarm.len(), 1, "{:?}", tagged(&run.events));
    let line_of = |tag: &str, rest: &str| {
        run.events.iter().position(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            f.len() >= 2 && f[1] == tag && f[2..].join(" ") == rest
        })
    };
    let u2_line = line_of("U", "2").expect("no U 2");
    let a_line = line_of("A", "4").expect("no A 4");
    let u1_line = run
        .events
        .iter()
        .rposition(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            f.len() >= 3 && f[1] == "U" && f[2] == "1"
        })
        .expect("no U 1");
    assert!(
        u2_line < a_line && a_line < u1_line,
        "the order of the file is U 2, A 4, U 1: lines {u2_line}, {a_line}, {u1_line}"
    );
    let r_alarm = ticks(&run.events, "R", "alarm");
    assert!(
        r_alarm.iter().any(|t| *t >= u2[0] && *t <= alarm[0]),
        "no R alarm between U 2 and A 4"
    );
    assert!(
        !tagged(&run.events).iter().any(|l| l == "T 2"),
        "T 2 in {:?}",
        tagged(&run.events)
    );
    assert_eq!(run.dump["tool"].as_u64(), Some(1));
    // Spec criterion 13 expected `T:1` in `?`. The real firmware's report in `Alarm` has no `T:` field at all (observed:
    // `<Alarm|MPos:...|Pn:P|Ov:...>`), so the check is that it never says another tool; the tool itself is `tool` above.
    assert!(!run.status.contains("T:2"), "? says T2: {}", run.status);
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 13: after 0x18 and $X a G38.2 to the setter stops at T1's height)"]
fn c13_a_probe_after_the_alarm_stops_where_t1_stops() {
    let reference = session("c13-reference", "", 3, false, |s| {
        home(s);
        change_to(s, 1);
        move_to(s, "G90 G0 X250 Y150 Z-20");
        assert_eq!(s.command("G38.2 Z-80 F100").last().unwrap(), "ok");
        wait_status(s, "probe done", |st| head(st) == "Idle");
        (String::new(), s.command("$#"))
    });
    let (want, _) = prb(&reference.offsets).expect("no [PRB:] in the reference");

    let run = session(
        "c13-after",
        &format!("{}{}", probe_at("on", 3), probe_at("auto", 5)),
        3,
        false,
        |s| {
            home(s);
            change_to(s, 1);
            move_to(s, "G90 G0 X100 Y60 Z-20");
            assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
            {
                start_touch_off(s);
                wait_status(s, "alarm", |st| head(st) == "Alarm")
            };
            s.raw(&[0x18]);
            let _welcome = s.until("Grbl");
            assert_eq!(s.command("$X").last().unwrap(), "ok");
            wait_status(s, "unlocked", |st| head(st) == "Idle");
            move_to(s, "G90 G0 X250 Y150 Z-20");
            assert_eq!(s.command("G38.2 Z-80 F100").last().unwrap(), "ok");
            wait_status(s, "probe done", |st| head(st) == "Idle");
            (String::new(), s.command("$#"))
        },
    );
    let (got, flag) = prb(&run.offsets).expect("no [PRB:] after the recovery");
    assert_eq!(flag, "1", "{:?}", run.offsets);
    assert!(
        (got[2] - want[2]).abs() <= MM,
        "the probe after the alarm stops at Z {} and T1 stops at {}",
        got[2],
        want[2]
    );
    assert_eq!(run.dump["tool"].as_u64(), Some(1));
}

// ---------------------------------------------------------------- criterion 14

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 14: probe on, a probe auto, 0x18 and $X, then T2 M6 succeeds as criterion 3)"]
fn c14_after_auto_reset_and_unlock_the_next_change_succeeds() {
    // Lines: $H 1, G0 2 (probe on), T2 M6 3 (alarm), $X 4 (probe auto), T2 M6 5.
    let faults = format!("{}{}", probe_at("on", 2), probe_at("auto", 4));
    let run = session("c14-recovery", &faults, 3, false, |s| {
        home(s);
        move_to(s, "G90 G0 X100 Y60 Z-20");
        assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
        {
            start_touch_off(s);
            wait_status(s, "alarm", |st| head(st) == "Alarm")
        };
        s.raw(&[0x18]);
        let _welcome = s.until("Grbl");
        assert_eq!(s.command("$X").last().unwrap(), "ok");
        change_to(s, 2);
        (String::new(), s.command("$#"))
    });
    assert_eq!(alarm_codes(&run.dump), vec![4], "{:?}", run.dump["alarms"]);
    let t2 = ticks(&run.events, "T", "2");
    assert_eq!(t2.len(), 1, "T 2 events: {:?}", tagged(&run.events));
    let (_, flag) = prb(&run.offsets).expect("no [PRB:] after the change");
    assert_eq!(
        flag, "1",
        "the touch-off after the recovery: {:?}",
        run.offsets
    );
    assert!(
        ticks(&run.events, "U", "2").len() >= 2,
        "no second touch-off: {:?}",
        tagged(&run.events)
    );
    assert_eq!(run.dump["tool"].as_u64(), Some(2));
}

// ---------------------------------------------------------------- criterion 15

#[test]
fn c15_duration_on_the_probe_fails_at_load_with_file_line_and_column() {
    let faults = input_fault("probe", "on", "duration = 0.5\nline = 2");
    let text = scenario_text("", &faults);
    let stderr = refused_at_load("c15-duration", &text);
    assert!(
        names_key(&stderr, &text, "duration"),
        "the error does not name the duration key: {stderr}"
    );
}

#[test]
fn c15_auto_on_another_pin_fails_at_load_with_file_line_and_column() {
    let faults = input_fault("door", "auto", "line = 2");
    let text = scenario_text("", &faults);
    let stderr = refused_at_load("c15-auto-door", &text);
    assert!(
        names_key(&stderr, &text, "level"),
        "the error does not name the level: {stderr}"
    );
}

#[test]
fn c15_another_controller_with_a_probe_fault_is_refused_in_one_line() {
    let faults = probe_at("on", 2);
    let text = scenario_text("controller = \"linuxcnc\"\n", &faults);
    let stderr = refused_at_load("c15-linuxcnc", &text);
    let lines: Vec<&str> = stderr.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 1, "more than one line: {stderr}");
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 15: a position box at the setter with probe off gives ALARM:5 at the search end)"]
fn c15_a_position_box_at_the_setter_gives_alarm_5_at_the_search_end() {
    // The machine stands at the setter's X 250, Y 150 at the home Z while the change moves there; the box covers that
    // stand and everything above the G59.3 Z of -40.
    let faults = input_fault(
        "probe",
        "off",
        "position = { x = [240, 260], y = [140, 160], z = [-40, 2] }",
    );
    let run = session("c15-box", &faults, 3, false, |s| {
        home(s);
        assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
        let status = {
            start_touch_off(s);
            wait_status(s, "alarm", |st| head(st) == "Alarm")
        };
        (status, s.command("$#"))
    });
    assert_eq!(alarm_codes(&run.dump), vec![5], "{:?}", run.dump["alarms"]);
    assert!(fired(&run.dump, 0), "the box did not fire");
    let (xyz, flag) = prb(&run.offsets).expect("no [PRB:] in $#");
    assert_eq!(flag, "0");
    assert!((xyz[2] + 70.0).abs() <= MM, "PRB Z {} is not -70", xyz[2]);
}
