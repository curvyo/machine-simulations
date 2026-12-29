//! Acceptance tests of spec zr2q part A-ii (`specs/zr2q-grblhal-tool-change-sequences`, criteria 12 to 15): the tool setter
//! fails during the real grblHAL's tool change with touch-off (`$341=3`). The pin `probe` of the fault kind `input` forces the
//! level of the probe input; the alarm and every state come from the firmware. The tests that need the built simulator are
//! `#[ignore]`d (nightly) and name the criterion; the others run on the stand-in (which agrees with the real firmware for what
//! they use: the pin, the `P` lines, `Pn:P`, `ALARM:4` of a `G38` that starts closed) and on the recorded runs
//! `tests/fixtures/tool-change-probe-*` (the core's tests). Expected values are the spec's, written by hand. A sender here polls
//! with the bare `?`, never reads a stray status line as a reply, and follows the firmware's recovery after an alarm: 0x18, the
//! unlock message, then `$X`. No test depends on host timing; determinism is two runs, the second beside eight busy loops.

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
use serde_json::Value;

const TOOL_ACK: u8 = 0xA3;
const SOFT_RESET: u8 = 0x18;
const UNLOCK_MESSAGE: &str = "[MSG:'$H'|'$X' to unlock]";
/// Steps per mm of the limits setter router; its power-on position (X 150, Y 100, Z -50).
const PER_MM: f64 = 250.0;
const STEP: f64 = 1.0 / PER_MM;

fn scenario_file(name: &str) -> PathBuf {
    root().join("tests/fixtures/scenarios").join(name)
}

fn program(name: &str) -> PathBuf {
    root().join("tests/fixtures").join(name)
}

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

/// What a run leaves: the rebased events, the dump.
struct Batch {
    rebased: Vec<String>,
    dump: Value,
}

/// `machsim-ctl run --scenario <scenario> --gcode <program>` on the built simulator (the built-in sender sends 0xA3 and `~`).
fn batch(name: &str, scenario: &str, gcode: &str) -> Batch {
    let dir = scratch_in("zr2q-a2", name);
    let (events, rebased, dump) = (
        dir.join("events.txt"),
        dir.join("rebased.txt"),
        dir.join("dump.json"),
    );
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--events", events.to_str().unwrap()])
        .args(["--rebased", rebased.to_str().unwrap()])
        .args(["--dump", dump.to_str().unwrap()])
        .args(["--scenario", scenario_file(scenario).to_str().unwrap()])
        .args(["--speed", "0", "--gcode", program(gcode).to_str().unwrap()])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Batch {
        rebased: read_lines(&rebased),
        dump: read_json(&dump),
    }
}

/// What criteria 12 and 15 compare between two runs: the lines of the events this part is about with their rebased ticks, the
/// number of steps and the position after the last step, and the dump's `alarms`, `states`, `inputs` and `faults` (the fault's
/// `time_ns` among them). **(Proposal)** The `R` lines and the `states` before the first `tool` are compared by name only: the
/// state lines of a run with `input` faults (header 4) before the change are stamped when the grbl thread gets to them, and the
/// `run` line after a move that the next program line follows has a host-dependent tick on `main` too (a `door` fault that never
/// fires shows it in five of six runs); the change itself, from `tool` on, is compared tick for tick.
fn comparable(run: &Batch) -> (Vec<String>, usize, [i64; 3], Vec<Value>) {
    let mut lines = Vec::new();
    let (mut steps, mut position) = (0, [0_i64; 3]);
    let mut in_change = false;
    for line in &run.rebased {
        match tag(line) {
            "R" => {
                in_change |= line.ends_with(" R tool");
                if in_change {
                    lines.push(line.clone());
                } else {
                    lines.push(fields(line)[1..].join(" "));
                }
            }
            "P" | "U" | "T" | "A" | "F" | "N" => lines.push(line.clone()),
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
    let mut dump: Vec<Value> = ["alarms", "inputs", "faults"]
        .iter()
        .map(|key| run.dump[*key].clone())
        .collect();
    let mut seen_tool = false;
    dump.push(Value::Array(
        run.dump["states"]
            .as_array()
            .unwrap()
            .iter()
            .map(|state| {
                seen_tool |= state["state"] == "tool";
                if seen_tool {
                    state.clone()
                } else {
                    state["state"].clone()
                }
            })
            .collect(),
    ));
    (lines, steps, position, dump)
}

/// Two runs, the second beside eight busy loops, and the first one back.
fn twice(name: &str, scenario: &str, gcode: &str) -> Batch {
    let quiet = batch(&format!("{name}-quiet"), scenario, gcode);
    let mut loaded = None;
    under_load(8, || {
        loaded = Some(batch(&format!("{name}-load"), scenario, gcode));
    });
    assert_eq!(
        comparable(&quiet),
        comparable(&loaded.unwrap()),
        "{name}: the runs differ"
    );
    quiet
}

/// The `story` of a run: the tags of the events this part is about, in the file's order, without the ticks.
fn story(run: &Batch) -> Vec<String> {
    run.rebased
        .iter()
        .filter(|line| matches!(tag(line), "T" | "U" | "A" | "F" | "P"))
        .map(|line| fields(line)[1..].join(" "))
        .collect()
}

fn dump_faults(run: &Batch) -> &Value {
    &run.dump["faults"]
}

// ------------------------------------------------------------------------------------------------------------------
// Criteria 12 and 13: the two failures at the setter, on the built simulator.
// ------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "criterion 12: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c12_a_setter_closed_before_the_probe_move_is_alarm_4_in_two_runs() {
    let run = twice(
        "c12-closed",
        "tool-change-probe-closed.toml",
        "tool-change-fail.nc",
    );
    assert_eq!(run.dump["alarms"].as_array().unwrap().len(), 1);
    assert_eq!(run.dump["alarms"][0]["code"], 4);
    let fault = &dump_faults(&run)[0];
    assert_eq!(fault["fired"], true);
    assert_eq!(fault["effect"], "firmware");
    assert_eq!(fault["detail"]["pin"], "probe");
    assert_eq!(fault["detail"]["level"], "on");
    let status = run.dump["firmware"]["status"]["raw"].as_str().unwrap();
    assert!(status.starts_with("<Alarm"), "{status}");
    assert!(
        status.contains("|Pn:P|"),
        "`?` shows the closed probe: {status}"
    );
    assert_eq!(
        run.dump["states"].as_array().unwrap().last().unwrap()["state"],
        "alarm"
    );
    assert!(
        story(&run).iter().all(|line| line != "T 2"),
        "no T 2: {:?}",
        story(&run)
    );
}

#[test]
#[ignore = "criterion 12: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c12_a_setter_never_hit_is_alarm_5_after_the_whole_search_travel_in_two_runs() {
    let run = twice(
        "c12-open",
        "tool-change-probe-open.toml",
        "tool-change-fail.nc",
    );
    assert_eq!(run.dump["alarms"][0]["code"], 5);
    assert_eq!(dump_faults(&run)[0]["detail"]["level"], "off");
    // `$342` stays at the firmware's default of 30 mm below the G59.3 Z (-40).
    assert!((run.dump["position"]["z"].as_f64().unwrap() - -70.0).abs() <= STEP);
    let prb = &run.dump["firmware"]["offsets"]["PRB"];
    assert_eq!(prb["ok"], false, "`$#` says [PRB:..:0]: {prb}");
    let status = run.dump["firmware"]["status"]["raw"].as_str().unwrap();
    assert!(
        status.starts_with("<Alarm") && !status.contains("Pn:"),
        "{status}"
    );
}

#[test]
#[ignore = "criterion 13: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c13_after_either_failure_the_probe_model_goes_back_to_the_tool_the_firmware_has() {
    for (name, scenario, alarm) in [
        ("c13-closed", "tool-change-probe-closed.toml", "A 4"),
        ("c13-open", "tool-change-probe-open.toml", "A 5"),
    ] {
        let run = batch(name, scenario, "tool-change-fail.nc");
        let story = story(&run);
        let fault = story.iter().position(|line| line == "F 0").unwrap();
        let after: Vec<&str> = story[fault..].iter().map(String::as_str).collect();
        // `U 2` at the probe start, the alarm, then the hook's end call with the firmware's own tool (verified 2026-12-27: the
        // alarm's `A` line comes before the end call's `U 1`).
        assert!(after.contains(&"U 2"), "{name}: {after:?}");
        let u = after.iter().position(|line| *line == "U 2").unwrap();
        let a = after.iter().position(|line| *line == alarm).unwrap();
        let back = after.iter().position(|line| *line == "U 1").unwrap();
        assert!(u < a && a < back, "{name}: {after:?}");
        assert!(!after.contains(&"T 2"), "{name}: no T: {after:?}");
        // The tool in the dump and `?` `T:` stay 1.
        assert_eq!(run.dump["tool"], 1, "{name}");
        assert!(
            run.dump["firmware"]["status"]["raw"]
                .as_str()
                .unwrap()
                .contains("|T:1|"),
            "{name}: {}",
            run.dump["firmware"]["status"]["raw"]
        );
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Criterion 14: the recovery, with a test sender (TCP).
// ------------------------------------------------------------------------------------------------------------------

/// One run on the built simulator with a TCP sender.
struct Session {
    ctl: Ctl,
    sender: Sender,
}

impl Session {
    fn start(name: &str, scenario: &Path) -> Session {
        let dir = scratch_in("zr2q-a2", name);
        let rebased = dir.join("rebased.txt");
        let args = [
            "--tcp",
            "0",
            "--speed",
            "0",
            "--rebased",
            rebased.to_str().unwrap(),
        ];
        let ctl = Ctl::start(&dir, scenario, true, &args);
        let sender = Sender::connect(ctl.tcp());
        Session { ctl, sender }
    }

    fn line(&mut self, line: &str) {
        let reply = self.sender.command(line);
        assert_eq!(
            reply.last().map(String::as_str),
            Some("ok"),
            "{line}: {reply:?}"
        );
    }

    /// Polls `?` until the state word is `state` and returns that status.
    fn wait_state(&mut self, state: &str) -> String {
        let end = Instant::now() + WITHIN;
        loop {
            let status = self.sender.status();
            if status.starts_with(&format!("<{state}")) {
                return status;
            }
            assert!(Instant::now() < end, "no {state}: last status {status}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// `$H`, a move to X 100, Y 60, Z -20.
    fn homed_and_placed(&mut self) {
        self.line("$H");
        self.line("G90 G0 X100 Y60 Z-20");
    }

    /// A `T<n> M6` and the wait for `Tool`.
    fn until_tool(&mut self, change: &str) {
        self.line(change);
        self.wait_state("Tool");
    }

    /// 0xA3 then `~`: the sender's end of a tool change of `$341=3`.
    fn release(&mut self) {
        self.sender.raw(&[TOOL_ACK]);
        self.sender.raw(b"~");
    }

    /// The firmware's recovery from an alarm: a soft reset, the unlock message, then `$X`.
    fn soft_reset_and_unlock(&mut self) {
        self.sender.raw(&[SOFT_RESET]);
        self.sender.until(UNLOCK_MESSAGE);
        self.line("$X");
    }

    fn offsets(&mut self) -> Vec<String> {
        let reply = self.sender.command("$#");
        assert_eq!(reply.last().map(String::as_str), Some("ok"), "{reply:?}");
        reply
    }

    fn finish(mut self) -> Batch {
        let dump = self.ctl.dump_now();
        self.ctl.stop();
        Batch {
            rebased: read_lines(&self.ctl.events),
            dump,
        }
    }
}

fn mpos(status: &str) -> [f64; 3] {
    let field = status
        .split('|')
        .find_map(|part| part.strip_prefix("MPos:"))
        .unwrap();
    let numbers: Vec<f64> = field.split(',').map(|n| n.parse().unwrap()).collect();
    [numbers[0], numbers[1], numbers[2]]
}

fn offset_numbers(lines: &[String], key: &str) -> Vec<f64> {
    let line = lines
        .iter()
        .find(|line| line.starts_with(&format!("[{key}:")))
        .unwrap_or_else(|| panic!("no [{key}: in {lines:?}"));
    let inner = line.trim_start_matches('[').trim_end_matches(']');
    inner
        .split_once(':')
        .unwrap()
        .1
        .split(':')
        .next()
        .unwrap()
        .split(',')
        .map(|n| n.parse().unwrap())
        .collect()
}

fn near(got: [f64; 3], want: [f64; 3]) {
    for axis in 0..3 {
        assert!(
            (got[axis] - want[axis]).abs() <= STEP + 1e-9,
            "{got:?} vs {want:?}"
        );
    }
}

#[test]
#[ignore = "criterion 14: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c14_a_soft_reset_before_the_unlock_gives_the_whole_sequence_again() {
    let mut session = Session::start(
        "c14-reset",
        &scenario_file("tool-change-probe-recover.toml"),
    );
    session.homed_and_placed();
    session.until_tool("T2 M6"); // line 3: the probe is forced closed before it
    session.release();
    session.wait_state("Alarm");
    // 0x18, the unlock message, `$X`; then the sender's modal state again (lines 2 to 4 since the reset), so that `T2 M6` is line
    // 5, before which the second fault sets the probe back to the machine model's rules.
    session.soft_reset_and_unlock();
    for line in ["G90", "G21", "G94"] {
        session.line(line);
    }
    session.until_tool("T2 M6");
    session.release();
    session.wait_state("Idle");
    let offsets = session.offsets();
    let done = session.finish();
    // The change is the one of criterion 3: T 2 after two probes, TLR the probe Z, `[PRB:..:1]`.
    let story = story(&done);
    assert!(story.contains(&"T 2".to_owned()), "{story:?}");
    let probe = offset_numbers(&offsets, "PRB");
    assert!((probe[2] - -57.5).abs() <= STEP, "{probe:?}");
    assert!(
        offsets
            .iter()
            .any(|line| line.starts_with("[PRB:") && line.ends_with(":1]"))
    );
    assert_eq!(offset_numbers(&offsets, "TLR"), [-57.5]);
    assert_eq!(done.dump["tool"], 2);
    let alarms = done.dump["alarms"].as_array().unwrap();
    assert_eq!(alarms.len(), 1, "one alarm, the first change's: {alarms:?}");
    let faults = done.dump["faults"].as_array().unwrap();
    assert!(
        faults.iter().all(|fault| fault["fired"] == true),
        "{faults:?}"
    );
    assert_eq!(faults[1]["detail"]["level"], "auto");
}

/// (Characterisation, ran 2026-12-27; a firmware bump may refresh it, with the reason in the commit.) `$X` alone after the alarm:
/// the next change, with 0xA3 and `~`, ends with `T 2` and no touch-off.
#[test]
#[ignore = "criterion 14: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c14_characterisation_unlock_alone_makes_the_next_change_skip_its_touch_off() {
    let mut session = Session::start("c14-x", &scenario_file("tool-change-probe-recover.toml"));
    session.homed_and_placed();
    session.until_tool("T2 M6");
    session.release();
    session.wait_state("Alarm");
    session.line("$X"); // line 4 of the run; the next line is the fifth, before which the probe goes back to the rules
    let before = session.offsets(); // the fifth line: the probe goes back to the rules before it
    session.until_tool("T2 M6");
    session.release();
    let status = session.wait_state("Idle");
    // No touch-off: the machine stands at the retract height over the setter, where the alarm left it.
    near(mpos(&status), [250.0, 150.0, 0.0]);
    session.line("G0 Z-10");
    // A sender waits for the end position after an `ok`: the status is polled until Z is there.
    let end = Instant::now() + WITHIN;
    let after_move = loop {
        let status = session.sender.status();
        if (mpos(&status)[2] - -10.0).abs() <= STEP && status.starts_with("<Idle") {
            break status;
        }
        assert!(Instant::now() < end, "Z -10 never reached: {status}");
        std::thread::sleep(Duration::from_millis(5));
    };
    let offsets = session.offsets();
    let done = session.finish();
    let story = story(&done);
    let t = story.iter().rposition(|line| line == "T 2").expect("T 2");
    assert!(
        story[t..].iter().all(|line| !line.starts_with("P ")),
        "no probe after it: {story:?}"
    );
    assert_eq!(done.dump["alarms"].as_array().unwrap().len(), 1);
    assert_eq!(done.dump["tool"], 2);
    // No touch-off ever ran: there is no tool length reference to report, before or after.
    let has_tlr = |lines: &[String]| lines.iter().any(|line| line.starts_with("[TLR:"));
    assert!(!has_tlr(&before) && !has_tlr(&offsets), "{offsets:?}");
    // The firmware did not move X, Y back to those of the first `M6` (100, 60); it stays where the machine stood.
    near(mpos(&after_move), [250.0, 150.0, -10.0]);
}

/// Issue 132: an `input` fault at a line waits for the machine to rest. A change that waits in `Tool` for the sender's `0xA3` and
/// `~` is not at rest, however long the sender takes: the line behind it was sent first, the `~` a host moment later (the
/// broker and the firmware read them on different threads, so a loaded host orders the two both ways). The press must come
/// after the change (`T 1`), never inside it.
#[test]
#[ignore = "issue 132: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_press_at_the_line_behind_a_tool_change_waits_for_the_change_to_end_however_late_its_tilde_comes()
 {
    let dir = scratch_in("zr2q-a2", "i132-press-in-tool-files");
    let text = fs::read_to_string(scenario_file("tool-change-probe-open.toml"))
        .unwrap()
        .replace("line = 6", "line = 4");
    let own = scenario_as(
        &dir,
        "scenario.toml",
        &text.replace(
            "\"../../../config\"",
            &format!("\"{}\"", root().join("config").display()),
        ),
    );
    let mut session = Session::start("i132-press-in-tool", &own);
    session.homed_and_placed();
    session.until_tool("T1 M6");
    // The next line goes before the end of the change, and the change ends half a second of host time later.
    session.sender.raw(b"T2 M6\n");
    std::thread::sleep(Duration::from_millis(500));
    session.release();
    let events = session.ctl.events.clone();
    let end = Instant::now() + WITHIN;
    let seen = loop {
        let lines = read_lines(&events);
        if lines.iter().any(|line| line.ends_with(" F 0")) {
            break lines;
        }
        assert!(Instant::now() < end, "no F 0: {lines:?}");
        std::thread::sleep(Duration::from_millis(20));
    };
    let tag_at = |tag: &str| seen.iter().position(|line| line.ends_with(tag));
    let (change, press) = (tag_at(" T 1"), tag_at(" F 0").unwrap());
    assert!(
        change.is_some_and(|change| change < press),
        "the press came inside the change: {seen:?}"
    );
    session.ctl.stop();
}

#[test]
#[ignore = "criterion 13: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c13_a_probe_after_the_alarm_stops_at_the_height_of_the_tool_the_firmware_has() {
    // T1 is current, T2 fails closed: after the recovery a `G38.2` to the setter measures with T1 (setter top -90, gauge 40:
    // contact at -50), not with T2 (-57.5), though the spindle may physically hold T2: the known limit of the guide.
    let dir = scratch_in("zr2q-a2", "c13-g38-files");
    let text = fs::read_to_string(scenario_file("tool-change-probe-recover.toml"))
        .unwrap()
        .replace("line = 3", "line = 4");
    let own = scenario_as(
        &dir,
        "scenario.toml",
        &text.replace(
            "\"../../../config\"",
            &format!("\"{}\"", root().join("config").display()),
        ),
    );
    let mut session = Session::start("c13-g38", &own);
    session.homed_and_placed();
    session.until_tool("T1 M6");
    session.release();
    session.wait_state("Idle");
    session.until_tool("T2 M6"); // line 4: closed before it
    session.release();
    session.wait_state("Alarm");
    session.soft_reset_and_unlock();
    for line in ["G90", "G21", "G94"] {
        session.line(line);
    }
    // Line 5: the probe goes back to the rules before it. The machine stands at the setter at Z -40.
    let reply = session.sender.command("G38.2 Z-60 F100");
    assert_eq!(reply.last().map(String::as_str), Some("ok"), "{reply:?}");
    let offsets = session.offsets();
    session.finish();
    let probe = offset_numbers(&offsets, "PRB");
    assert!(
        (probe[2] - -50.0).abs() <= STEP,
        "T1's height, not T2's: {probe:?}"
    );
    assert!(
        offsets
            .iter()
            .any(|line| line.starts_with("[PRB:") && line.ends_with(":1]"))
    );
}

// ------------------------------------------------------------------------------------------------------------------
// Criterion 15: a position box at the setter, the refusals.
// ------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "criterion 15: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c15_a_probe_forced_open_in_a_box_at_the_setter_ends_the_change_in_alarm_5_in_two_runs() {
    let run = twice(
        "c15-box",
        "tool-change-probe-box.toml",
        "tool-change-mode3.nc",
    );
    assert_eq!(run.dump["alarms"][0]["code"], 5);
    assert!((run.dump["position"]["z"].as_f64().unwrap() - -70.0).abs() <= STEP);
    let fault = &dump_faults(&run)[0];
    assert_eq!(fault["fired"], true);
    let at = &fault["position"];
    assert!(
        (248.0..=252.0).contains(&at["x"].as_f64().unwrap())
            && (148.0..=152.0).contains(&at["y"].as_f64().unwrap())
            && (-40.0..=0.0).contains(&at["z"].as_f64().unwrap()),
        "the fault fired inside its box: {at}"
    );
    assert!(story(&run).iter().all(|line| line != "T 2"));
}

fn refused(scenario: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--events", "/dev/null", "--print-scenario"])
        .args(["--scenario", scenario_file(scenario).to_str().unwrap()])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(!output.status.success(), "{scenario} loaded");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn c15_a_duration_on_the_probe_and_a_wrong_level_fail_at_load_with_file_line_and_column() {
    let text = refused("bad-fault-probe-duration.toml");
    assert!(
        text.contains(
            "bad-fault-probe-duration.toml:7:12: `duration` is not a key of the pin \"probe\""
        ),
        "{text}"
    );
    let text = refused("bad-fault-probe-level.toml");
    assert!(
        text.contains("bad-fault-probe-level.toml:6:9: `level` must be \"on\", \"off\" or \"auto\" for the pin \"probe\""),
        "{text}"
    );
    let text = refused("bad-fault-door-auto.toml");
    assert!(
        text.contains("bad-fault-door-auto.toml:6:9: `level` must be \"on\" or \"off\""),
        "{text}"
    );
}

#[test]
fn c15_on_another_controller_the_scenario_with_the_probe_is_refused_in_one_line() {
    for controller in ["linuxcnc", "fluidnc", "g2core"] {
        let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
            .args(["run", "--events", "/dev/null", "--controller", controller])
            .args([
                "--scenario",
                scenario_file("tool-change-probe-closed.toml")
                    .to_str()
                    .unwrap(),
            ])
            .current_dir(root())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{controller}");
        let text = String::from_utf8_lossy(&output.stderr);
        assert_eq!(text.lines().count(), 1, "{controller}: one line: {text}");
        assert!(
            text.contains(&format!(
                "--scenario cannot be used with --controller {controller}: it is for grblhal only"
            )),
            "{text}"
        );
    }
}

// ------------------------------------------------------------------------------------------------------------------
// The default suite: the stand-in agrees with the firmware on the pin, the `P` lines, `Pn:P` and `ALARM:4`.
// ------------------------------------------------------------------------------------------------------------------

/// A stand-in run with a TCP sender and the scenario of `faults` (tables at lines of the sender).
fn stand_in_session(name: &str, faults: &str) -> Session {
    let dir = scratch_in("zr2q-a2", name);
    let scenario = scenario_as(
        &dir,
        "scenario.toml",
        &format!("format_version = 1\n{faults}"),
    );
    let ctl = Ctl::start(&dir, &scenario, false, &["--tcp", "0"]);
    let sender = Sender::connect(ctl.tcp());
    Session { ctl, sender }
}

fn probe_fault(level: &str, line: u32) -> String {
    format!(
        "\n[[fault]]\nid = \"setter\"\nkind = \"input\"\npin = \"probe\"\nlevel = \"{level}\"\nline = {line}\n"
    )
}

#[test]
fn c12_the_stand_in_a_probe_forced_closed_makes_a_probe_move_alarm_4_and_shows_pn_p() {
    let mut session = stand_in_session("s-closed", &probe_fault("on", 2));
    session.line("G90");
    let reply = session.sender.command("G38.2 Z-5 F100");
    assert_eq!(
        reply,
        ["ALARM:4", "ok"],
        "the firmware's reply to a G38 that starts closed"
    );
    let status = session.sender.status();
    assert!(
        status.starts_with("<Alarm") && status.contains("|Pn:P"),
        "{status}"
    );
    let done = session.finish();
    let story = story(&done);
    assert_eq!(
        story.iter().filter(|line| *line == "P 1").count(),
        1,
        "{story:?}"
    );
    assert!(story.contains(&"A 4".to_owned()), "{story:?}");
    assert_eq!(done.dump["alarms"][0]["code"], 4);
    let fault = &done.dump["faults"][0];
    assert!(
        fault["fired"] == true && fault["effect"] == "firmware",
        "{fault}"
    );
    assert_eq!(fault["detail"]["level"], "on");
    assert_eq!(fault["detail"]["pin"], "probe");
}

#[test]
fn c12_the_stand_in_a_probe_forced_open_never_closes_and_a_probe_move_is_alarm_5() {
    let mut session = stand_in_session("s-open", &probe_fault("off", 2));
    session.line("G90");
    let reply = session.sender.command("G38.2 Z-5 F100");
    assert_eq!(
        reply.first().map(String::as_str),
        Some("ALARM:5"),
        "{reply:?}"
    );
    let status = session.sender.status();
    assert!(!status.contains("Pn:"), "{status}");
    let done = session.finish();
    assert!(story(&done).iter().all(|line| !line.starts_with("P ")));
    assert_eq!(done.dump["alarms"][0]["code"], 5);
    assert_eq!(done.dump["faults"][0]["detail"]["level"], "off");
}

#[test]
fn c14_the_stand_in_auto_gives_the_probe_back_to_the_rules() {
    let faults = format!(
        "{}{}",
        probe_fault("on", 2),
        probe_fault("auto", 3).replace("setter", "back")
    );
    let mut session = stand_in_session("s-auto", &faults);
    session.line("G90");
    session.line("G21"); // line 2: the probe closes before it
    let closed = session.sender.status();
    assert!(closed.contains("|Pn:P"), "{closed}");
    session.line("G94"); // line 3: back to the rules before it
    let open = session.sender.status();
    assert!(!open.contains("Pn:"), "{open}");
    let done = session.finish();
    let probe: Vec<String> = story(&done)
        .into_iter()
        .filter(|line| line.starts_with("P "))
        .collect();
    assert_eq!(probe, ["P 1", "P 0"]);
    let faults = done.dump["faults"].as_array().unwrap();
    assert_eq!(faults[1]["detail"]["level"], "auto");
}
