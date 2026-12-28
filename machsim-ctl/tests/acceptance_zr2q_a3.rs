//! Acceptance tests of spec zr2q part A-iii, criterion 16 and the tap's rules for the firmware's messages
//! (`specs/zr2q-grblhal-tool-change-sequences`, `adrs.md` D5, D6): the `W` line per `[MSG:...]` line and the dump's `messages`.
//! The tests that need the built simulator are `#[ignore]`d (nightly); the others run on the stand-in and on the recorded
//! runs (`tests/fixtures/README.md`). Expected values are written by hand from the spec and from the firmware's own replies.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_possible_truncation
)]

mod kbc_support;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use kbc_support::dialog::{Finished, Load, Run, messages_of, w_texts};
use kbc_support::*;
use serde_json::{Value, json};

const PREFIX: &str = "zr2q-a3";

fn scenario(name: &str) -> PathBuf {
    root().join(format!("tests/fixtures/scenarios/{name}.toml"))
}

fn tag(line: &str) -> &str {
    line.split_whitespace().nth(1).unwrap_or("")
}

/// The mode 3 scenario of the demo with another `$341` and the config folder by its absolute path (a scratch file).
fn scenario_with_mode(name: &str, mode: &str) -> PathBuf {
    let dir = scratch_in(PREFIX, &format!("{name}-scenario"));
    let text = std::fs::read_to_string(scenario("tool-change-mode3"))
        .unwrap()
        .replace("../../../config", root().join("config").to_str().unwrap())
        .replace("$341=3", &format!("$341={mode}"));
    scenario_as(&dir, "s.toml", &text)
}

/// A change of T2 with the built-in senders' end for `$341=3`.
fn mode_3_change(name: &str, scenario: &Path) -> Finished {
    let mut run = Run::start(PREFIX, name, scenario, "0");
    run.homed_and_placed();
    run.line("T2 M6");
    run.dialog.wait_state("Tool", None);
    run.touch_off();
    run.finish()
}

/// The lines two runs must have in common: the `T`, `U`, `A`, `P` and `R` lines by tag and value (not by tick, which the
/// message line does not carry), the `W` texts in order.
fn story(done: &Finished) -> (Vec<String>, Vec<String>) {
    let lines = done
        .rebased
        .iter()
        .filter(|line| matches!(tag(line), "T" | "U" | "A" | "P" | "R"))
        .map(|line| line.split_once(' ').unwrap().1.to_owned())
        .collect();
    (lines, w_texts(&done.rebased))
}

// ------------------------------------------------------------------------------------------------------------------
// Criterion 16 on the built simulator.
// ------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "criterion 16: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_the_first_mode_3_change_lists_the_firmwares_messages_in_the_dump_and_the_event_file() {
    let done = mode_3_change("c16-mode3", &scenario("tool-change-mode3"));
    // The whole list: the empty `[MSG:]` of the end of `$H`, then the reference (spec fact 6).
    let expected = ["", "Reference tool length offset established"];
    assert_eq!(done.dump["messages"], json!(expected));
    assert_eq!(done.dump["format_version"], 1);
    // Each `W` line is one `[MSG:` line of the wire, in wire order: the lines the sender read say the same.
    assert_eq!(w_texts(&done.raw), expected);
    assert_eq!(messages_of(&done.wire), expected);
    // The reference was established during the touch-off, before the change ended with `T 2`.
    let at = |pattern: &str| {
        done.raw
            .iter()
            .position(|line| line.contains(pattern))
            .unwrap_or_else(|| panic!("no {pattern}"))
    };
    assert!(at(" U 2") < at(" W Reference tool length offset established"));
    assert!(at(" W Reference tool length offset established") < at(" T 2"));
}

#[test]
#[ignore = "criterion 16: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_two_runs_one_under_load_have_the_same_messages_in_the_same_order() {
    let quiet = mode_3_change("c16-quiet", &scenario("tool-change-mode3"));
    let loaded = {
        let _load = Load::start(8);
        mode_3_change("c16-load", &scenario("tool-change-mode3"))
    };
    assert_eq!(quiet.dump["messages"], loaded.dump["messages"]);
    assert_eq!(story(&quiet), story(&loaded));
    assert_eq!(
        quiet.dump["states"].as_array().map(Vec::len),
        loaded.dump["states"].as_array().map(Vec::len)
    );
}

#[test]
#[ignore = "criterion 16: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_a_run_in_mode_0_or_4_has_no_w_line_and_no_messages() {
    for mode in ["0", "4"] {
        let scenario = scenario_with_mode(&format!("c16-mode{mode}"), mode);
        let mut run = Run::start(PREFIX, &format!("c16-mode{mode}"), &scenario, "0");
        run.homed_and_placed();
        // Mode 0 waits in `Tool` for `~`; mode 4 ignores `M6`.
        run.line("T2 M6");
        if mode == "0" {
            run.dialog.wait_state("Tool", None);
            run.dialog.raw(b"~");
        }
        run.dialog.wait_state("Idle", None);
        let done = run.finish();
        // The firmware printed its `[MSG:]` after `$H` all the same: the tap does not write it down.
        assert_eq!(messages_of(&done.wire), [""], "mode {mode}");
        assert!(w_texts(&done.raw).is_empty(), "mode {mode}");
        assert!(done.raw.iter().all(|line| tag(line) != "W"), "mode {mode}");
        assert!(
            done.dump.get("messages").is_none(),
            "mode {mode}: {}",
            done.dump
        );
    }
}

// ------------------------------------------------------------------------------------------------------------------
// The tap's rules for what it writes: one whole line per message, whatever the wire does.
// ------------------------------------------------------------------------------------------------------------------

/// A run in mode 1 that only sends program comments (`(msg, ...)` prints its text as `[MSG:...]` and needs no homing).
fn message_run(name: &str) -> Run {
    message_run_with_env(name, &[])
}

fn message_run_with_env(name: &str, env: &[(&str, &str)]) -> Run {
    Run::start_with_env(PREFIX, name, &scenario("tool-change-mode1"), "0", env)
}

#[test]
#[ignore = "criterion 16: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_a_message_in_several_writes_two_in_one_write_and_an_overlong_one_are_whole_lines() {
    // The simulator writes a wire line whole up to 1023 bytes; `MACHSIM_TAP_WIRE_CUT` makes it write pieces of 127 bytes as it once
    // did, so that the 150, 240 and 201-byte messages below are cut on the wire and must still be one whole `W` line each.
    let mut run = message_run_with_env("c16-shapes", &[("MACHSIM_TAP_WIRE_CUT", "127")]);
    let long = "x".repeat(150);
    let near_the_line_limit = "y".repeat(240);
    let at_the_limit = "z".repeat(200);
    let one_over = "u".repeat(201);
    let sent = [
        "(msg,hello)".to_owned(),
        format!("(msg,{long})"),
        format!("(msg,{near_the_line_limit})"),
        format!("(msg,{at_the_limit})"),
        format!("(msg,{one_over})"),
    ];
    // Two messages in one write, then the rest one by one.
    run.dialog.raw(b"(msg,first)\n(msg,second)\n");
    run.dialog.until_reply();
    run.dialog.until_reply();
    for line in &sent {
        run.line(line);
    }
    let done = run.finish();
    let expected: Vec<String> = [
        "first".to_owned(),
        "second".to_owned(),
        "hello".to_owned(),
        long,
        near_the_line_limit[..200].to_owned(), // longer than 200 bytes: cut at 200
        at_the_limit,
        one_over[..200].to_owned(),
    ]
    .into();
    assert_eq!(w_texts(&done.raw), expected[..]);
    // The wire carried the whole texts: the cut is the tap's.
    let wire = messages_of(&done.wire);
    assert_eq!(wire.len(), 7);
    assert_eq!(wire[3].len(), 150);
    assert_eq!(wire[4].len(), 240);
    assert_eq!(wire[6].len(), 201);
    assert_eq!(done.dump["messages"].as_array().unwrap().len(), 7);
    // An overlong text is cut, never dropped and never split: still exactly one line each.
    assert_eq!(done.raw.iter().filter(|line| tag(line) == "W").count(), 7);
}

#[test]
#[ignore = "criterion 16: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_bytes_that_are_not_text_cannot_break_the_event_file() {
    let mut run = message_run("c16-bytes");
    // 0xFF is no UTF-8; 0xC3 0xA4 is `a` with a diaeresis; the control byte 0x01 and the DEL 0x7F the firmware drops itself.
    run.dialog.raw(b"(msg,a\x01b\x7fc\xffd\xc3\xa4e)\n");
    run.dialog.until_reply();
    let done = run.finish();
    assert_eq!(w_texts(&done.raw), ["ac\u{fffd}d\u{e4}e"]);
    // The file is valid text and every line of it parses as the core reads it.
    let text = std::fs::read_to_string(&done.events_path).expect("valid UTF-8");
    machsim_core::parse_events(&text, machsim_core::ClockRate::GRBLHAL_SIM).unwrap();
    assert_eq!(done.dump["messages"], json!(["ac\u{fffd}d\u{e4}e"]));
}

#[test]
#[ignore = "criterion 16: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_a_fast_stream_of_messages_gives_one_line_each_in_order() {
    let mut run = message_run("c16-stream");
    let count = 300;
    let batch = (0..count).fold(String::new(), |batch, n| batch + &format!("(msg,n{n})\n"));
    run.dialog.raw(batch.as_bytes());
    for _ in 0..count {
        run.dialog.until_reply();
    }
    let done = run.finish();
    let expected: Vec<String> = (0..count).map(|n| format!("n{n}")).collect();
    assert_eq!(w_texts(&done.raw), expected);
    assert_eq!(messages_of(&done.wire), expected);
}

#[test]
#[ignore = "criterion 16: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_a_soft_reset_behind_a_message_leaves_a_line_for_every_whole_line_of_the_wire() {
    let mut run = message_run("c16-reset");
    run.line("$H");
    let long = "r".repeat(190);
    for round in 0..6 {
        // The message and the reset in one write: the firmware may be in the middle of writing the message when the reset comes.
        run.dialog.raw(format!("(msg,{long}{round})\n").as_bytes());
        run.dialog.raw(&[0x18]);
        run.dialog.quiet(Duration::from_millis(600));
    }
    let done = run.finish();
    // Whatever the reset cut off, every line of the wire that is a whole message has its `W` line, and no other has one.
    assert_eq!(w_texts(&done.raw), messages_of(&done.wire));
    assert_ne!(done.wire.len(), 0);
}

#[test]
#[ignore = "criterion 16: needs firmware/grblhal-sim/ (scripts/build_grblhal.sh) and cc"]
fn c16_the_taps_reader_of_the_wire_holds_for_cut_lines_and_bytes_that_are_not_text() {
    let out = Command::new("python3")
        .args(["-I", "tests/support/tap_wire_check.py"])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

// ------------------------------------------------------------------------------------------------------------------
// The default suite: the stand-in and the tap's readers.
// ------------------------------------------------------------------------------------------------------------------

fn stand_in_run(name: &str, scenario: &Path) -> (std::process::Output, PathBuf, PathBuf, PathBuf) {
    let dir = scratch_in(PREFIX, name);
    let (events, rebased, dump) = (
        dir.join("events.txt"),
        dir.join("rebased.txt"),
        dir.join("dump.json"),
    );
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .args(["--events", events.to_str().unwrap()])
        .args(["--rebased", rebased.to_str().unwrap()])
        .args(["--dump", dump.to_str().unwrap()])
        .args(["--scenario", scenario.to_str().unwrap()])
        .args(["--firmware", stand_in().to_str().unwrap()])
        .args(["--speed", "0"])
        .args([
            "--gcode",
            root()
                .join("tests/fixtures/tool-change-mode3.nc")
                .to_str()
                .unwrap(),
        ])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    (output, events, rebased, dump)
}

#[test]
fn c16_a_stand_in_run_in_mode_3_writes_the_w_line_and_the_dump_lists_it() {
    let (_, events, rebased, dump) = stand_in_run("stand-in-mode3", &scenario("tool-change-mode3"));
    let raw = read_lines(&events);
    // The stand-in's `$H` ends with `[MSG:]`, which the real firmware prints too; in mode 3 it is a `W` line.
    assert_eq!(w_texts(&raw), [""]);
    // The rebase tool keeps it, whole.
    assert_eq!(w_texts(&read_lines(&rebased)), [""]);
    let dump: Value = read_json(&dump);
    assert_eq!(dump["messages"], json!([""]));
    assert_eq!(dump["format_version"], 1);
}

#[test]
fn c16_a_stand_in_run_in_mode_0_has_no_w_line_and_no_messages_key() {
    let scenario = scenario_with_mode("stand-in-mode0-scenario", "0");
    let (_, events, rebased, dump) = stand_in_run("stand-in-mode0", &scenario);
    assert!(read_lines(&events).iter().all(|line| tag(line) != "W"));
    assert!(read_lines(&rebased).iter().all(|line| tag(line) != "W"));
    assert!(read_json(&dump).get("messages").is_none());
}
