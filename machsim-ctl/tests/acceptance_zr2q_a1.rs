//! Acceptance tests of spec zr2q part A-i (`specs/zr2q-grblhal-tool-change-sequences`, criteria 1 to 11): the real grblHAL's
//! tool change with automatic touch-off (`$341=3`). The tests that need the built simulator are `#[ignore]`d (nightly); the
//! others run on the stand-in and on the recorded run `tests/fixtures/tool-change-mode3.*` (README there). Expected values
//! are the spec's, written by hand.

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
use std::time::{Duration, Instant};

use kbc_support::*;
use machsim_core::config::{parse_machine, parse_tools, probes_of};
use machsim_core::probe::{ContactModel, transitions};
use machsim_core::{ClockRate, FirmwareEvent, parse_events};
use serde_json::Value;

/// The scenario of the demo: the limits setter router with grblHAL's mode 3.
fn scenario() -> PathBuf {
    root().join("tests/fixtures/scenarios/tool-change-mode3.toml")
}

fn program() -> PathBuf {
    root().join("tests/fixtures/tool-change-mode3.nc")
}

fn stand_in_run(name: &str, extra: &[&str]) -> (std::process::Output, PathBuf) {
    let dir = scratch_in("zr2q-a1", name);
    let events = dir.join("events.txt");
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--events", events.to_str().unwrap()])
        .args(["--firmware", stand_in().to_str().unwrap()])
        .args(["--speed", "0", "--gcode", program().to_str().unwrap()])
        .args(extra)
        .current_dir(root())
        .output()
        .unwrap();
    (output, events)
}

/// The firmware's own tool-change acknowledgement (`CMD_TOOL_ACK`, `grbl.h:157`).
const TOOL_ACK: u8 = 0xA3;
/// Steps per mm of the limits setter router; its power-on position (X 150, Y 100, Z -50).
const PER_MM: f64 = 250.0;
const START: [f64; 3] = [150.0, 100.0, -50.0];
/// One step in mm.
const STEP: f64 = 1.0 / PER_MM;

fn fields(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

fn tag(line: &str) -> &str {
    fields(line).get(1).copied().unwrap_or("")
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

/// Polls `?` until the state word is `state` (`Tool`, `Idle`) and returns that status.
fn wait_state(sender: &mut Sender, state: &str) -> String {
    let end = Instant::now() + WITHIN;
    loop {
        let status = sender.status();
        if status.starts_with(&format!("<{state}")) {
            return status;
        }
        assert!(Instant::now() < end, "no {state}: last status {status}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The position an `MPos:` field of a status line says.
fn mpos(status: &str) -> [f64; 3] {
    let field = status
        .split('|')
        .find_map(|part| part.strip_prefix("MPos:"))
        .unwrap();
    let numbers: Vec<f64> = field.split(',').map(|n| n.parse().unwrap()).collect();
    [numbers[0], numbers[1], numbers[2]]
}

fn assert_ok(reply: &[String], what: &str) {
    assert_eq!(
        reply.last().map(String::as_str),
        Some("ok"),
        "{what}: {reply:?}"
    );
}

/// One run on the built simulator with a TCP sender.
struct Session {
    ctl: Ctl,
    sender: Sender,
    rebased: PathBuf,
}

impl Session {
    fn start(name: &str, scenario: &Path, speed: &str, extra: &[&str]) -> Session {
        Session::start_with_env(name, scenario, speed, extra, &[])
    }

    fn start_with_env(
        name: &str,
        scenario: &Path,
        speed: &str,
        extra: &[&str],
        env: &[(&str, &str)],
    ) -> Session {
        let dir = scratch_in("zr2q-a1", name);
        let rebased = dir.join("rebased.txt");
        let mut args = vec![
            "--tcp",
            "0",
            "--speed",
            speed,
            "--rebased",
            rebased.to_str().unwrap(),
        ];
        args.extend(extra);
        let ctl = Ctl::start_with_env(&dir, scenario, true, &args, env);
        let sender = Sender::connect(ctl.tcp());
        Session {
            ctl,
            sender,
            rebased,
        }
    }

    fn line(&mut self, line: &str) {
        let reply = self.sender.command(line);
        assert_ok(&reply, line);
    }

    /// `$H`, then a move to X 100, Y 60, Z -20.
    fn homed_and_placed(&mut self) {
        self.line("$H");
        self.line("G90 G0 X100 Y60 Z-20");
    }

    /// A `T<n> M6` line and the wait for the firmware's `Tool` state; returns the status that says it.
    fn until_tool(&mut self, change: &str) -> String {
        self.line(change);
        wait_state(&mut self.sender, "Tool")
    }

    /// The end of a tool change the way the built-in senders do it for `$341=3`.
    fn touch_off(&mut self) {
        self.sender.raw(&[TOOL_ACK]);
        self.sender.raw(b"~");
        wait_state(&mut self.sender, "Idle");
    }

    /// The `$#` lines.
    fn offsets(&mut self) -> Vec<String> {
        let reply = self.sender.command("$#");
        assert_ok(&reply, "$#");
        reply
    }

    /// Ends the run; the rebased and raw events are read after it.
    fn finish(mut self) -> Finished {
        let dump = self.ctl.dump_now();
        self.sender.raw(&[0x06]);
        self.ctl.stop();
        Finished {
            rebased: read_lines(&self.rebased),
            raw: read_lines(&self.ctl.events),
            dump,
        }
    }
}

struct Finished {
    rebased: Vec<String>,
    raw: Vec<String>,
    dump: Value,
}

/// The event lines with the machine position (mm) after every step before them.
fn with_positions(events: &[String]) -> Vec<(&str, [f64; 3])> {
    let mut steps = [0_i64; 3];
    let mut out = Vec::new();
    for line in events {
        if tag(line) == "S" {
            let f = fields(line);
            let (mask, dir): (u32, u32) = (f[2].parse().unwrap(), f[3].parse().unwrap());
            for (axis, at) in steps.iter_mut().enumerate() {
                if mask >> axis & 1 == 1 {
                    *at += if dir >> axis & 1 == 1 { -1 } else { 1 };
                }
            }
        }
        let position = [0, 1, 2].map(|axis| START[axis] + steps[axis] as f64 / PER_MM);
        out.push((line.as_str(), position));
    }
    out
}

fn near(got: [f64; 3], want: [f64; 3]) {
    for axis in 0..3 {
        assert!(
            (got[axis] - want[axis]).abs() <= STEP + 1e-9,
            "{got:?} vs {want:?}"
        );
    }
}

fn offset_numbers(lines: &[String], key: &str) -> Vec<f64> {
    let line = lines
        .iter()
        .find(|line| line.starts_with(&format!("[{key}:")))
        .unwrap_or_else(|| panic!("no [{key}: in {lines:?}"));
    let inner = line.trim_start_matches('[').trim_end_matches(']');
    let values = inner.split_once(':').unwrap().1;
    values
        .split(':')
        .next()
        .unwrap()
        .split(',')
        .map(|n| n.parse().unwrap())
        .collect()
}

// ------------------------------------------------------------------------------------------------------------------
// Criterion 1: the determinism measurement (the first task of the spec).
// ------------------------------------------------------------------------------------------------------------------

/// The lines criterion 1 compares: the `P`, `R`, `U` and `T` lines with their rebased ticks, the number of steps and the
/// position after the last step (steps per axis).
fn comparable(events: &[String]) -> (Vec<String>, usize, [i64; 3]) {
    let mut lines = Vec::new();
    let (mut steps, mut position) = (0, [0_i64; 3]);
    for line in events {
        match tag(line) {
            "P" | "R" | "U" | "T" => lines.push(line.clone()),
            "S" => {
                let f = fields(line);
                let (mask, dir): (u32, u32) = (f[2].parse().unwrap(), f[3].parse().unwrap());
                steps += 1;
                for (axis, at) in position.iter_mut().enumerate() {
                    if mask >> axis & 1 == 1 {
                        *at += if dir >> axis & 1 == 1 { -1 } else { 1 };
                    }
                }
            }
            _ => {}
        }
    }
    (lines, steps, position)
}

fn change_run(name: &str, speed: &str) -> Finished {
    change_run_with_env(name, speed, &[])
}

fn change_run_with_env(name: &str, speed: &str, env: &[(&str, &str)]) -> Finished {
    let mut session = Session::start_with_env(name, &scenario(), speed, &[], env);
    session.homed_and_placed();
    session.until_tool("T2 M6");
    session.touch_off();
    session.finish()
}

#[test]
#[ignore = "criterion 1: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c01_two_runs_of_a_mode_3_touch_off_one_under_load_have_the_same_ticks() {
    let quiet = change_run("c01-quiet", "0");
    let mut loaded = None;
    under_load(8, || loaded = Some(change_run("c01-load", "0")));
    let (a, b) = (
        comparable(&quiet.rebased),
        comparable(&loaded.unwrap().rebased),
    );
    assert!(a.0.iter().any(|line| tag(line) == "U"), "{:?}", a.0);
    assert_eq!(a.0.iter().filter(|line| tag(line) == "P").count(), 4);
    assert_eq!(a, b);
}

/// Issue 126: the probe contact is taken by the firmware's main loop. On a controller it has refilled the segment buffer by then;
/// the simulator's grbl thread, held back for a moment (`MACHSIM_TAP_GRBL_PAUSE_US`, a test hook that makes the rare order regular),
/// took the cancel first, so the full-speed segments already prepared ran on and the tool stopped 98 steps late.
#[test]
#[ignore = "issue 126: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c01b_a_grbl_thread_held_back_at_the_contact_does_not_change_the_touch_off() {
    let quiet = comparable(&change_run("c01b-quiet", "0").rebased);
    assert_eq!(quiet.0.iter().filter(|line| tag(line) == "P").count(), 4);
    for round in 0..3 {
        let held = change_run_with_env(
            &format!("c01b-held-{round}"),
            "0",
            &[("MACHSIM_TAP_GRBL_PAUSE_US", "400")],
        );
        assert_eq!(comparable(&held.rebased), quiet, "round {round}");
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Criterion 2 to 5.
// ------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "criterion 2: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c02_an_unhomed_machine_refuses_the_tool_change_and_nothing_moves() {
    let mut session = Session::start("c02", &scenario(), "0", &[]);
    let reply = session.sender.command("T2 M6");
    assert_eq!(
        reply.last().map(String::as_str),
        Some("error:46"),
        "{reply:?}"
    );
    let status = session.sender.status();
    assert!(status.starts_with("<Idle"), "{status}");
    // Before homing the firmware's machine position is 0, 0, 0 wherever the machine stands.
    near(mpos(&status), [0.0, 0.0, 0.0]);
    let done = session.finish();
    assert!(
        done.raw.iter().all(|line| tag(line) != "S"),
        "a step was made"
    );
    assert!(
        done.raw.iter().all(|line| tag(line) != "T"),
        "a tool change was made"
    );
}

/// The machine mm of the stops of criterion 3: the first `U`, each `P`, and the `T`.
#[test]
#[ignore = "criterion 3: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c03_the_firmware_runs_its_own_touch_off_and_returns() {
    let mut session = Session::start("c03", &scenario(), "0", &[]);
    session.homed_and_placed();
    let status = session.until_tool("T2 M6");
    // `Tool` with Z at its home and X, Y where they were.
    near(mpos(&status), [100.0, 60.0, 0.0]);
    session.touch_off();
    let offsets = session.offsets();
    let done = session.finish();

    // `$#`: the setter's X and Y, the probe Z (the setter's top plus T2's gauge length), the reference and no offset yet.
    assert!(
        offsets
            .iter()
            .any(|line| line == "[PRB:250.000,150.000,-57.500:1]"),
        "{offsets:?}"
    );
    assert_eq!(offset_numbers(&offsets, "TLR"), [-57.5]);
    assert_eq!(offset_numbers(&offsets, "TLO"), [0.0, 0.0, 0.0]);
    assert_eq!(offset_numbers(&offsets, "G59.3"), [250.0, 150.0, -40.0]);

    // `states`: `tool` from the change through the return, then `idle`.
    let state_names: Vec<&str> = done.dump["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["state"].as_str().unwrap())
        .collect();
    assert_eq!(
        state_names,
        ["home", "idle", "tool", "idle"],
        "{}",
        done.dump["states"]
    );
    assert_eq!(done.dump["tool"], 2);
    assert_eq!(done.dump["alarms"], serde_json::json!([]));

    let placed = with_positions(&done.rebased);
    // One `T`, after the return; none before.
    let ts: Vec<usize> = placed
        .iter()
        .enumerate()
        .filter(|(_, (line, _))| tag(line) == "T")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(ts.len(), 1);
    near(placed[ts[0]].1, [100.0, 60.0, -20.0]);
    assert!(
        placed[ts[0]..].iter().all(|(line, _)| tag(line) != "S"),
        "a step after the T"
    );
    // The stops: the first `U` at the G59.3 position, the contacts at T2's height.
    let u = placed.iter().find(|(line, _)| tag(line) == "U").unwrap();
    near(u.1, [250.0, 150.0, -40.0]);
    let probes: Vec<&(&str, [f64; 3])> =
        placed.iter().filter(|(line, _)| tag(line) == "P").collect();
    assert_eq!(probes.len(), 4);
    for contact in [probes[0], probes[2]] {
        assert!(contact.0.ends_with("P 1"));
        assert!(
            (contact.1[2] - -57.5).abs() <= 8.0 * STEP,
            "{:?}",
            contact.1
        );
    }
    // Z at the retract height before the first XY move of the touch-off, and again before XY moves back.
    let after_tool = placed
        .iter()
        .position(|(line, _)| line.ends_with("R tool"))
        .unwrap();
    let mut xy_moves = Vec::new();
    let mut last = placed[after_tool].1;
    for (line, at) in &placed[after_tool..] {
        if tag(line) == "S" && ((at[0] - last[0]).abs() > 1e-9 || (at[1] - last[1]).abs() > 1e-9) {
            xy_moves.push(at[2]);
        }
        last = *at;
    }
    assert_ne!(xy_moves.len(), 0);
    assert!(
        xy_moves.iter().all(|z| z.abs() <= STEP),
        "XY moved with Z not at its home: {:?}",
        xy_moves.iter().find(|z| z.abs() > STEP)
    );
}

fn tools_with(dir: &Path, t1_gauge: &str) -> PathBuf {
    let config = dir.join("config");
    let status = Command::new("cp")
        .args([
            "-r",
            root().join("config").to_str().unwrap(),
            config.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let tools = config.join("tools/probe-tools.toml");
    let text = fs::read_to_string(&tools).unwrap();
    fs::write(
        &tools,
        text.replace("gauge_length = 40", &format!("gauge_length = {t1_gauge}")),
    )
    .unwrap();
    let machine = config.join("machines/limits-setter-router.toml");
    let text = fs::read_to_string(&machine).unwrap();
    fs::write(
        &machine,
        text.replace("touch_off_z = -40", "touch_off_z = -10"),
    )
    .unwrap();
    scenario_as(
        dir,
        "scenario.toml",
        &format!(
            "format_version = 1\nconfig = \"{}\"\nmachine = \"limits-setter-router\"\ntools = \"probe-tools\"\nsettings = [\"$22=9\", \"$23=3\", \"$24=100\", \"$25=1000\", \"$26=25\", \"$27=1\", \"$130=300\", \"$131=200\", \"$132=100\", \"$341=3\", \"$342=60\"]\n",
            config.display()
        ),
    )
}

#[test]
#[ignore = "criterion 4: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c04_a_second_tool_change_sets_the_tool_length_offset_to_the_difference() {
    // T1 40 mm longer than T2 (32.5): the library says 72.5, and the setter's touch-off position lies above its contact.
    let dir = scratch_in("zr2q-a1", "c04-files");
    let own = tools_with(&dir, "72.5");
    let mut session = Session::start("c04", &own, "0", &[]);
    session.homed_and_placed();
    session.until_tool("T2 M6");
    session.touch_off();
    session.until_tool("T1 M6");
    session.touch_off();
    let offsets = session.offsets();
    session.finish();
    let probe = offset_numbers(&offsets, "PRB");
    assert!((probe[2] - -17.5).abs() <= STEP, "{probe:?}");
    let tlo = offset_numbers(&offsets, "TLO");
    assert!((tlo[2] - 40.0).abs() <= STEP, "{tlo:?}");
    assert_eq!(offset_numbers(&offsets, "TLR"), [-57.5]);
}

#[test]
#[ignore = "criterion 5: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c05_the_probe_model_measures_with_the_tool_changed_to_and_the_core_agrees() {
    let done = change_run("c05", "0");
    let events: Vec<&String> = done.raw.iter().collect();
    let first_p = events.iter().position(|line| tag(line) == "P").unwrap();
    let u = events.iter().position(|line| tag(line) == "U").unwrap();
    assert!(
        u < first_p,
        "U 2 at the first probe start, before its first P"
    );
    assert!(events[u].ends_with(" U 2"), "{}", events[u]);
    assert_eq!(events.iter().filter(|line| tag(line) == "U").count(), 1);

    // The core's probe transitions equal the tap's `P` lines (n030 criterion 13 with `U`).
    let read = |path: &str| fs::read_to_string(root().join(path)).unwrap();
    let machine = parse_machine(
        "limits-setter-router",
        &read("config/machines/limits-setter-router.toml"),
    )
    .unwrap();
    let tools = parse_tools("probe-tools", &read("config/tools/probe-tools.toml"))
        .unwrap()
        .tools;
    let (probes, _) = probes_of("limits-setter-router", &machine, None);
    let model = ContactModel::new(&machine.machine, probes, &tools).unwrap();
    let text = done.raw.join("\n") + "\n";
    let parsed = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap();
    let computed: Vec<(usize, bool)> = transitions(&model.rules(), &machine.machine, &parsed)
        .unwrap()
        .iter()
        .map(|t| {
            (
                parsed[..t.index]
                    .iter()
                    .filter(|e| !matches!(e, FirmwareEvent::Probe { .. }))
                    .count(),
                t.triggered,
            )
        })
        .collect();
    let mut others = 0_usize;
    let mut recorded = Vec::new();
    for event in &parsed {
        match event {
            FirmwareEvent::Probe { triggered, .. } => recorded.push((others - 1, *triggered)),
            _ => others += 1,
        }
    }
    assert_eq!(recorded.len(), 4);
    assert_eq!(computed, recorded);
}

// ------------------------------------------------------------------------------------------------------------------
// Criterion 6 and 7: the setup line and the bytes of the built-in sender (the stand-in; the real firmware's part is above).
// ------------------------------------------------------------------------------------------------------------------

/// The lines the stand-in received, and what it got as realtime commands (`~`, and 0xA3 as its own line).
fn received_and_realtime(events: &Path) -> (Vec<String>, Vec<String>) {
    let realtime = PathBuf::from(format!("{}.realtime", events.display()));
    (read_lines(&received_path(events)), read_lines(&realtime))
}

#[test]
fn c06_c07_mode_3_sends_g59_3_after_the_settings_and_0xa3_before_the_tilde() {
    let (output, events) = stand_in_run("c07-mode3", &["--scenario", scenario().to_str().unwrap()]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (received, realtime) = received_and_realtime(&events);
    let at = |text: &str| received.iter().position(|line| line == text).unwrap();
    assert!(at("$341=3") < at("G10 L2 P9 X250.000 Y150.000 Z-40.000"));
    assert!(at("G10 L2 P9 X250.000 Y150.000 Z-40.000") < at("N4 G90 G0 X100 Y60 Z-20"));
    assert_eq!(realtime, ["0xA3", "~"], "{realtime:?}");
}

#[test]
fn c06_c07_other_modes_get_no_g10_line_and_the_tilde_alone() {
    for mode in ["$341=0", "$341=4"] {
        let (output, events) = stand_in_run(
            &format!("c07-{}", &mode[1..]),
            &["--scenario", scenario().to_str().unwrap(), "--setup", mode],
        );
        assert!(
            output.status.success(),
            "{mode}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let (received, realtime) = received_and_realtime(&events);
        assert!(
            received.iter().all(|line| !line.starts_with("G10 L2 P9")),
            "{mode}: {received:?}"
        );
        assert_eq!(realtime, ["~"], "{mode}");
    }
}

#[test]
fn c07_a_program_with_the_manual_touch_off_modes_is_refused_and_nothing_starts() {
    for mode in ["$341=1", "$341=2"] {
        let (output, events) = stand_in_run(
            &format!("c07-refused-{}", &mode[1..]),
            &["--scenario", scenario().to_str().unwrap(), "--setup", mode],
        );
        assert!(!output.status.success(), "{mode}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(stderr.trim().lines().count(), 1, "{stderr}");
        assert!(stderr.contains(mode) && stderr.contains("$TPW"), "{stderr}");
        assert!(!events.exists(), "{mode}: the firmware was started");
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Criterion 6, 10 and 11 on the real firmware.
// ------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "criterion 6: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c06_the_firmware_has_the_setters_position_in_g59_3() {
    let mut session = Session::start("c06", &scenario(), "0", &[]);
    let offsets = session.offsets();
    assert_eq!(offset_numbers(&offsets, "G59.3"), [250.0, 150.0, -40.0]);
    session.finish();
    // A setup that sets `$341=0` itself gets no such line: G59.3 stays at the firmware's own zero.
    let mut plain = Session::start("c06-mode0", &scenario(), "0", &["--setup", "$341=0"]);
    let offsets = plain.offsets();
    assert_eq!(offset_numbers(&offsets, "G59.3"), [0.0, 0.0, 0.0]);
    plain.finish();
}

/// Characterisation (fact 4): a `~` without 0xA3 ends the change at once, the touch-off skipped.
#[test]
#[ignore = "criterion 10: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c10_a_tilde_without_0xa3_ends_the_change_without_touch_off() {
    let mut session = Session::start("c10", &scenario(), "0", &[]);
    session.homed_and_placed();
    let before = session.offsets();
    session.until_tool("T2 M6");
    session.sender.raw(b"~");
    let status = wait_state(&mut session.sender, "Idle");
    near(mpos(&status), [100.0, 60.0, 0.0]);
    let after = session.offsets();
    let of = |lines: &[String], key: &str| -> Vec<String> {
        lines
            .iter()
            .filter(|line| line.starts_with(&format!("[{key}:")))
            .cloned()
            .collect()
    };
    for key in ["TLO", "TLR"] {
        assert_eq!(of(&after, key), of(&before, key), "{key}");
    }
    assert!(of(&after, "TLR").is_empty(), "no reference was set");
    let done = session.finish();
    let lines = &done.rebased;
    let tool = lines
        .iter()
        .position(|line| line.ends_with("R tool"))
        .unwrap();
    assert!(
        lines[tool..].iter().all(|line| tag(line) != "S"),
        "a step toward the setter"
    );
    assert_eq!(lines.iter().filter(|line| tag(line) == "T").count(), 1);
    assert!(lines[tool..].iter().any(|line| line.ends_with("T 2")));
}

/// Characterisation (fact 2): in `Tool` the firmware reads no line until 0xA3, in mode 0 too.
#[test]
#[ignore = "criterion 11: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c11_no_line_is_read_in_tool_until_0xa3_and_a_jog_sent_before_it_runs_after_the_tilde() {
    let mut session = Session::start("c11", &scenario(), "0", &["--setup", "$341=0"]);
    session.homed_and_placed();
    session.until_tool("T2 M6");
    // A jog before 0xA3: no reply, no move.
    session.sender.send("$J=G91 X5 F600\n");
    session
        .sender
        .reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    assert_eq!(session.sender.try_line(), None, "a reply before 0xA3");
    session
        .sender
        .reader
        .get_ref()
        .set_read_timeout(Some(WITHIN))
        .unwrap();
    let status = session.sender.status();
    assert!(status.starts_with("<Tool"), "{status}");
    // Mode 0 has no sequence of its own: the machine stands where the program left it.
    near(mpos(&status), [100.0, 60.0, -20.0]);
    // After 0xA3 a jog gets `ok` and moves.
    session.sender.raw(&[TOOL_ACK]);
    session.line("$J=G91 Y5 F600");
    let end = Instant::now() + WITHIN;
    loop {
        let status = session.sender.status();
        if (mpos(&status)[1] - 65.0).abs() <= STEP && status.starts_with("<Tool") {
            near(mpos(&status), [100.0, 65.0, -20.0]);
            break;
        }
        assert!(Instant::now() < end, "the Y jog did not run: {status}");
        std::thread::sleep(Duration::from_millis(5));
    }
    // `~` ends the change (`T 2`), and the X jog sent before 0xA3 runs after it.
    session.sender.raw(b"~");
    let reply = session.sender.until_reply();
    assert_eq!(reply.last().map(String::as_str), Some("ok"), "{reply:?}");
    let end = Instant::now() + WITHIN;
    loop {
        let status = session.sender.status();
        if status.starts_with("<Idle") && (mpos(&status)[0] - 105.0).abs() <= STEP {
            break;
        }
        assert!(Instant::now() < end, "the X jog did not run: {status}");
        std::thread::sleep(Duration::from_millis(5));
    }
    let done = session.finish();
    let lines = &done.rebased;
    let t = lines.iter().position(|line| line.ends_with("T 2")).unwrap();
    let x_jog = lines[t..].iter().any(|line| tag(line) == "S");
    assert!(x_jog, "the X jog's steps come after the T");
}
