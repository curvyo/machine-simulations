//! Black-box acceptance tests of spec kthx (`specs/kthx-test-harness-scenario-dump-faults/specification.md`), parts B and C,
//! criteria 15 to 28, for `machsim-ctl`. They start the binary and talk to it only through its command line, its stdout,
//! its stderr, its exit status, its TCP port, its pty, its control socket and the files it writes: the dump, the events
//! file and the `.received` file the stand-in writes next to it (every line the firmware got). Criteria that need the
//! built grblHAL Simulator are `#[ignore]` and named by criterion (`--run-ignored only`). Written from the specification
//! before the implementation was read.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value,
    clippy::float_cmp,
    clippy::cast_precision_loss
)]

#[macro_use]
#[path = "kbc_support/mod.rs"]
mod support;

use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;

use serde_json::Value;
use support::*;

// ---------------------------------------------------------------- criterion 15

#[test]
fn c15_an_error_fault_at_line_3_answers_error_3_and_the_firmware_never_gets_the_line() {
    let dir = scratch("c15");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"error\"\ncode = 3", 3)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    assert_eq!(sender.command("$111=4001"), vec!["ok"]);
    assert_eq!(sender.command("$112=3001"), vec!["error:3"]);
    let settings = sender.settings();
    assert_eq!(value(&settings, 110), 5001.0);
    assert_eq!(
        value(&settings, 112),
        3000.0,
        "line 3 must not reach the firmware: {settings:?}"
    );
    drop(sender);
    assert!(ctl.stop().success());
    let dump = ctl.dump_file();
    let entry = &dump["faults"][0];
    assert_eq!(entry["kind"], "error");
    assert_eq!(entry["fired"], true);
    assert_eq!(entry["effect"], "injected");
    assert_eq!(entry["line"], 3);
    let received = ctl.received();
    assert!(received.iter().any(|l| l == "$111=4001"), "{received:?}");
    assert!(
        !received.iter().any(|l| l.starts_with("$112=3001")),
        "{received:?}"
    );
}

// ---------------------------------------------------------------- criterion 16

#[test]
fn c16_a_drop_at_line_2_gives_4_bytes_then_closes_and_the_next_client_is_line_3() {
    let dir = scratch("c16");
    let faults = format!(
        "{}{}",
        fault("kind = \"drop\"\nbytes = 4", 2),
        fault("kind = \"error\"\ncode = 4", 4)
    );
    let scen = scenario_as(&dir, "s.toml", &with_settings(&faults));
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let address = ctl.tcp();
    let mut first = Sender::connect(address);
    assert_eq!(first.command("$110=5001"), vec!["ok"]);
    first.send("$111=4001\n");
    assert!(first.try_line().is_none(), "the broker closes the cable");
    drop(first);
    // The next client owns the machine; its first line is line 3, so its second line is line 4.
    let mut second = Sender::connect(address);
    let settings = second.settings();
    assert_eq!(
        value(&settings, 111),
        4000.0,
        "$111 keeps its value: {settings:?}"
    );
    assert_eq!(
        second.reply("$112=3002"),
        "error:4",
        "line 4 counts across the reconnect"
    );
    drop(second);
    assert!(ctl.stop().success());
    let received = ctl.received();
    assert!(
        received
            .iter()
            .any(|l| l.starts_with("$111") && l != "$111=4001"),
        "the firmware gets the first 4 bytes of line 2: {received:?}"
    );
    assert!(!received.iter().any(|l| l == "$111=4001"), "{received:?}");
    assert_eq!(ctl.dump_file()["lines"]["started"], 4);
}

// ---------------------------------------------------------------- criterion 17

/// A pty end of the sender side: reads and writes through the file, lines end in `\n`.
fn open_pty(path: &str) -> fs::File {
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap()
}

/// One line from a pty, without its line end; an error when the path has ended.
fn pty_line(file: &mut fs::File) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    let mut byte = [0_u8; 1];
    loop {
        if file.read(&mut byte)? == 0 {
            return Err(std::io::Error::other("end of file"));
        }
        if byte[0] == b'\n' {
            break;
        }
        bytes.push(byte[0]);
    }
    Ok(String::from_utf8_lossy(&bytes)
        .trim_end_matches('\r')
        .to_owned())
}

#[test]
fn c17_a_drop_on_a_pty_ends_the_old_path_and_prints_a_new_one_that_answers() {
    let dir = scratch("c17");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"drop\"\nbytes = 4", 2)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--pty"]);
    let first = ctl.pty();
    let mut old = open_pty(&first);
    old.write_all(b"$110=5001\n").unwrap();
    assert_eq!(pty_line(&mut old).unwrap(), "ok");
    old.write_all(b"$111=4001\n").unwrap();
    assert!(
        pty_line(&mut old).is_err(),
        "the sender's reads on the old path end"
    );
    let second = ctl.line();
    let second = second
        .strip_prefix("pty ")
        .unwrap_or_else(|| panic!("expected a second pty line, got {second:?}"))
        .to_owned();
    assert_ne!(second, first);
    let mut fresh = open_pty(&second);
    fresh.write_all(b"$I\n").unwrap();
    let mut reply = Vec::new();
    loop {
        let line = pty_line(&mut fresh).unwrap();
        let end = line == "ok";
        reply.push(line);
        if end {
            break;
        }
    }
    assert!(reply.iter().any(|l| l.starts_with("[VER:")), "{reply:?}");
    assert_eq!(ctl.dump_now()["transport"]["pty"], second);
    assert!(ctl.stop().success());
}

// ---------------------------------------------------------------- criterion 18

#[test]
fn c18_flip_bit_0_of_byte_0_makes_the_reply_to_line_2_nk_and_a_status_between_is_unchanged() {
    let dir = scratch("c18a");
    let fault_body = fault("kind = \"garble\"\nmode = \"flip\"\nbyte = 0\nbit = 0", 2);
    let scen = scenario_as(&dir, "s.toml", &with_settings(&fault_body));
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    sender.send("$111=4001\n");
    sender.send("?");
    let mut replies = Vec::new();
    while !replies.iter().any(|l| l == "nk") || !replies.iter().any(|l: &String| l.starts_with('<'))
    {
        replies.push(sender.line());
    }
    assert!(!replies.iter().any(|l| l == "ok"), "{replies:?}");
    let statuses: Vec<&String> = replies.iter().filter(|l| l.starts_with('<')).collect();
    assert_eq!(statuses.len(), 1, "{replies:?}");
    assert!(statuses[0].ends_with('>'), "{replies:?}");
    drop(sender);
    assert!(ctl.stop().success());
}

#[test]
fn c18_a_reply_truncated_to_1_byte_is_o_without_a_line_end_followed_by_the_next_reply() {
    let dir = scratch("c18b");
    let fault_body = fault("kind = \"garble\"\nmode = \"truncate\"\nbyte = 1", 2);
    let scen = scenario_as(&dir, "s.toml", &with_settings(&fault_body));
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    sender.send("$111=4001\n");
    sender.send("$112=3001\n");
    assert_eq!(
        sender.line(),
        "ook",
        "the reply to line 2 is o, the reply to line 3 follows it"
    );
    assert_eq!(sender.command("$110=5002"), vec!["ok"]);
    drop(sender);
    assert!(ctl.stop().success());
    let dump = ctl.dump_file();
    assert_eq!(dump["faults"][0]["fired"], true);
    assert_eq!(dump["faults"][0]["line"], 2);
}

// ---------------------------------------------------------------- criterion 19

#[test]
fn c19_stuck_at_line_4_swallows_lines_until_the_senders_reset_and_then_line_8_is_answered() {
    let dir = scratch("c19");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"stuck\"", 4)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    assert_eq!(sender.command("$111=4001"), vec!["ok"]);
    assert_eq!(sender.command("$112=3001"), vec!["ok"]);
    // Line 4 and line 5: no reply; the status query is still answered first.
    sender.send("$110=5002\n");
    assert!(sender.status().starts_with('<'));
    sender.send("$110=5003\n");
    assert!(sender.status().starts_with('<'));
    sender.raw(b"!");
    sender.raw(b"~");
    sender.raw(&[0x85]);
    assert!(sender.status().starts_with('<'));
    sender.raw(&[0x18]);
    let welcome = sender.until("GrblHAL");
    assert!(
        welcome.last().unwrap().starts_with("GrblHAL"),
        "{welcome:?}"
    );
    assert_eq!(sender.command("$112=3002"), vec!["ok"]);
    drop(sender);
    assert!(ctl.stop().success());
    let received = ctl.received();
    assert!(
        !received
            .iter()
            .any(|l| l == "$110=5002" || l == "$110=5003"),
        "{received:?}"
    );
    assert!(received.iter().any(|l| l == "$112=3002"), "{received:?}");
    let dump = ctl.dump_file();
    let entry = &dump["faults"][0];
    assert_eq!(entry["kind"], "stuck");
    assert_eq!(entry["fired"], true);
    assert_eq!(entry["line"], 4);
    assert!(
        entry["detail"].to_string().contains('2'),
        "the detail lists the 2 swallowed lines: {entry}"
    );
}

// ---------------------------------------------------------------- criterion 20

#[test]
fn c20_a_reset_at_line_5_sends_the_soft_reset_before_line_5_and_forwards_line_5_after_it() {
    let dir = scratch("c20");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"reset\"", 5)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    assert_eq!(sender.command("$111=4001"), vec!["ok"]);
    assert_eq!(sender.command("$112=3001"), vec!["ok"]);
    assert_eq!(sender.command("G1 X100 F300"), vec!["ok"]);
    sender.send("$112=3002\n");
    let answers = sender.until_reply();
    assert_eq!(answers.last().unwrap(), "ok", "{answers:?}");
    assert!(
        answers.iter().any(|l| l.starts_with("GrblHAL")),
        "{answers:?}"
    );
    drop(sender);
    assert!(ctl.stop().success());
    let received = ctl.received();
    let reset_at = received
        .iter()
        .position(|l| l == "0x18")
        .expect("a soft reset");
    let g1_at = received.iter().position(|l| l == "G1 X100 F300").unwrap();
    let line5_at = received.iter().position(|l| l == "$112=3002").unwrap();
    assert!(g1_at < reset_at && reset_at < line5_at, "{received:?}");
    let dump = ctl.dump_file();
    let entry = &dump["faults"][0];
    assert_eq!(entry["kind"], "reset");
    assert_eq!(entry["effect"], "firmware");
    assert_eq!(entry["fired"], true);
    assert_eq!(entry["line"], 5);
    // Whether the firmware raised an alarm is its own; any alarm in the dump is code 3.
    for alarm in dump["alarms"].as_array().unwrap() {
        assert_eq!(alarm["code"], 3, "{alarm}");
    }
}

// ---------------------------------------------------------------- criterion 21

/// Loads a scenario that must be refused: non-zero exit, nothing on stdout, one stderr line with the location, the
/// message naming `keyword`, and no firmware started.
fn refused(name: &str, body: &str, keyword: &str) {
    let dir = scratch(&format!("c21-{name}"));
    let scen = scenario_as(&dir, "s.toml", body);
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(argv![
            "run",
            "--events",
            text(&dir.join("events.txt")),
            "--scenario",
            text(&scen),
            "--dump",
            text(&dir.join("dump.json")),
            "--control",
            text(&dir.join("c.sock")),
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
    let line = stderr.lines().next().unwrap();
    // The file as given, then `:<line>:<column>: <message>` (where the line starts is checked by its own test).
    let (_, rest) = line
        .split_once(&format!("{}:", text(&scen)))
        .unwrap_or_else(|| panic!("{name}: {line:?} does not name the file"));
    let mut parts = rest.splitn(3, ':');
    let row = parts.next().unwrap();
    let column = parts.next().unwrap_or("");
    let message = parts.next().unwrap_or("");
    assert!(row.parse::<u32>().is_ok(), "{name}: {line:?}");
    assert!(column.parse::<u32>().is_ok(), "{name}: {line:?}");
    assert!(
        message.to_lowercase().contains(keyword),
        "{name}: message does not name {keyword:?}: {line:?}"
    );
    assert!(
        !dir.join("events.txt").exists(),
        "{name}: a firmware was started"
    );
    assert!(
        !received_path(&dir.join("events.txt")).exists(),
        "{name}: a firmware was started"
    );
}

/// Criterion 2 and 21 text: the one refusal line is `<file>:<line>:<column>: <message>`, so it starts with the file.
#[test]
fn c21_the_refusal_line_starts_with_the_file_as_the_spec_writes_it() {
    let dir = scratch("c21-prefix");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"explode\"\ncode = 3", 3)),
    );
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(argv![
            "run",
            "--events",
            text(&dir.join("events.txt")),
            "--scenario",
            text(&scen),
            "--tcp",
            "0"
        ])
        .current_dir(root())
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    // Every error of the command carries the `machsim-ctl: ` tool prefix (plan.md, parts A to C; the Part A tests strip it
    // the same way); the line after it is the `<file>:<line>:<column>: <message>` of the spec.
    let stderr = stderr.trim_start_matches("machsim-ctl: ");
    assert!(
        stderr.starts_with(&format!("{}:", text(&scen))),
        "the refusal line must be `<file>:<line>:<column>: <message>`, got {stderr:?}"
    );
}

#[test]
fn c21_each_bad_fault_table_is_refused_on_one_line_and_starts_no_firmware() {
    let error = "kind = \"error\"\ncode = 3";
    refused(
        "two-on-line-3",
        &with_settings(&format!("{}{}", fault(error, 3), fault(error, 3))),
        "line",
    );
    refused("line-zero", &with_settings(&fault(error, 0)), "line");
    refused(
        "two-triggers",
        &with_settings("\n[[fault]]\nkind = \"error\"\ncode = 3\nline = 3\ntime = 1.0\n"),
        "trigger",
    );
    refused(
        "no-trigger",
        &with_settings("\n[[fault]]\nkind = \"error\"\ncode = 3\n"),
        "trigger",
    );
    refused(
        "unknown-kind",
        &with_settings(&fault("kind = \"explode\"\ncode = 3", 3)),
        "kind",
    );
    refused(
        "garble-no-mode",
        &with_settings(&fault("kind = \"garble\"\nbyte = 0", 2)),
        "mode",
    );
}

// ---------------------------------------------------------------- criterion 22

#[test]
fn c22_a_fault_that_never_comes_is_listed_unfired_and_one_that_fired_does_not_fire_again() {
    let dir = scratch("c22");
    let faults = format!(
        "{}{}",
        fault("kind = \"error\"\ncode = 3", 2),
        fault("kind = \"error\"\ncode = 5", 50)
    );
    let scen = scenario_as(&dir, "s.toml", &with_settings(&faults));
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let address = ctl.tcp();
    let mut first = Sender::connect(address);
    assert_eq!(first.command("$110=5001"), vec!["ok"]);
    assert_eq!(first.reply("$111=4001"), "error:3");
    drop(first);
    let mut second = Sender::connect(address);
    for n in 3..=10 {
        assert_eq!(
            second.command(&format!("$112={}", 3000 + n)),
            vec!["ok"],
            "line {n}"
        );
    }
    drop(second);
    assert!(ctl.stop().success());
    let dump = ctl.dump_file();
    assert_eq!(dump["lines"]["started"], 10);
    assert_eq!(dump["faults"][0]["fired"], true);
    assert_eq!(dump["faults"][0]["line"], 2);
    assert_eq!(dump["faults"][1]["fired"], false);
    assert_eq!(dump["faults"][1]["line"], Value::Null);
}

// ---------------------------------------------------------------- criterion 23

/// One run of the transcript with one fault of each kind of part B. Returns the lines the sender got (status lines
/// left out) and the dump file's bytes.
fn transcript(dir: &Path, scen: &Path) -> (Vec<String>, Vec<u8>) {
    let mut ctl = Ctl::start(dir, scen, false, &["--tcp", "49761"]);
    let address = ctl.tcp();
    let mut replies = Vec::new();
    let mut first = Sender::connect(address);
    replies.extend(first.command("$110=5001")); // line 1: ok
    first.send("$111=4001\n");
    replies.push(first.line()); // line 2: error:3 (injected)
    first.send("$112=3001\n");
    replies.push(first.line()); // line 3: nk (garbled ok)
    first.send("$112=3002\n"); // line 4: the cable drops, nothing comes back
    assert!(first.try_line().is_none());
    drop(first);
    let mut second = Sender::connect(address);
    replies.extend(second.command("$$")); // line 5
    second.send("$112=3003\n"); // line 6: a reset before it
    replies.extend(second.until_reply());
    second.send("$112=3004\n"); // line 7: stuck
    let status = second.status();
    assert!(status.starts_with('<'));
    second.raw(&[0x18]);
    replies.extend(second.until("GrblHAL"));
    replies.extend(second.command("$112=3005")); // line 8
    drop(second);
    assert!(ctl.stop().success());
    (replies, fs::read(&ctl.dump).unwrap())
}

#[test]
fn c23_two_runs_of_one_transcript_give_the_same_bytes_and_the_same_dump() {
    let dir = scratch("c23");
    let faults = format!(
        "{}{}{}{}{}",
        fault("kind = \"error\"\ncode = 3", 2),
        fault("kind = \"garble\"\nmode = \"flip\"\nbyte = 0\nbit = 0", 3),
        fault("kind = \"drop\"\nbytes = 0", 4),
        fault("kind = \"reset\"", 6),
        fault("kind = \"stuck\"", 7)
    );
    let scen = scenario_as(&dir, "s.toml", &with_settings(&faults));
    let (first_bytes, first_dump) = transcript(&dir, &scen);
    let (second_bytes, second_dump) = transcript(&dir, &scen);
    assert!(
        first_bytes.iter().any(|l| l == "error:3"),
        "{first_bytes:?}"
    );
    assert!(first_bytes.iter().any(|l| l == "nk"), "{first_bytes:?}");
    assert!(
        first_bytes.iter().any(|l| l.starts_with("GrblHAL")),
        "{first_bytes:?}"
    );
    assert_eq!(first_bytes, second_bytes);
    assert_eq!(first_dump, second_dump);
}

// ---------------------------------------------------------------- criterion 24

#[test]
fn c24_a_reset_writes_the_dump_and_the_next_run_starts_from_the_scenario() {
    let dir = scratch("c24");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"error\"\ncode = 3", 3)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    assert_eq!(sender.command("G1 X20 F300"), vec!["ok"]);
    assert_eq!(sender.reply("$112=3001"), "error:3");
    let before = fs::metadata(&ctl.events).unwrap().len();
    let (status, _, stderr) = ctl.reset(None);
    assert!(status.success(), "{stderr}");
    let dumped = read_json(&ctl.dump);
    assert_eq!(dumped["reason"], "reset");
    assert!((dumped["position"]["x"].as_f64().unwrap() - 20.0).abs() < 0.001);
    assert!(
        fs::metadata(&ctl.events).unwrap().len() < before,
        "the event file holds the new run only"
    );
    sender.until("GrblHAL");
    let settings = sender.settings(); // line 1 of the new run
    assert_eq!(value(&settings, 110), 5000.0);
    assert!(sender.status().contains("MPos:0.000,0.000,0.000"));
    assert_eq!(sender.command("$112=3001"), vec!["ok"]); // line 2
    assert_eq!(sender.reply("$112=3002"), "error:3"); // line 3
    drop(sender);
    assert!(ctl.stop().success());
}

// ---------------------------------------------------------------- criterion 25

#[test]
fn c25_a_tcp_sender_connected_during_a_reset_stays_connected_and_stays_the_owner() {
    let dir = scratch("c25");
    let scen = scenario_as(&dir, "s.toml", &with_settings(""));
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let address = ctl.tcp();
    let mut owner = Sender::connect(address);
    assert_eq!(owner.command("$110=5001"), vec!["ok"]);
    let mut other = Sender::connect(address);
    ctl.reset_ok();
    let welcome = owner.until("GrblHAL");
    assert!(
        welcome.last().unwrap().starts_with("GrblHAL"),
        "{welcome:?}"
    );
    assert_eq!(
        owner.command("$110=5002"),
        vec!["ok"],
        "the owner still owns the machine"
    );
    assert_eq!(value(&owner.settings(), 110), 5002.0);
    other.send("$111=4002\n");
    let answer = other.line();
    assert!(
        answer.contains("busy"),
        "a non-owner is refused: {answer:?}"
    );
    assert_eq!(owner.command("$112=3001"), vec!["ok"]);
    drop(owner);
    assert!(ctl.stop().success());
}

// ---------------------------------------------------------------- criterion 26

#[test]
fn c26_reset_with_another_scenario_applies_it_and_an_invalid_one_changes_nothing() {
    let dir = scratch("c26");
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
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    let (status, _, stderr) = ctl.reset(Some(&other));
    assert!(status.success(), "{stderr}");
    sender.until("GrblHAL");
    assert_eq!(
        sender.reply("$112=3001"),
        "error:4",
        "the other scenario's fault at line 1"
    );
    let settings = sender.settings();
    assert_eq!(value(&settings, 110), 7000.0, "{settings:?}");

    let bad = scenario_as(&dir, "bad.toml", "format_version = 2\n");
    let before = fs::read(&ctl.events).unwrap();
    let (status, stdout, stderr) = ctl.reset(Some(&bad));
    assert!(!status.success(), "an invalid scenario refuses the reset");
    assert!(stdout.is_empty(), "{stdout:?}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 1, "{stderr:?}");
    assert!(
        lines[0].contains("bad.toml:") && lines[0].contains("format_version"),
        "{stderr:?}"
    );
    let settings = sender.settings();
    assert_eq!(
        value(&settings, 110),
        7000.0,
        "the running firmware is unchanged: {settings:?}"
    );
    assert_eq!(
        fs::read(&ctl.events).unwrap(),
        before,
        "the event file is unchanged"
    );
    drop(sender);
    assert!(ctl.stop().success());
}

// ---------------------------------------------------------------- criterion 27

#[test]
fn c27_the_senders_own_soft_reset_keeps_settings_fired_faults_and_the_line_count() {
    let dir = scratch("c27");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"error\"\ncode = 3", 3)),
    );
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    assert_eq!(sender.command("$111=4001"), vec!["ok"]);
    sender.raw(&[0x18]);
    sender.until("GrblHAL");
    assert_eq!(
        sender.reply("$112=3001"),
        "error:3",
        "line 3 counts across the sender's reset"
    );
    let settings = sender.settings();
    assert_eq!(value(&settings, 110), 5001.0, "{settings:?}");
    assert_eq!(value(&settings, 112), 3000.0, "{settings:?}");
    drop(sender);
    assert!(ctl.stop().success());
    let dump = ctl.dump_file();
    assert_eq!(dump["faults"][0]["fired"], true);
    assert_eq!(dump["faults"][0]["line"], 3);
    assert_eq!(dump["lines"]["started"], 4);
}

// ---------------------------------------------------------------- criterion 28

#[test]
fn c28_a_reset_while_a_move_runs_completes_and_twenty_in_a_row_keep_one_firmware() {
    let dir = scratch("c28");
    let scen = scenario_as(&dir, "s.toml", &with_settings(""));
    let mut ctl = Ctl::start(&dir, &scen, false, &["--tcp", "0"]);
    let pid = ctl.child.id();
    let before = reap::descendants(pid).len();
    let mut sender = Sender::connect(ctl.tcp());
    for _ in 0..20 {
        sender.send("G1 X100 F300\n");
        ctl.reset_ok();
        sender.until("GrblHAL");
    }
    assert_eq!(
        reap::descendants(pid).len(),
        before,
        "one firmware, no more"
    );
    assert!(sender.status().contains("MPos:0.000,0.000,0.000"));
    drop(sender);
    assert!(ctl.stop().success());
}

// ---------------------------------------------------------------- built simulator

#[test]
#[ignore = "needs the built grblHAL Simulator (nightly)"]
fn c24_the_built_simulator_resets_and_the_next_run_starts_from_the_scenario() {
    let dir = scratch("c24-real");
    let scen = scenario_as(
        &dir,
        "s.toml",
        &with_settings(&fault("kind = \"error\"\ncode = 3", 3)),
    );
    let mut ctl = Ctl::start(&dir, &scen, true, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$110=5001"), vec!["ok"]);
    assert_eq!(sender.command("G1 X20 F300"), vec!["ok"]);
    assert_eq!(sender.reply("$112=3001"), "error:3");
    let (status, _, stderr) = ctl.reset(None);
    assert!(status.success(), "{stderr}");
    assert_eq!(read_json(&ctl.dump)["reason"], "reset");
    sender.until("GrblHAL");
    assert_eq!(value(&sender.settings(), 110), 5000.0);
    assert!(sender.status().contains("MPos:0.000,0.000,0.000"));
    drop(sender);
    assert!(ctl.stop().success());
}

#[test]
#[ignore = "needs the built grblHAL Simulator (nightly)"]
fn c28_the_built_simulator_resets_while_it_moves_twenty_times() {
    let dir = scratch("c28-real");
    let scen = scenario_as(&dir, "s.toml", &with_settings(""));
    let mut ctl = Ctl::start(&dir, &scen, true, &["--tcp", "0"]);
    let pid = ctl.child.id();
    let before = reap::descendants(pid).len();
    let mut sender = Sender::connect(ctl.tcp());
    for _ in 0..20 {
        sender.send("G1 X100 F300\n");
        ctl.reset_ok();
        sender.until("GrblHAL");
    }
    assert_eq!(reap::descendants(pid).len(), before);
    drop(sender);
    assert!(ctl.stop().success());
}
