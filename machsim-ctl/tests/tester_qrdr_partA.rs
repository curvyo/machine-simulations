//! Tester's black-box acceptance tests of spec qrdr Part A (criteria 1 to 3 and 5) for `machsim-ctl`. They start the binary
//! and read its event file and its dump. They need the built grblHAL Simulator with the tap patch, so they are `#[ignore]`
//! and named by criterion (`--run-ignored only`). Criterion 4 is in `machsim-core/tests/all/tester_qrdr_parse.rs`. Criterion 5's
//! readout ("12000 rpm cw") is in the app and is not covered here. Criterion 6 (CPU time against an unpatched build) is not
//! here: `machsim-firmware-io/tests/all/laser_qrdr.rs` `c06_the_patch_changes_no_motion` finds an unpatched build
//! (`firmware/grblhal-sim-unpatched`) and compares the blocks; its 5 percent CPU bound waits for a decision (adrs.md).
//! Written from the specification.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// One event line: its tick, its letter and the rest of the line.
#[derive(Debug, Clone)]
struct Ev {
    tick: u64,
    kind: String,
    fields: Vec<String>,
}

impl Ev {
    /// The line without its tick, for example `M 1 0 12000.000`.
    fn body(&self) -> String {
        let mut text = self.kind.clone();
        for field in &self.fields {
            text.push(' ');
            text.push_str(field);
        }
        text
    }
}

fn parse(text: &str) -> Vec<Ev> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut words = line.split_whitespace();
            let tick = words.next().unwrap().parse::<u64>().unwrap();
            let kind = words.next().unwrap().to_owned();
            Ev {
                tick,
                kind,
                fields: words.map(str::to_owned).collect(),
            }
        })
        .collect()
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures").join(name)
}

/// An empty directory below the target temporary directory, named for the test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tester-qrdr-a-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// What one `machsim-ctl run` left behind.
struct Ran {
    ok: bool,
    stderr: String,
    events: Vec<Ev>,
    dump: Value,
}

/// `machsim-ctl run` with the grblHAL Simulator on `program`, the machine `machine` from the shipped `config`, every
/// `setup` line, and as fast as possible (`--speed 0`). The event file and the end dump are read back.
fn run(dir: &Path, program: &Path, machine: &str, setup: &[&str]) -> Ran {
    let events = dir.join("events.txt");
    let dump = dir.join("dump.json");
    let mut command = Command::new("timeout");
    command
        .arg("900")
        .arg(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .arg("--events")
        .arg(&events)
        .arg("--gcode")
        .arg(program)
        .arg("--config")
        .arg(root().join("config"))
        .arg("--machine")
        .arg(machine)
        .args(["--speed", "0", "--exit-when-idle"])
        .arg("--dump")
        .arg(&dump);
    for line in setup {
        command.arg("--setup").arg(line);
    }
    let output = command.output().unwrap();
    let events_text = fs::read_to_string(&events).unwrap_or_default();
    let dump_value =
        fs::read_to_string(&dump).map_or(Value::Null, |text| serde_json::from_str(&text).unwrap());
    Ran {
        ok: output.status.success(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        events: parse(&events_text),
        dump: dump_value,
    }
}

fn program_file(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

fn has(events: &[Ev], body: &str) -> bool {
    events.iter().any(|e| e.body() == body)
}

/// The ticks of the step lines after `L <n>` (the program line's own steps), up to the next `L` line.
fn steps_of_line(events: &[Ev], n: u32) -> Vec<u64> {
    let start = events
        .iter()
        .position(|e| e.kind == "L" && e.fields[0] == n.to_string())
        .unwrap_or_else(|| panic!("no L {n} line in the event file"));
    events[start + 1..]
        .iter()
        .take_while(|e| e.kind != "L")
        .filter(|e| e.kind == "S")
        .map(|e| e.tick)
        .collect()
}

fn laser_mode_program() -> PathBuf {
    fixture("laser-mode.nc")
}

// ---- criterion 1 ---------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (criterion 1)"]
fn c01_m3_s12000_with_setup_30_24000_gives_m_1_0_12000_and_the_default_gives_1000() {
    let dir = scratch("c01-setup");
    let program = program_file(&dir, "p.nc", "G21 G90\nM3 S12000\nM5\n");
    let with_setup = run(&dir, &program, "hobby-router", &["$30=24000"]);
    assert!(with_setup.ok, "{}", with_setup.stderr);
    assert!(
        has(&with_setup.events, "M 1 0 12000.000"),
        "with $30=24000 the event file must have M 1 0 12000.000: {:?}",
        with_setup.events.iter().map(Ev::body).collect::<Vec<_>>()
    );

    let dir2 = scratch("c01-default");
    let program2 = program_file(&dir2, "p.nc", "G21 G90\nM3 S12000\nM5\n");
    let default = run(&dir2, &program2, "hobby-router", &[]);
    assert!(default.ok, "{}", default.stderr);
    assert!(
        has(&default.events, "M 1 0 1000.000"),
        "with the default $30 the event file must have M 1 0 1000.000 (and S 12000 must not get through)"
    );
    assert!(!has(&default.events, "M 1 0 12000.000"));
}

// ---- criterion 2 ---------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (criterion 2)"]
fn c02_laser_mode_program_gives_q_and_m_lines_at_the_stated_places() {
    let dir = scratch("c02");
    let run = run(&dir, &laser_mode_program(), "diode-laser-10w", &["$32=1"]);
    assert!(run.ok, "{}", run.stderr);
    let evs = &run.events;

    // G1 X1 (program line 3): Q 500.000 100 200 comes before its first step, 50 percent of 200.
    let x1 = steps_of_line(evs, 3);
    assert!(!x1.is_empty(), "G1 X1 must step");
    let q_500 = evs
        .iter()
        .find(|e| e.body() == "Q 500.000 100 200")
        .expect("Q 500.000 100 200 before G1 X1");
    assert!(
        q_500.tick < x1[0],
        "Q 500 at {} must precede the first step {}",
        q_500.tick,
        x1[0]
    );
    // M 1 0 250.000 follows the last step of G1 X1 (the S250 of line 4).
    let m_250 = evs
        .iter()
        .find(|e| e.body() == "M 1 0 250.000")
        .expect("M 1 0 250.000");
    assert!(
        m_250.tick > *x1.last().unwrap(),
        "M 250 must follow the last step of G1 X1"
    );

    // G0 X3 (line 6): a Q 0.000 comes before its first step.
    let x3 = steps_of_line(evs, 6);
    assert!(!x3.is_empty(), "G0 X3 must step");
    assert!(
        evs.iter()
            .any(|e| e.body() == "Q 0.000 0 200" && e.tick < x3[0] && e.tick > *x1.last().unwrap()),
        "a Q 0.000 must come between G1 X1 and the first step of G0 X3"
    );

    // M4 S800 (line 7) gives M 1 1 0.000.
    assert!(has(evs, "M 1 1 0.000"), "M4 S800 must give M 1 1 0.000");

    // G1 X4 (line 8): the Q values during its steps rise, stay above 0 and below 800.
    let x4 = steps_of_line(evs, 8);
    let x4_first = x4[0];
    let x4_last = *x4.last().unwrap();
    let qs4: Vec<f64> = evs
        .iter()
        .filter(|e| e.kind == "Q" && e.tick >= x4_first && e.tick <= x4_last)
        .map(|e| e.fields[0].parse::<f64>().unwrap())
        .collect();
    assert!(!qs4.is_empty(), "Q lines during G1 X4");
    assert!(
        qs4.iter().all(|&s| s > 0.0 && s < 800.0),
        "G1 X4 Q values: {qs4:?}"
    );
    assert!(
        qs4.last().unwrap() > qs4.first().unwrap(),
        "G1 X4 Q values must rise: {qs4:?}"
    );

    // G1 X5 S400 (line 9): every Q during its steps is below 400.000 and above 0.
    let x5 = steps_of_line(evs, 9);
    let qs5: Vec<f64> = evs
        .iter()
        .filter(|e| e.kind == "Q" && e.tick >= x5[0] && e.tick <= *x5.last().unwrap())
        .map(|e| e.fields[0].parse::<f64>().unwrap())
        .collect();
    assert!(!qs5.is_empty(), "Q lines during G1 X5");
    assert!(
        // The window ends with the Q 0.000 that stops the beam, so 0 is allowed; the spec says "below 400.000".
        qs5.iter().all(|&s| (0.0..400.0).contains(&s)),
        "G1 X5 Q values: {qs5:?}"
    );

    // A Q 0.000 follows the last step of G1 X5.
    let x5_last = *x5.last().unwrap();
    assert!(
        evs.iter()
            .any(|e| e.kind == "Q" && e.fields[0] == "0.000" && e.tick > x5_last),
        "a Q 0.000 must follow the last step of G1 X5"
    );

    // M5 gives M 0 0 0.000.
    assert!(has(evs, "M 0 0 0.000"));
}

// ---- criterion 3 ---------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (criterion 3)"]
fn c03_two_rebased_runs_of_the_laser_program_have_the_same_s_and_q_lines_with_ticks() {
    let mut rebased = Vec::new();
    for name in ["c03-a", "c03-b"] {
        let dir = scratch(name);
        let events = dir.join("events.txt");
        let rebased_path = dir.join("rebased.txt");
        let output = Command::new("timeout")
            .arg("900")
            .arg(env!("CARGO_BIN_EXE_machsim-ctl"))
            .arg("run")
            .arg("--events")
            .arg(&events)
            .arg("--rebased")
            .arg(&rebased_path)
            .arg("--gcode")
            .arg(laser_mode_program())
            .arg("--config")
            .arg(root().join("config"))
            .arg("--machine")
            .arg("diode-laser-10w")
            .args(["--setup", "$32=1", "--speed", "0", "--exit-when-idle"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = fs::read_to_string(&rebased_path).unwrap();
        let picked: Vec<String> = parse(&text)
            .into_iter()
            .filter(|e| e.kind == "S" || e.kind == "Q")
            .map(|e| format!("{} {}", e.tick, e.body()))
            .collect();
        rebased.push(picked);
    }
    assert_ne!(rebased[0].len(), 0);
    assert_eq!(
        rebased[0].len(),
        rebased[1].len(),
        "same number of S and Q lines"
    );
    assert!(
        rebased[0] == rebased[1],
        "the S and Q lines (ticks included) differ between the two runs"
    );
}

// ---- criterion 5 (dump part) -----------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (criterion 5, dump part)"]
fn c05_the_mill_dump_spindle_rpm_is_the_s_of_the_last_m_or_q_event_with_setup_30_24000() {
    let dir = scratch("c05");
    let r = run(
        &dir,
        &fixture("grblhal-3axis.nc"),
        "hobby-router",
        &["$30=24000"],
    );
    assert!(r.ok, "{}", r.stderr);
    let last_s: f64 = r
        .events
        .iter()
        .rfind(|e| e.kind == "M" || e.kind == "Q")
        .map(|e| e.fields[e.fields.len() - 1].parse::<f64>().unwrap())
        .expect("an M or Q event");
    let rpm = r.dump["spindle"]["rpm"].as_f64().expect("spindle.rpm");
    assert!(
        (rpm - last_s).abs() <= 0.0005,
        "spindle.rpm {rpm} must equal the last M/Q S {last_s}"
    );
    // The program runs M3 S12000 and later S8000: the 12000 rpm is in the event file.
    assert!(has(&r.events, "M 1 0 12000.000"), "{}", r.stderr);
}
