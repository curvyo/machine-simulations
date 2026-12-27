//! Acceptance tests of spec zr2q part A-iii, criterion 17: grblHAL's manual touch-off modes (`$341=1` and `2`) driven by a test
//! sender over TCP (the built-in senders refuse them, `adrs.md` D2). The tests need the built simulator and are `#[ignore]`d
//! (nightly); the recorded runs of the same dialogue are checked by default in `machsim-core/tests/all/messages_zr2q_a3.rs`
//! (`tests/fixtures/tool-change-mode{1,2}.*`). Every text below was read from this build's firmware source and from a real run
//! first (plan.md, "Part A-iii"), then written here by hand.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_possible_truncation
)]

mod kbc_support;

use std::path::PathBuf;
use std::time::Duration;

use kbc_support::dialog::{Finished, Load, Run, TOOL_ACK, messages_of, mpos, w_texts};
use kbc_support::*;
use serde_json::json;

const PREFIX: &str = "zr2q-a3-modes";

/// The firmware's texts, as `messages.c` and `report.c` print them.
const TOO_EARLY: &str = "Warning: Perform a probe with $TPW first!";
const PROBE_FAILED: &str = "Probe failed, try again.";
const PROMPT_MODE_2: &str = "Press cycle start to continue.";
const PROMPT_MODE_1: &str = "Remove any touch plate and press cycle start to continue.";

fn scenario(mode: u8) -> PathBuf {
    root().join(format!(
        "tests/fixtures/scenarios/tool-change-mode{mode}.toml"
    ))
}

fn tag(line: &str) -> &str {
    line.split_whitespace().nth(1).unwrap_or("")
}

fn prompt(mode: u8) -> &'static str {
    if mode == 2 {
        PROMPT_MODE_2
    } else {
        PROMPT_MODE_1
    }
}

/// Where the machine stands in `Tool` after `T2 M6` (X 100, Y 60, Z -20 before it, home Z 0, the setter at X 250, Y 150, G59.3 Z -40):
/// mode 2 goes to G59.3 before it enters `Tool`, mode 1 only retracts.
fn at_the_change(mode: u8) -> &'static str {
    if mode == 2 {
        "250.000,150.000,-40.000"
    } else {
        "100.000,60.000,0.000"
    }
}

/// Steps the sender takes in `Tool` up to the final `~`; returns the lines of every reply it read on the way.
struct Change {
    run: Run,
}

impl Change {
    fn start(name: &str, mode: u8) -> Change {
        Change::start_with(name, &scenario(mode))
    }

    fn start_with(name: &str, scenario: &std::path::Path) -> Change {
        let mut run = Run::start(PREFIX, name, scenario, "0");
        run.homed_and_placed();
        run.line("T2 M6");
        run.dialog.wait_state("Tool", None);
        Change { run }
    }

    /// 0xA3, then a `~` that comes before any probe: the firmware warns and the state stays `Tool`; returns the lines up to the warning.
    fn too_early_tilde(&mut self) -> Vec<String> {
        self.run.dialog.raw(&[TOOL_ACK]);
        self.run.dialog.raw(b"~");
        let lines = self.run.dialog.until("Warning");
        // It stays in `Tool`: poll for a while, the machine does not leave.
        for _ in 0..20 {
            let status = self.run.dialog.status();
            assert!(status.starts_with("<Tool"), "{status}");
            std::thread::sleep(Duration::from_millis(10));
        }
        lines
    }

    /// `$TPW`: every line of its reply, up to and including `ok` or `error:<n>`.
    fn probe(&mut self) -> Vec<String> {
        self.run.dialog.command("$TPW")
    }

    /// Mode 1: from where the change left the machine to above the setter, as a sender does with jogs (the firmware's `$J` is
    /// read after 0xA3).
    fn jog_to_the_setter(&mut self) {
        self.run.line("$J=G90 G53 X250 Y150 F5000");
        self.run
            .dialog
            .wait_state("Tool", Some("250.000,150.000,0.000"));
        self.run.line("$J=G90 G53 Z-40 F5000");
        self.run
            .dialog
            .wait_state("Tool", Some("250.000,150.000,-40.000"));
    }

    /// The final `~`: the machine returns; waits for `Idle` at the old position.
    fn tilde(&mut self) -> String {
        self.run.dialog.raw(b"~");
        self.run
            .dialog
            .wait_state("Idle", Some("100.000,60.000,-20.000"))
    }
}

/// The whole dialogue of criterion 17 for `mode`: the early `~`, (mode 1: a probe that touches nothing and the jogs to the
/// setter), the probe, the prompt, the final `~`.
fn manual_change(name: &str, mode: u8) -> Finished {
    let mut change = Change::start(name, mode);
    let tool = change.run.dialog.status();
    assert!(
        tool.contains(&format!("MPos:{}|", at_the_change(mode))),
        "{tool}"
    );
    let early = change.too_early_tilde();
    assert_eq!(
        early.last().map(String::as_str),
        Some(format!("[MSG:{TOO_EARLY}]").as_str())
    );
    // No change has happened: the dump has no tool yet.
    assert!(change.run.ctl.dump_now()["tool"].is_null());
    if mode == 1 {
        let reply = change.probe();
        assert_eq!(
            reply.last().map(String::as_str),
            Some("error:47"),
            "{reply:?}"
        );
        change.jog_to_the_setter();
    }
    let reply = change.probe();
    assert_eq!(reply.last().map(String::as_str), Some("ok"), "{reply:?}");
    let prompt_line = format!("[MSG:{}]", prompt(mode));
    assert_eq!(reply[reply.len() - 2], prompt_line, "{reply:?}");
    // The setter's X, Y at the probe's Z (T2's gauge 32.5 above the pad's top at -90), twice: contact and the slow second probe.
    let probes: Vec<&String> = reply
        .iter()
        .filter(|line| line.starts_with("[PRB:"))
        .collect();
    assert_eq!(probes.len(), 2, "{reply:?}");
    assert!(
        probes
            .iter()
            .all(|line| line.as_str() == "[PRB:250.000,150.000,-57.500:1]")
    );
    let status = change
        .run
        .dialog
        .wait_state("Tool", Some("250.000,150.000,-53.500"));
    assert!(status.starts_with("<Tool"));
    change.tilde();
    change.run.finish()
}

fn expected_messages(mode: u8) -> Vec<String> {
    let mut list = vec![String::new(), TOO_EARLY.to_owned()];
    if mode == 1 {
        list.push(PROBE_FAILED.to_owned());
    }
    list.push(prompt(mode).to_owned());
    list.push(String::new());
    list
}

fn check_change(mode: u8, done: &Finished) {
    let expected = expected_messages(mode);
    assert_eq!(done.dump["messages"], json!(expected));
    assert_eq!(w_texts(&done.raw), expected);
    assert_eq!(messages_of(&done.wire), expected);
    let at = |pattern: &str| {
        done.raw
            .iter()
            .position(|line| line.contains(pattern))
            .unwrap_or_else(|| panic!("no {pattern}"))
    };
    let prompt_at = at(&format!(" W {}", prompt(mode)));
    assert!(at(&format!(" W {TOO_EARLY}")) < prompt_at);
    // The machine returns after the prompt, and `T 2` follows.
    assert!(prompt_at < at(" T 2"));
    assert_eq!(done.raw.iter().filter(|line| tag(line) == "T").count(), 1);
    assert_eq!(done.dump["tool"], 2);
    assert_eq!(done.dump["alarms"], json!([]));
    let states: Vec<&str> = done.dump["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["state"].as_str().unwrap())
        .collect();
    assert_eq!(states, ["home", "idle", "tool", "idle"]);
}

#[test]
#[ignore = "criterion 17: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c17_mode_2_warns_before_a_probe_prompts_after_it_and_returns_with_t_2() {
    let done = manual_change("c17-mode2", 2);
    check_change(2, &done);
}

#[test]
#[ignore = "criterion 17: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c17_mode_1_warns_before_a_probe_prompts_after_it_and_returns_with_t_2() {
    let done = manual_change("c17-mode1", 1);
    check_change(1, &done);
}

#[test]
#[ignore = "criterion 17: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c17_mode_2_stands_at_the_g59_3_position_from_the_m6_on_and_mode_1_at_the_old_xy() {
    for mode in [2, 1] {
        let mut change = Change::start(&format!("c17-stands-{mode}"), mode);
        let status = change.run.dialog.status();
        assert_eq!(mpos(&status), at_the_change(mode), "mode {mode}");
        // The firmware reads no line in `Tool` before 0xA3.
        change.run.dialog.raw(&[TOOL_ACK]);
        let lines = change.run.dialog.command("$#");
        // G59.3 holds the setter's position (the harness sent it for mode 2; mode 1 gets none, the firmware's own is 0).
        let g59_3 = lines
            .iter()
            .find(|line| line.starts_with("[G59.3:"))
            .unwrap();
        let want = if mode == 2 {
            "[G59.3:250.000,150.000,-40.000]"
        } else {
            "[G59.3:0.000,0.000,0.000]"
        };
        assert_eq!(g59_3, want, "mode {mode}");
        drop(change);
    }
}

#[test]
#[ignore = "criterion 17: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c17_two_runs_of_a_manual_change_one_under_load_have_the_same_messages_and_events() {
    let story = |done: &Finished| -> Vec<String> {
        done.rebased
            .iter()
            .filter(|line| matches!(tag(line), "T" | "U" | "A" | "P" | "R" | "W"))
            .map(|line| line.split_once(' ').unwrap().1.to_owned())
            .collect()
    };
    for mode in [2, 1] {
        let quiet = manual_change(&format!("c17-quiet-{mode}"), mode);
        let loaded = {
            let _load = Load::start(8);
            manual_change(&format!("c17-load-{mode}"), mode)
        };
        assert_eq!(
            quiet.dump["messages"], loaded.dump["messages"],
            "mode {mode}"
        );
        // The `T`, `U`, `A`, `P`, `R` lines and the texts: the same lines in the same order, except where a message stands among
        // events of the same tick (the tap stamps a message with the tick of the event before it).
        let (a, b) = (story(&quiet), story(&loaded));
        let without_w = |lines: &[String]| -> Vec<String> {
            lines
                .iter()
                .filter(|line| !line.starts_with("W ") && *line != "W")
                .cloned()
                .collect()
        };
        assert_eq!(without_w(&a), without_w(&b), "mode {mode}");
        assert_eq!(
            w_texts(&quiet.rebased),
            w_texts(&loaded.rebased),
            "mode {mode}"
        );
    }
}

/// A scenario of mode 2 whose `$342` (the longest probe travel) does not reach the pad.
fn short_search_scenario() -> PathBuf {
    let dir = scratch_in(PREFIX, "short-search-scenario");
    let text = std::fs::read_to_string(scenario(2))
        .unwrap()
        .replace("../../../config", root().join("config").to_str().unwrap())
        .replace("\"$341=2\"", "\"$341=2\", \"$342=5\"");
    scenario_as(&dir, "s.toml", &text)
}

#[test]
#[ignore = "criterion 17: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c17_characterisation_a_probe_that_touches_nothing_is_no_alarm_and_the_state_stays_tool() {
    let mut change = Change::start_with("c17-nothing", &short_search_scenario());
    change.run.dialog.raw(&[TOOL_ACK]);
    // Spec fact 5: `$342` below the G59.3 Z is 5 mm; the pad is 17.5 mm further. No alarm, `[PRB:..:0]`, the message, `error:47`.
    let reply = change.probe();
    let replies: Vec<&str> = reply
        .iter()
        .map(String::as_str)
        .filter(|line| !line.starts_with('<'))
        .collect();
    assert_eq!(
        replies,
        [
            "[PRB:250.000,150.000,-45.000:0]",
            format!("[MSG:{PROBE_FAILED}]").as_str(),
            "error:47"
        ]
    );
    let status = change.run.dialog.status();
    assert!(
        status.starts_with("<Tool") && status.contains("MPos:250.000,150.000,-45.000|"),
        "{status}"
    );
    // A `~` now is as early as before: the firmware warns again, and the state stays.
    change.run.dialog.raw(b"~");
    let lines = change.run.dialog.until("Warning");
    assert_eq!(
        lines.last().map(String::as_str),
        Some(format!("[MSG:{TOO_EARLY}]").as_str())
    );
    // A second `$TPW` goes down another `$342` from where the first one ended: no alarm either.
    let reply = change.probe();
    assert!(
        reply.contains(&"[PRB:250.000,150.000,-50.000:0]".to_owned()),
        "{reply:?}"
    );
    assert_eq!(reply.last().map(String::as_str), Some("error:47"));
    let done = change.run.finish();
    assert_eq!(done.dump["alarms"], json!([]));
    assert!(done.dump["tool"].is_null());
    assert!(
        done.raw
            .iter()
            .all(|line| !matches!(tag(line), "P" | "T" | "A")),
        "a probe contact, a tool or an alarm"
    );
    assert_eq!(
        w_texts(&done.raw),
        ["", PROBE_FAILED, TOO_EARLY, PROBE_FAILED]
    );
}
