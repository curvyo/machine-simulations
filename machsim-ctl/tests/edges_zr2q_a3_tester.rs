//! Edge tests of zr2q part A-iii (`specs/zr2q-grblhal-tool-change-sequences/specification.md`, criteria 16 and 17), written
//! after the implementation diff was read: the text limits, the `]` and non-text bytes of a message, the moments before and
//! after `$341` is set, `$TPW` in the wrong place, soft resets inside a change, and the reader's refusals. The `e_` tests
//! that need the built grblHAL simulator are `#[ignore]`; the others read the event parser and the recorded fixtures.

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

use std::io::{BufRead, Read};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use kbc_support::*;
use machsim_core::{
    ClockRate, ParseErrorKind, decode_event_bytes, parse_event_file_cut_short, parse_events,
};
use serde_json::Value;

const HOMING: &[&str] = &[
    "$22=9", "$23=3", "$24=100", "$25=1000", "$26=25", "$27=1", "$130=300", "$131=200", "$132=100",
];
const WARNING: &str = "Warning: Perform a probe with $TPW first!";
const PRESS: &str = "Press cycle start to continue.";
const REFERENCE: &str = "Reference tool length offset established";
const FAILED: &str = "Probe failed, try again.";
const MESSAGE_LIMIT: usize = 200;

// ---------------------------------------------------------------- scenarios

/// A scenario for limits-setter-router with probe-tools, the homing settings, `$342=30`, the given `$341` line (or none)
/// and the given fault tables.
fn scenario_with(dir: &Path, mode: Option<u32>, faults: &str) -> PathBuf {
    let mut settings: Vec<String> = HOMING.iter().map(|s| format!("\"{s}\"")).collect();
    if let Some(mode) = mode {
        settings.push(format!("\"$341={mode}\""));
    }
    settings.push("\"$342=30\"".to_owned());
    let body = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"limits-setter-router\"\ntools = \"probe-tools\"\nsettings = [{}]\n{faults}",
        root().join("config").display(),
        settings.join(", ")
    );
    scenario_as(dir, "scenario.toml", &body)
}

fn input_fault(pin: &str, level: &str, line: u32) -> String {
    format!("\n[[fault]]\nkind = \"input\"\npin = \"{pin}\"\nlevel = \"{level}\"\nline = {line}\n")
}

// ---------------------------------------------------------------- load and wire

/// Busy loops that share the host while the guard lives; each runs under `timeout` and is reaped on drop.
struct Load(Vec<Child>);

impl Load {
    fn start(threads: usize) -> Load {
        Load(
            (0..threads)
                .map(|_| {
                    Command::new("timeout")
                        .args(["600", "sh", "-c", "while :; do :; done"])
                        .spawn()
                        .unwrap()
                })
                .collect(),
        )
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        for child in &mut self.0 {
            reap::kill_tree(child);
        }
    }
}

/// A TCP sender that keeps every line of the firmware (bytes that are not UTF-8 read as U+FFFD) and reads with its own
/// buffer, so a timed-out read keeps a half line.
struct Link {
    sender: Sender,
    pending: Vec<u8>,
    wire: Vec<String>,
}

impl Link {
    fn new(address: SocketAddr) -> Link {
        Link {
            sender: Sender::connect(address),
            pending: Vec::new(),
            wire: Vec::new(),
        }
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.sender.raw(bytes);
    }

    fn next_line(&mut self) -> Option<String> {
        loop {
            match self.sender.reader.read_until(b'\n', &mut self.pending) {
                Ok(0) | Err(_) => return None,
                Ok(_) if self.pending.ends_with(b"\n") => {
                    let line = String::from_utf8_lossy(&self.pending)
                        .trim_end_matches(['\r', '\n'])
                        .to_owned();
                    self.pending.clear();
                    self.wire.push(line.clone());
                    return Some(line);
                }
                Ok(_) => {}
            }
        }
    }

    fn line(&mut self) -> String {
        self.next_line()
            .expect("the connection closed or timed out")
    }

    fn until_reply(&mut self) -> Vec<String> {
        let mut all = Vec::new();
        loop {
            let line = self.line();
            let end = line == "ok" || line.starts_with("error:");
            all.push(line);
            if end {
                return all;
            }
        }
    }

    fn command(&mut self, line: &str) -> Vec<String> {
        self.sender.send(&format!("{line}\n"));
        self.until_reply()
    }

    fn reply(&mut self, line: &str) -> String {
        self.command(line).pop().unwrap()
    }

    fn until(&mut self, needle: &str) -> Vec<String> {
        let mut all = Vec::new();
        loop {
            let line = self.line();
            let done = line.contains(needle);
            all.push(line);
            if done {
                return all;
            }
        }
    }

    fn status(&mut self) -> String {
        self.raw(b"?");
        loop {
            let line = self.line();
            if line.starts_with('<') {
                return line;
            }
        }
    }

    fn wait_head(&mut self, state: &str) -> String {
        let end = Instant::now() + WITHIN;
        loop {
            let status = self.status();
            if head(&status) == state {
                return status;
            }
            assert!(
                Instant::now() < end,
                "waiting for {state}: last status {status}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Reads until the firmware has been silent for `quiet`.
    fn drain_for(&mut self, quiet: Duration) {
        self.sender
            .reader
            .get_ref()
            .set_read_timeout(Some(quiet))
            .unwrap();
        while self.next_line().is_some() {}
        self.sender
            .reader
            .get_ref()
            .set_read_timeout(Some(WITHIN))
            .unwrap();
    }
}

fn wire_messages(wire: &[String]) -> Vec<String> {
    wire.iter()
        .filter_map(|line| line.strip_prefix("[MSG:")?.strip_suffix(']'))
        .map(str::to_owned)
        .collect()
}

fn head(status: &str) -> String {
    status
        .trim_start_matches('<')
        .split('|')
        .next()
        .unwrap_or("")
        .to_owned()
}

fn w_lines(events: &[String]) -> Vec<(u64, String)> {
    events
        .iter()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ' ');
            let tick: u64 = parts.next()?.parse().ok()?;
            let tag = parts.next()?;
            (tag == "W").then(|| (tick, parts.next().unwrap_or("").to_owned()))
        })
        .collect()
}

fn w_texts(events: &[String]) -> Vec<String> {
    w_lines(events).into_iter().map(|(_, text)| text).collect()
}

fn dump_messages(dump: &Value) -> Vec<String> {
    dump.get("messages")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| {
            a.iter().map(|m| m.as_str().unwrap().to_owned()).collect()
        })
}

fn tool_events(events: &[String], tag: &str) -> usize {
    events
        .iter()
        .filter(|line| line.split(' ').nth(1) == Some(tag))
        .count()
}

fn prbs(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|line| {
            let body = line.strip_prefix("[PRB:")?.strip_suffix(']')?;
            Some(body.rsplit(':').next()?.to_owned())
        })
        .collect()
}

fn msg_line(text: &str) -> String {
    format!("(msg,{text})\n")
}

// ---------------------------------------------------------------- sessions

struct Out {
    events: Vec<String>,
    dump: Value,
    wire: Vec<String>,
}

/// One run of the built simulator with a TCP sender in mode `mode` (none: no `$341` line); `body` drives it. The run
/// ends after the firmware has been quiet, and the dump's messages must be the events' `W` texts.
fn session(
    name: &str,
    mode: Option<u32>,
    faults: &str,
    load: bool,
    body: impl FnOnce(&mut Link),
) -> Out {
    let dir = scratch_in("tester-zr2q-a3-edges", name);
    let scenario = scenario_with(&dir, mode, faults);
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0", "--speed", "0"]);
    let mut link = Link::new(ctl.tcp());
    let load_guard = load.then(|| Load::start(8));
    body(&mut link);
    link.drain_for(Duration::from_millis(300));
    drop(load_guard);
    ctl.stop();
    let out = Out {
        events: read_lines(&ctl.events),
        dump: ctl.dump_file(),
        wire: link.wire.clone(),
    };
    assert_eq!(
        dump_messages(&out.dump),
        w_texts(&out.events),
        "the dump's messages are not the W texts of the events"
    );
    out
}

fn home(link: &mut Link) {
    assert_eq!(link.reply("$H"), "ok");
    link.wait_head("Idle");
}

fn move_to(link: &mut Link, line: &str) {
    assert_eq!(link.reply(line), "ok", "{line}");
    link.wait_head("Idle");
}

/// `T<n> M6` with the built-in sender's answers for modes 1 to 3: the `Tool` state, 0xA3, `~`, `Idle`.
fn change_to(link: &mut Link, tool: u32) {
    assert_eq!(link.reply(&format!("T{tool} M6")), "ok");
    link.wait_head("Tool");
    link.raw(&[0xA3]);
    link.raw(b"~");
    link.wait_head("Idle");
}

// ---------------------------------------------------------------- the event reader (no firmware)

#[test]
fn e_parse_a_w_line_longer_than_200_bytes_is_refused() {
    let text = format!("100 W {}\n", "x".repeat(MESSAGE_LIMIT + 1));
    let err = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap_err();
    assert!(
        matches!(err.kind, ParseErrorKind::MessageTooLong { bytes } if bytes == MESSAGE_LIMIT + 1),
        "{err}"
    );
}

#[test]
fn e_parse_a_w_line_of_exactly_200_bytes_is_read() {
    let text = format!("100 W {}\n", "x".repeat(MESSAGE_LIMIT));
    let events = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap();
    assert_eq!(events.len(), 1);
}

#[test]
fn e_parse_a_w_text_with_a_control_character_is_refused() {
    for bad in [
        "a\u{1}b",
        "a\tb",
        "a\u{7f}b",
        "a\u{85}b",
        "a\u{2028}b",
        "a\u{2029}b",
    ] {
        let text = format!("100 W {bad}\n");
        let err = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap_err();
        assert!(
            matches!(err.kind, ParseErrorKind::MessageControl { .. }),
            "{bad:?}: {err}"
        );
    }
}

#[test]
fn e_parse_a_w_text_keeps_brackets_spaces_and_is_empty_without_text() {
    let text = "100 W a]b  \n100 W \n100 W\n100 W  lead\n";
    let events = parse_events(text, ClockRate::GRBLHAL_SIM).unwrap();
    let texts: Vec<String> = events
        .iter()
        .map(|e| match e {
            machsim_core::FirmwareEvent::Message { text, .. } => text.clone(),
            other => panic!("not a message: {other:?}"),
        })
        .collect();
    assert_eq!(texts, ["a]b  ", "", "", " lead"]);
}

#[test]
fn e_parse_a_w_tag_that_is_a_prefix_of_another_word_is_refused() {
    assert!(parse_events("100 Wx y\n", ClockRate::GRBLHAL_SIM).is_err());
}

// Corrected 2026-12-27 (lead decision, issue 55a3): this test first expected a W line without its end, cut inside its
// text, to be left out by the parser. A text cut at any byte is a valid text (`a pr` is as good a message as the whole
// one), so the parser cannot tell, and criterion 16's "(or, for the cut one, none)" is about what the simulator's tap
// writes (a message cut off by a soft reset gives no `W` line, covered by tests/support/tap_wire_check.py), not about
// what a reader makes of a file that stops in the middle of a line. The reader's contract is the one of
// `a_cut_short_file_may_end_with_a_message` in machsim-core: an unterminated last W line is a message.
#[test]
fn e_parse_an_event_file_ending_in_a_w_line_without_its_end_reads_it_as_a_message() {
    let text = "100 S 1 0\n200 W Warning: Perform a pr";
    let file = parse_event_file_cut_short(text, ClockRate::GRBLHAL_SIM).unwrap();
    assert_eq!(file.cut, None);
    assert!(
        file.events.iter().any(|e| matches!(
            e,
            machsim_core::FirmwareEvent::Message { text, .. } if text == "Warning: Perform a pr"
        )),
        "the last W line is not read"
    );
}

#[test]
fn e_bytes_that_are_not_utf8_read_as_replacement_characters() {
    let bytes = b"100 W a\xffb\n";
    let text = decode_event_bytes(bytes);
    let events = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap();
    match &events[0] {
        machsim_core::FirmwareEvent::Message { text, .. } => assert_eq!(text, "a\u{FFFD}b"),
        other => panic!("not a message: {other:?}"),
    }
}

#[test]
fn e_an_old_event_file_without_w_lines_parses_as_before() {
    let mut text = String::new();
    flate2::read::GzDecoder::new(
        std::fs::File::open(root().join("tests/fixtures/tool-change-probe-closed.events.txt.gz"))
            .unwrap(),
    )
    .read_to_string(&mut text)
    .unwrap();
    let file = parse_event_file_cut_short(&text, ClockRate::GRBLHAL_SIM).unwrap();
    assert_ne!(file.events.len(), 0);
    assert!(
        !file
            .events
            .iter()
            .any(|e| matches!(e, machsim_core::FirmwareEvent::Message { .. })),
        "an old file has a message"
    );
}

// ---------------------------------------------------------------- criterion 16 edges (real firmware, ignored)

#[test]
#[ignore = "needs the built grblHAL simulator (edge: 200 bytes are written whole, a 201st is cut)"]
fn e_a_message_of_exactly_200_bytes_is_written_whole() {
    let text = "y".repeat(MESSAGE_LIMIT);
    let run = session("e-200", Some(3), "", false, |link| {
        home(link);
        link.raw(msg_line(&text).as_bytes());
        assert_eq!(link.until_reply().last().unwrap(), "ok");
    });
    assert_eq!(w_texts(&run.events).last(), Some(&text));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a ] in the text stays in the text)"]
fn e_a_message_with_brackets_keeps_them() {
    let run = session("e-brackets", Some(3), "", false, |link| {
        home(link);
        link.raw(msg_line("a]b]").as_bytes());
        assert_eq!(link.until_reply().last().unwrap(), "ok");
    });
    assert_eq!(
        w_texts(&run.events).last().map(String::as_str),
        Some("a]b]")
    );
}

// Corrected 2026-12-27: this test first sent "Größe 5 µm ✓" and expected error:93. The firmware does not refuse such a text; it
// takes the bytes 0x80 to 0xBF as realtime commands wherever they stand, and the second byte of "ß" is 0x9F, the soft e-stop.
#[test]
#[ignore = "needs the built grblHAL simulator (edge, characterisation: the firmware drops the byte 0xB5 of a µ and keeps the ä; the W line is what the wire carried)"]
fn e_a_non_ascii_msg_loses_bytes_in_the_firmware_and_w_follows_the_wire() {
    let run = session("e-utf8", Some(3), "", false, |link| {
        home(link);
        link.raw(msg_line("5 µm ä").as_bytes());
        assert_eq!(link.until_reply().last().unwrap(), "ok");
    });
    assert_eq!(
        w_texts(&run.events),
        [String::new(), "5 \u{FFFD}m ä".to_owned()]
    );
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge, characterisation: the byte 0x9F of an ß in a (msg,) is the firmware's soft e-stop: the line is lost, no message, no W line)"]
fn e_an_eszett_in_a_msg_is_a_soft_e_stop_and_writes_no_w_line() {
    let run = session("e-eszett", Some(3), "", false, |link| {
        home(link);
        link.raw(msg_line("Maß").as_bytes());
        // The simulator sometimes takes the reset without the alarm and prints its banner instead
        // (https://github.com/curvyo/machine-simulations/issues/127), so either ends the wait.
        while !matches!(link.line(), line if line == "ALARM:10" || line.starts_with("GrblHAL")) {}
    });
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
    assert!(
        !w_texts(&run.events).iter().any(|t| t.contains("Ma")),
        "the message of the stopped line was written: {:?}",
        w_texts(&run.events)
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: an empty (msg,) prints nothing and writes no W line)"]
fn e_an_empty_msg_writes_no_w_line() {
    let run = session("e-empty", Some(3), "", false, |link| {
        home(link);
        let before = wire_messages(&link.wire).len();
        assert_eq!(link.reply("(msg,)"), "ok");
        link.drain_for(Duration::from_millis(200));
        assert_eq!(wire_messages(&link.wire).len(), before);
    });
    assert_eq!(w_texts(&run.events), [String::new()], "only the end of $H");
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a message before $341 is set gives none, one while it is 3 gives one, one after it is back at 0 gives none)"]
fn e_messages_before_during_and_after_341_writes_follow_the_setting() {
    let run = session("e-341-window", Some(0), "", false, |link| {
        assert_eq!(link.reply(&msg_line("before")), "ok");
        assert_eq!(link.reply("$341=3"), "ok");
        assert_eq!(link.reply(&msg_line("during")), "ok");
        assert_eq!(link.reply("$341=0"), "ok");
        assert_eq!(link.reply(&msg_line("after")), "ok");
    });
    assert_eq!(w_texts(&run.events), ["during".to_owned()]);
    assert_eq!(
        wire_messages(&run.wire),
        ["before", "during", "after"].map(str::to_owned)
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: $341=3 set by the sender itself, with no $341 in the scenario, writes W lines)"]
fn e_341_set_by_the_sender_itself_writes_w_lines() {
    let run = session("e-341-sender", None, "", false, |link| {
        assert_eq!(link.reply("$341=3"), "ok");
        assert_eq!(link.reply(&msg_line("by the sender")), "ok");
    });
    assert_eq!(w_texts(&run.events), ["by the sender".to_owned()]);
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a $TPW sent in Tool before 0xA3 gets no reply and no message)"]
fn e_a_tpw_before_0xa3_gets_no_reply_and_no_message() {
    let run = session("e-tpw-early", Some(1), "", false, |link| {
        home(link);
        move_to(link, "G90 G0 X100 Y60 Z-20");
        assert_eq!(link.reply("T2 M6"), "ok");
        link.wait_head("Tool");
        let before = wire_messages(&link.wire).len();
        link.raw(b"$TPW\n");
        link.drain_for(Duration::from_millis(500));
        assert_eq!(
            wire_messages(&link.wire).len(),
            before,
            "a message for the early $TPW"
        );
        link.raw(&[0xA3]);
        link.raw(b"~");
        assert!(link.status().starts_with("<Tool"));
    });
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
    assert!(w_texts(&run.events).contains(&WARNING.to_owned()));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: two $TPW in mode 2 both probe, each prints the prompt, W lines follow the wire)"]
fn e_tpw_twice_in_mode_2_probes_twice() {
    let run = session("e-tpw-twice", Some(2), "", false, |link| {
        home(link);
        move_to(link, "G90 G0 X100 Y60 Z-20");
        assert_eq!(link.reply("T2 M6"), "ok");
        link.wait_head("Tool");
        link.raw(&[0xA3]);
        link.raw(b"~");
        link.status();
        for _ in 0..2 {
            let lines = link.command("$TPW");
            assert_eq!(lines.last().unwrap(), "ok", "{lines:?}");
            let flags = prbs(&lines);
            assert!(
                !flags.is_empty() && flags.iter().all(|f| f == "1"),
                "{lines:?}"
            );
        }
        link.raw(b"~");
        link.wait_head("Idle");
    });
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
    assert!(w_texts(&run.events).iter().filter(|t| *t == PRESS).count() >= 2);
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: $TPW outside modes 1 and 2 (mode 3 in Tool, mode 0 in Tool) is refused, no probe, no message)"]
fn e_tpw_in_mode_3_and_in_mode_0_is_refused() {
    let run3 = session("e-tpw-m3", Some(3), "", false, |link| {
        home(link);
        assert_eq!(link.reply("T2 M6"), "ok");
        link.wait_head("Tool");
        link.raw(&[0xA3]);
        let lines = link.command("$TPW");
        assert!(lines.last().unwrap().starts_with("error:"), "{lines:?}");
        assert!(prbs(&lines).is_empty(), "{lines:?}");
        link.raw(b"~");
        link.wait_head("Idle");
    });
    assert_eq!(w_texts(&run3.events), wire_messages(&run3.wire));
    let run0 = session("e-tpw-m0", Some(0), "", false, |link| {
        home(link);
        assert_eq!(link.reply("T2 M6"), "ok");
        link.wait_head("Tool");
        link.raw(&[0xA3]);
        let lines = link.command("$TPW");
        assert!(lines.last().unwrap().starts_with("error:"), "{lines:?}");
        assert!(prbs(&lines).is_empty(), "{lines:?}");
        link.raw(b"~");
        link.wait_head("Idle");
    });
    assert!(w_texts(&run0.events).is_empty(), "mode 0 wrote W lines");
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a second ~ in Idle writes no second message)"]
fn e_a_second_tilde_writes_no_message() {
    let run = session("e-tilde2", Some(3), "", false, |link| {
        home(link);
        change_to(link, 2);
        let before = wire_messages(&link.wire).len();
        link.raw(b"~");
        link.drain_for(Duration::from_millis(300));
        assert_eq!(wire_messages(&link.wire).len(), before);
    });
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: T2 M6 with T2 already in the spindle does nothing, no W line, no second T)"]
fn e_t2_m6_with_t2_already_current_does_nothing() {
    let run = session("e-same-tool", Some(3), "", false, |link| {
        home(link);
        change_to(link, 2);
        let before = wire_messages(&link.wire).len();
        assert_eq!(link.reply("T2 M6"), "ok");
        link.drain_for(Duration::from_millis(300));
        assert_eq!(wire_messages(&link.wire).len(), before);
        assert!(link.status().starts_with("<Idle"));
    });
    assert_eq!(tool_events(&run.events, "T"), 1);
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: two changes in one program: Reference once, W lines equal the wire)"]
fn e_two_changes_in_one_program_give_reference_once() {
    let run = session("e-two", Some(3), "", false, |link| {
        home(link);
        move_to(link, "G90 G0 X100 Y60 Z-20");
        change_to(link, 2);
        change_to(link, 1);
    });
    let texts = w_texts(&run.events);
    assert_eq!(
        texts.iter().filter(|t| *t == REFERENCE).count(),
        1,
        "{texts:?}"
    );
    assert_eq!(texts, wire_messages(&run.wire));
    assert_eq!(tool_events(&run.events, "T"), 2);
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a soft reset in the middle of a mode 1 change: no T 2, W lines equal the wire)"]
fn e_soft_reset_in_the_middle_of_a_mode_1_change() {
    let run = session("e-reset-m1", Some(1), "", false, |link| {
        home(link);
        move_to(link, "G90 G0 X100 Y60 Z-20");
        assert_eq!(link.reply("T2 M6"), "ok");
        link.wait_head("Tool");
        link.raw(&[0xA3]);
        link.raw(b"~");
        link.status();
        link.raw(&[0x18]);
        link.until("Grbl");
        link.drain_for(Duration::from_millis(300));
    });
    assert_eq!(
        tool_events(&run.events, "T"),
        0,
        "T 2 after a reset in the change"
    );
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
    assert!(w_texts(&run.events).contains(&WARNING.to_owned()));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a soft reset in the middle of a mode 2 change: no T 2, W lines equal the wire)"]
fn e_soft_reset_in_the_middle_of_a_mode_2_change() {
    let run = session("e-reset-m2", Some(2), "", false, |link| {
        home(link);
        move_to(link, "G90 G0 X100 Y60 Z-20");
        assert_eq!(link.reply("T2 M6"), "ok");
        link.wait_head("Tool");
        link.raw(&[0xA3]);
        link.raw(b"~");
        link.status();
        link.raw(&[0x18]);
        link.until("Grbl");
        link.drain_for(Duration::from_millis(300));
    });
    assert_eq!(
        tool_events(&run.events, "T"),
        0,
        "T 2 after a reset in the change"
    );
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: an alarm in mode 2 with the probe forced on at the line before the change: ALARM:4 at $TPW, no prompt)"]
fn e_an_alarm_in_mode_2_with_the_probe_forced_on() {
    let faults = input_fault("probe", "on", 2);
    let run = session("e-alarm-m2", Some(2), &faults, false, |link| {
        home(link);
        move_to(link, "G90 G0 X100 Y60 Z-20");
        assert_eq!(link.reply("T2 M6"), "ok");
        link.wait_head("Tool");
        link.raw(&[0xA3]);
        link.raw(b"~");
        link.status();
        let lines = link.command("$TPW");
        assert!(
            lines.iter().any(|l| l == "ALARM:4") || lines.last().unwrap().starts_with("error:"),
            "{lines:?}"
        );
        link.wait_head("Alarm");
    });
    assert_eq!(
        run.dump["alarms"][0]["code"].as_u64(),
        Some(4),
        "{:?}",
        run.dump["alarms"]
    );
    assert!(
        !w_texts(&run.events).contains(&PRESS.to_owned()),
        "a prompt after the alarm"
    );
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a failed $TPW then a good one: Probe failed once, prompt once, W lines equal the wire)"]
fn e_a_failed_tpw_then_a_good_one_writes_the_texts_in_order() {
    let run = session("e-fail-good", Some(1), "", false, |link| {
        home(link);
        move_to(link, "G90 G0 X100 Y60 Z-20");
        assert_eq!(link.reply("T2 M6"), "ok");
        link.wait_head("Tool");
        link.raw(&[0xA3]);
        link.raw(b"~");
        link.status();
        assert_eq!(link.command("$TPW").last().unwrap(), "error:47");
        assert_eq!(
            link.command("$J=G90 G53 X250 Y150 F5000").last().unwrap(),
            "ok"
        );
        assert_eq!(link.command("$J=G90 G53 Z-40 F5000").last().unwrap(), "ok");
        link.wait_head("Tool");
        let lines = link.command("$TPW");
        assert_eq!(
            prbs(&lines).last().map(String::as_str),
            Some("1"),
            "{lines:?}"
        );
        link.raw(b"~");
        link.wait_head("Idle");
    });
    let texts = w_texts(&run.events);
    assert_eq!(
        texts.iter().filter(|t| *t == FAILED).count(),
        1,
        "{texts:?}"
    );
    assert_eq!(texts, wire_messages(&run.wire));
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: after a reset the dump's messages start empty again)"]
fn e_after_a_reset_the_messages_start_empty() {
    let dir = scratch_in("tester-zr2q-a3-edges", "e-reset-ctl");
    let scenario = scenario_with(&dir, Some(3), "");
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0", "--speed", "0"]);
    let mut link = Link::new(ctl.tcp());
    home(&mut link);
    change_to(&mut link, 2);
    assert_eq!(
        dump_messages(&ctl.dump_now()),
        ["", REFERENCE].map(str::to_owned)
    );
    ctl.reset_ok();
    let after = ctl.dump_now();
    assert!(
        dump_messages(&after).is_empty(),
        "messages after the reset: {:?}",
        after.get("messages")
    );
    ctl.stop();
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a message cut by a soft reset never becomes a W line of its own; 60 tries)"]
fn e_a_message_cut_by_a_soft_reset_never_becomes_a_w_line() {
    let mut sent: Vec<String> = Vec::new();
    let run = session("e-cut-loop", Some(3), "", false, |link| {
        home(link);
        for i in 0..60u32 {
            let text = format!("r{i:02}-{}", "x".repeat(150));
            sent.push(text.clone());
            link.raw(msg_line(&text).as_bytes());
            std::thread::sleep(Duration::from_millis(u64::from(i % 5)));
            link.raw(&[0x18]);
            link.until("Grbl");
            link.drain_for(Duration::from_millis(150));
        }
    });
    for text in w_texts(&run.events) {
        assert!(
            text.is_empty() || sent.contains(&text),
            "a W line that is no sent message: {text:?}"
        );
        assert!(
            !text.contains("GrblHAL"),
            "a welcome line became a message: {text:?}"
        );
    }
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
}

// ---------------------------------------------------------------- unhomed machine (real firmware, ignored)

#[test]
#[ignore = "needs the built grblHAL simulator (edge: the unhomed machine in mode 1 and 2 refuses the change: error, no Tool, no message)"]
fn e_the_unhomed_machine_in_modes_1_and_2_refuses_the_change() {
    for mode in [1, 2] {
        let run = session(
            &format!("e-unhomed-{mode}"),
            Some(mode),
            "",
            false,
            |link| {
                let reply = link.reply("T2 M6");
                assert!(reply.starts_with("error:"), "mode {mode}: {reply}");
                let status = link.status();
                assert!(
                    status.starts_with("<Idle") || status.starts_with("<Alarm"),
                    "mode {mode}: {status}"
                );
                assert!(!status.starts_with("<Tool"), "mode {mode}: {status}");
            },
        );
        assert!(w_texts(&run.events).is_empty(), "mode {mode} wrote W lines");
        assert_eq!(tool_events(&run.events, "T"), 0);
    }
}

// ---------------------------------------------------------------- a fast stream beside busy loops (real firmware, ignored)

#[test]
#[ignore = "needs the built grblHAL simulator (edge: messages written beside eight busy loops keep text and order)"]
fn e_messages_beside_busy_loops_keep_their_order() {
    let texts: Vec<String> = (0..60).map(|i| format!("b{i:02}")).collect();
    let run = session("e-load", Some(3), "", true, |link| {
        home(link);
        for chunk in texts.chunks(4) {
            let block: String = chunk.iter().map(|t| msg_line(t)).collect();
            link.raw(block.as_bytes());
            let mut oks = 0;
            while oks < chunk.len() {
                let line = link.line();
                assert!(!line.starts_with("error:"), "{line}");
                oks += usize::from(line == "ok");
            }
        }
    });
    let mut want = vec![String::new()];
    want.extend(texts);
    assert_eq!(w_texts(&run.events), want);
    assert_eq!(wire_messages(&run.wire), want);
}
