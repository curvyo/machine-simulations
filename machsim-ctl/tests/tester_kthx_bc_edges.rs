//! Edge tests of kthx parts B and C for `machsim-ctl`, written after the diff of the story was read: the line count
//! (CR LF, realtime bytes, the harness's own lines, pipelined lines), the fault stage (a fault at line 1, at a `$` line, at
//! a line the firmware refuses anyway, past the end of a short line), a `stuck` across a reconnect, a reset in a move,
//! malformed fault tables, and the reset's refusals and repeats. Black-box: the binary, its sockets, its files and the
//! stand-in's `.received` file only.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]

#[macro_use]
#[path = "kbc_support/mod.rs"]
mod support;

use std::fs;
use std::process::Command;

use support::*;

/// A refusal that must name the file and start no firmware. The prefix of the line is not checked here (its own test).
fn refused_edge(name: &str, body: &str) {
    let dir = scratch(&format!("edge-refused-{name}"));
    let scen = scenario_as(&dir, "s.toml", body);
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(argv![
            "run",
            "--events",
            text(&dir.join("events.txt")),
            "--scenario",
            text(&scen),
            "--firmware",
            text(&stand_in()),
            "--tcp",
            "0"
        ])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(!out.status.success(), "{name}: exit 0");
    assert!(out.stdout.is_empty(), "{name}: stdout {:?}", out.stdout);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{name}: {stderr:?}");
    assert!(
        stderr.contains(&format!("{}:", text(&scen))),
        "{name}: {stderr:?}"
    );
    assert!(
        !dir.join("events.txt").exists(),
        "{name}: a firmware was started"
    );
}

// ---------------------------------------------------------------- the fault stage

#[test]
fn e01_a_fault_at_line_1_answers_the_first_line_and_the_next_line_is_fine() {
    let dir = scratch("e01");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"error\"\ncode = 7", 1)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("$110=5001"), "error:7");
    assert_eq!(sender.command("$$").last().unwrap(), "ok");
    assert_eq!(
        value(&sender.settings(), 110),
        5000.0,
        "line 1 never reached the firmware"
    );
    drop(sender);
    assert!(ctl.stop().success());
    assert_eq!(ctl.dump_file()["faults"][0]["line"], 1);
}

#[test]
fn e02_a_fault_on_a_line_the_program_never_reaches_stays_unfired_at_the_largest_line() {
    let dir = scratch("e02");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"error\"\ncode = 3", 1_000_000)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    for n in 1..=3 {
        assert_eq!(sender.command(&format!("$112={}", 3000 + n)), vec!["ok"]);
    }
    drop(sender);
    assert!(ctl.stop().success());
    let dump = ctl.dump_file();
    assert_eq!(dump["faults"][0]["fired"], false);
    assert_eq!(dump["lines"]["started"], 3);
}

#[test]
fn e03_a_fault_at_a_dollar_line_replaces_the_settings_list_and_the_firmware_never_sees_it() {
    let dir = scratch("e03");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"error\"\ncode = 4", 2)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    assert_eq!(sender.command("$$"), vec!["error:4"]);
    drop(sender);
    assert!(ctl.stop().success());
    // The harness's own `$$` (the dump of the start and the end dump) reach the firmware; the sender's does not.
    let dollar_dollar = ctl.received().iter().filter(|l| *l == "$$").count();
    assert_eq!(dollar_dollar, 2, "{:?}", ctl.received());
    let dump = ctl.dump_file();
    assert_eq!(dump["faults"][0]["effect"], "injected");
    let started = dump["lines"]["started"].as_u64().unwrap();
    let forwarded = dump["lines"]["forwarded"].as_u64().unwrap();
    assert!(
        forwarded < started,
        "an injected error is not forwarded: {}",
        dump["lines"]
    );
}

#[test]
fn e04_an_injected_error_on_a_line_the_firmware_refuses_anyway_gives_the_injected_code() {
    let dir = scratch("e04");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"error\"\ncode = 4", 2)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    assert_eq!(
        sender.reply("$9999=1"),
        "error:4",
        "the injected code, not the firmware's error:53"
    );
    drop(sender);
    assert!(ctl.stop().success());
    assert!(
        !ctl.received().iter().any(|l| l == "$9999=1"),
        "{:?}",
        ctl.received()
    );
}

#[test]
fn e05_realtime_bytes_and_the_harnesss_own_lines_do_not_count_as_lines() {
    let dir = scratch("e05");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"error\"\ncode = 3", 2)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    assert!(sender.status().starts_with('<'));
    sender.raw(b"?");
    assert!(sender.status().starts_with('<'));
    // The harness's own dump lines (`?`, `$$`, `$#`, `$G`) between the sender's lines do not count either.
    let _ = ctl.dump_now();
    assert_eq!(
        sender.reply("$111=4001"),
        "error:3",
        "line 2 is still the second line of the sender"
    );
    drop(sender);
    assert!(ctl.stop().success());
}

#[test]
fn e06_a_carriage_return_line_feed_pair_is_one_line() {
    let dir = scratch("e06");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"error\"\ncode = 3", 2)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    sender.send("$110=5001\r\n");
    assert_eq!(sender.line(), "ok");
    sender.send("$111=4001\r\n");
    assert_eq!(
        sender.line(),
        "error:3",
        "the CR LF of line 1 is one line end, not two"
    );
    drop(sender);
    assert!(ctl.stop().success());
}

#[test]
fn e07_pipelined_lines_get_their_replies_in_order_around_an_injected_error() {
    let dir = scratch("e07");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"error\"\ncode = 3", 2)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    sender.send("$110=5001\n$111=4001\n$112=3001\n");
    assert_eq!(sender.line(), "ok");
    assert_eq!(sender.line(), "error:3");
    assert_eq!(sender.line(), "ok");
    let settings = sender.settings();
    assert_eq!(value(&settings, 111), 4000.0, "{settings:?}");
    assert_eq!(value(&settings, 112), 3001.0, "{settings:?}");
    drop(sender);
    assert!(ctl.stop().success());
}

#[test]
fn e08_a_garble_on_a_pipelined_line_2_changes_only_the_reply_of_line_2() {
    let dir = scratch("e08");
    let body = fault("kind = \"garble\"\nmode = \"flip\"\nbyte = 0\nbit = 0", 2);
    let scen = scenario_as(&dir, "s.toml", &with_settings(&body));
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    sender.send("$110=5001\n$111=4001\n$112=3001\n");
    assert_eq!(sender.line(), "ok");
    assert_eq!(sender.line(), "nk");
    assert_eq!(sender.line(), "ok");
    drop(sender);
    assert!(ctl.stop().success());
}

#[test]
fn e09_a_drop_with_more_bytes_than_the_line_still_closes_the_cable_at_its_end() {
    let dir = scratch("e09");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"drop\"\nbytes = 10", 1)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    sender.send("$$\n");
    let mut got = Vec::new();
    while let Some(line) = sender.try_line() {
        got.push(line);
        assert!(got.len() < 5, "the cable stays open: {got:?}");
    }
    assert!(!got.iter().any(|l| l.starts_with('$')), "{got:?}");
    assert!(ctl.stop().success());
    let dump = ctl.dump_file();
    assert_eq!(dump["faults"][0]["fired"], true);
    assert_eq!(dump["faults"][0]["effect"], "injected");
}

#[test]
fn e10_a_garble_truncated_to_0_bytes_leaves_one_reply_for_two_lines() {
    let dir = scratch("e10");
    let body = fault("kind = \"garble\"\nmode = \"truncate\"\nbyte = 0", 2);
    let scen = scenario_as(&dir, "s.toml", &with_settings(&body));
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    sender.send("$110=5001\n$111=4001\n$112=3001\n");
    assert_eq!(sender.line(), "ok", "line 1");
    assert_eq!(
        sender.line(),
        "ok",
        "line 3: line 2 has no bytes left of its reply"
    );
    assert_eq!(sender.command("$110=5002"), vec!["ok"]);
    drop(sender);
    assert!(ctl.stop().success());
}

#[test]
fn e11_an_error_code_of_255_is_answered_as_255() {
    let dir = scratch("e11");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"error\"\ncode = 255", 1)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("$110=5001"), "error:255");
    drop(sender);
    assert!(ctl.stop().success());
}

#[test]
fn e12_a_stuck_run_survives_a_disconnect_and_ends_only_with_the_senders_reset() {
    let dir = scratch("e12");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"stuck\"", 2)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let address = ctl.tcp();
    let mut first = Sender::connect(address);
    assert_eq!(first.command("$110=5001"), vec!["ok"]);
    first.send("$111=4001\n"); // line 2: swallowed
    drop(first);
    let mut second = Sender::connect(address);
    assert!(
        second.status().starts_with('<'),
        "still answered after a reconnect"
    );
    second.send("$112=3001\n"); // line 3: swallowed
    assert!(second.status().starts_with('<'));
    second.raw(&[0x18]);
    assert!(
        second
            .until("GrblHAL")
            .last()
            .unwrap()
            .starts_with("GrblHAL")
    );
    assert_eq!(
        second.command("$112=3002"),
        vec!["ok"],
        "line 4 is forwarded after the sender's reset"
    );
    drop(second);
    assert!(ctl.stop().success());
    let received = ctl.received();
    assert!(
        !received
            .iter()
            .any(|l| l == "$111=4001" || l == "$112=3001"),
        "{received:?}"
    );
    assert!(received.iter().any(|l| l == "$112=3002"), "{received:?}");
    let dump = ctl.dump_file();
    assert!(
        dump["faults"][0]["detail"].to_string().contains('2'),
        "{}",
        dump["faults"][0]
    );
}

#[test]
fn e13_a_reset_fault_in_the_middle_of_a_move_sends_the_reset_between_the_two_lines() {
    let dir = scratch("e13");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"reset\"", 3)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    assert_eq!(sender.command("G1 X100 F300"), vec!["ok"]);
    sender.send("$112=3001\n"); // line 3: the reset comes first, while the move may still run
    let answers = sender.until_reply();
    assert_eq!(answers.last().unwrap(), "ok", "{answers:?}");
    assert!(
        answers.iter().any(|l| l.starts_with("GrblHAL")),
        "{answers:?}"
    );
    drop(sender);
    assert!(ctl.stop().success());
    let received = ctl.received();
    let g1 = received.iter().position(|l| l == "G1 X100 F300").unwrap();
    let reset = received.iter().position(|l| l == "0x18").unwrap();
    let line3 = received.iter().position(|l| l == "$112=3001").unwrap();
    assert!(g1 < reset && reset < line3, "{received:?}");
}

#[test]
fn e14_a_reset_while_a_move_runs_twice_in_a_row_succeeds_both_times() {
    let dir = scratch("e14");
    let scen = scenario_as(&dir, "s.toml", &with_settings(""));
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    sender.send("G1 X100 F300\n");
    ctl.reset_ok();
    ctl.reset_ok();
    let welcomes = sender.until("GrblHAL");
    assert!(welcomes.last().unwrap().starts_with("GrblHAL"));
    assert!(sender.status().contains("MPos:0.000,0.000,0.000"));
    drop(sender);
    assert!(ctl.stop().success());
}

// ---------------------------------------------------------------- malformed fault tables

#[test]
fn e15_a_fault_table_without_a_kind_or_an_error_without_a_code_is_refused() {
    refused_edge(
        "no-kind",
        &with_settings("\n[[fault]]\ncode = 3\nline = 3\n"),
    );
    refused_edge(
        "error-no-code",
        &with_settings(&fault("kind = \"error\"", 3)),
    );
}

// ---------------------------------------------------------------- reset

#[test]
fn e16_a_reset_with_a_scenario_that_does_not_exist_is_refused_and_changes_nothing() {
    let dir = scratch("e16");
    let scen = scenario_as(&dir, "s.toml", &with_settings(""));
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    let before = fs::read(&ctl.events).unwrap();
    let missing = dir.join("does-not-exist.toml");
    let (status, stdout, stderr) = ctl.reset(Some(&missing));
    assert!(!status.success());
    assert!(stdout.is_empty(), "{stdout:?}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 1, "{stderr:?}");
    assert!(lines[0].contains("does-not-exist.toml"), "{stderr:?}");
    assert_eq!(
        value(&sender.settings(), 110),
        5001.0,
        "the running firmware is unchanged"
    );
    assert_eq!(
        fs::read(&ctl.events).unwrap(),
        before,
        "the event file is unchanged"
    );
    drop(sender);
    assert!(ctl.stop().success());
}

#[test]
fn e17_a_reset_without_a_running_instance_says_which_socket_it_cannot_reach() {
    let dir = scratch("e17");
    let missing = dir.join("missing.sock");
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(argv!["reset", "--control", text(&missing)])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
    assert!(stderr.contains("missing.sock"), "{stderr:?}");
}

#[test]
fn e18_an_outside_sender_connected_across_a_reset_is_still_refused_as_a_non_owner() {
    let dir = scratch("e18");
    let scen = scenario_as(&dir, "s.toml", &with_settings(""));
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let address = ctl.tcp();
    let mut owner = Sender::connect(address);
    assert_eq!(owner.command("$110=5001"), vec!["ok"]);
    let mut outside = Sender::connect(address);
    ctl.reset_ok();
    owner.until("GrblHAL");
    assert_eq!(
        owner.command("$112=3001"),
        vec!["ok"],
        "the owner keeps the machine"
    );
    outside.send("$111=4001\n");
    assert!(outside.line().contains("busy"));
    assert!(
        outside.try_line().is_none(),
        "the outside sender is then disconnected"
    );
    drop(owner);
    assert!(ctl.stop().success());
}

#[test]
fn e19_a_bare_reset_after_a_reset_with_a_scenario_starts_from_that_scenario() {
    let dir = scratch("e19");
    let start = scenario_as(&dir, "s.toml", &with_settings(""));
    let other = scenario_as(
        &dir,
        "other.toml",
        &format!(
            "format_version = 1\nsettings = [\"$110=7000\"]\n{}",
            fault("kind = \"error\"\ncode = 4", 1)
        ),
    );
    let mut ctl = Ctl::start(&dir, &start, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(
        sender.command("$110=5001"),
        vec!["ok"],
        "the sender owns the machine"
    );
    let (status, _, stderr) = ctl.reset(Some(&other));
    assert!(status.success(), "{stderr}");
    sender.until("GrblHAL");
    let (status, _, stderr) = ctl.reset(None);
    assert!(status.success(), "{stderr}");
    sender.until("GrblHAL");
    assert_eq!(
        sender.reply("$112=3001"),
        "error:4",
        "the other scenario's fault is still armed"
    );
    assert_eq!(value(&sender.settings(), 110), 7000.0);
    drop(sender);
    assert!(ctl.stop().success());
}

#[test]
fn e20_after_a_reset_the_owner_gets_the_welcome_line_and_no_reply_of_the_harness_before_it() {
    let dir = scratch("e20");
    let scen = scenario_as(&dir, "s.toml", &with_settings(""));
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    ctl.reset_ok();
    let lines = sender.until("GrblHAL");
    let (welcome, before) = lines.split_last().unwrap();
    assert!(welcome.starts_with("GrblHAL"), "{lines:?}");
    // The harness's own `?` and settings replies of the restart are not for the sender (the rule of criterion 10).
    let leaked: Vec<&String> = before
        .iter()
        .filter(|l| {
            !l.is_empty()
                && (l.starts_with('<')
                    || l.starts_with('$')
                    || l.starts_with("ok")
                    || l.starts_with("error:"))
        })
        .collect();
    assert!(
        leaked.is_empty(),
        "replies of the harness reached the owner before the welcome line: {lines:?}"
    );
    drop(sender);
    assert!(ctl.stop().success());
}
