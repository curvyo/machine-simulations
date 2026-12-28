//! Black-box acceptance tests of zr2q part A-iii (`specs/zr2q-grblhal-tool-change-sequences/specification.md`, criteria 16
//! and 17, and the A-iii part of 26, with `adrs.md`), written from the specification before the implementation was read.
//! The real-firmware tests are `#[ignore]` and need `scripts/build_grblhal.sh`; the `d` tests read the recorded fixtures of
//! the real firmware and need nothing else.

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
use serde_json::Value;

/// Tolerance of a position in mm (one step is 0.004 mm on limits-setter-router).
const MM: f64 = 0.02;

/// The homing settings of tests/fixtures/scenarios/limits-home.toml.
const HOMING: &[&str] = &[
    "$22=9", "$23=3", "$24=100", "$25=1000", "$26=25", "$27=1", "$130=300", "$131=200", "$132=100",
];

/// The setter of limits-setter-router in mm (its pad's X and Y).
const SETTER: [f64; 2] = [250.0, 150.0];

/// The firmware's texts of the modes 1 and 2 (`messages.c`), read from this build on 2026-12-27.
const WARNING: &str = "Warning: Perform a probe with $TPW first!";
const PRESS: &str = "Press cycle start to continue.";
const REMOVE: &str = "Remove any touch plate and press cycle start to continue.";
const FAILED: &str = "Probe failed, try again.";
const REFERENCE: &str = "Reference tool length offset established";

/// The text limit of a `W` line in bytes (criterion 16: cut, no marker).
const MESSAGE_LIMIT: usize = 200;

// ---------------------------------------------------------------- scenarios and load

/// A scenario for limits-setter-router with probe-tools, `$341=<mode>` and `$342=30` (the probe search ends 30 mm below
/// its start), and the given fault tables.
fn scenario(dir: &Path, mode: u32) -> PathBuf {
    let mut settings: Vec<String> = HOMING.iter().map(|s| format!("\"{s}\"")).collect();
    settings.push(format!("\"$341={mode}\""));
    settings.push("\"$342=30\"".to_owned());
    let body = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"limits-setter-router\"\ntools = \"probe-tools\"\nsettings = [{}]\n",
        root().join("config").display(),
        settings.join(", ")
    );
    scenario_as(dir, "scenario.toml", &body)
}

/// Busy loops that share the host while the guard lives; each runs under `timeout` and is reaped on drop, also when the
/// test panics.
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

// ---------------------------------------------------------------- the wire

/// A TCP sender that keeps every line the firmware wrote, in the order it read them (bytes that are not UTF-8 read as
/// U+FFFD). It reads with its own buffer, so a timed-out read keeps the bytes of a half line.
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

    /// The next line of the firmware, or `None` when the connection closed or nothing came within the read timeout.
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

    /// Lines up to and including the next `ok` or `error:<n>`.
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

    /// One line sent, and every line up to its `ok` or `error:<n>`.
    fn command(&mut self, line: &str) -> Vec<String> {
        self.sender.send(&format!("{line}\n"));
        self.until_reply()
    }

    /// The last line of the reply to `line`.
    fn reply(&mut self, line: &str) -> String {
        self.command(line).pop().unwrap()
    }

    /// Lines up to and including the first one that contains `needle`.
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

    /// A `?` and its status line; the lines read meanwhile stay in `wire`.
    fn status(&mut self) -> String {
        self.raw(b"?");
        loop {
            let line = self.line();
            if line.starts_with('<') {
                return line;
            }
        }
    }

    /// Polls `?` until the state word is `state`; returns that status.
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

    /// Polls `?` until the machine stands at the target (`MPos` within the tolerance); returns that status.
    fn wait_at(&mut self, target: [f64; 3]) -> String {
        let end = Instant::now() + WITHIN;
        loop {
            let status = self.status();
            if near(mpos(&status), target) {
                return status;
            }
            assert!(
                Instant::now() < end,
                "waiting for {target:?}: last status {status}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Reads until the firmware has been silent for 300 ms (the end of what it prints).
    fn drain(&mut self) {
        self.sender
            .reader
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        while self.next_line().is_some() {}
        self.sender
            .reader
            .get_ref()
            .set_read_timeout(Some(WITHIN))
            .unwrap();
    }
}

/// The texts of the `[MSG:...]` lines of the wire, in wire order (`[MSG:]` is the empty text).
fn wire_messages(wire: &[String]) -> Vec<String> {
    wire.iter()
        .filter_map(|line| line.strip_prefix("[MSG:")?.strip_suffix(']'))
        .map(str::to_owned)
        .collect()
}

// ---------------------------------------------------------------- status, `$#`, events and dumps

fn head(status: &str) -> String {
    status
        .trim_start_matches('<')
        .split('|')
        .next()
        .unwrap_or("")
        .to_owned()
}

/// The `MPos:` of a status line in mm.
fn mpos(status: &str) -> [f64; 3] {
    let v = status
        .split('|')
        .find_map(|part| part.strip_prefix("MPos:"))
        .unwrap_or_else(|| panic!("no MPos in {status}"));
    let n: Vec<f64> = v
        .trim_end_matches('>')
        .split(',')
        .map(|x| x.parse().unwrap())
        .collect();
    [n[0], n[1], n[2]]
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= MM)
}

/// Every `[PRB:x,y,z:flag]` line of `lines`: the position and the flag.
fn prbs(lines: &[String]) -> Vec<([f64; 3], String)> {
    lines
        .iter()
        .filter_map(|line| {
            let body = line.strip_prefix("[PRB:")?.strip_suffix(']')?;
            let mut parts = body.split(':');
            let xyz: Vec<f64> = parts
                .next()?
                .split(',')
                .map(|v| v.parse().unwrap())
                .collect();
            Some(([xyz[0], xyz[1], xyz[2]], parts.next()?.to_owned()))
        })
        .collect()
}

/// The `[G59.3:x,y,z]` line of `$#` in mm.
fn g59_3(lines: &[String]) -> [f64; 3] {
    let line = lines
        .iter()
        .find(|l| l.starts_with("[G59.3:"))
        .expect("no [G59.3:] in $#");
    let v: Vec<f64> = line
        .trim_start_matches("[G59.3:")
        .trim_end_matches(']')
        .split(',')
        .map(|x| x.parse().unwrap())
        .collect();
    [v[0], v[1], v[2]]
}

/// The texts of the `W` lines of an event file with their ticks, in file order.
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

/// The dump's `messages` (empty when the key is left out).
fn dump_messages(dump: &Value) -> Vec<String> {
    dump.get("messages")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| {
            a.iter().map(|m| m.as_str().unwrap().to_owned()).collect()
        })
}

fn owned(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|t| (*t).to_owned()).collect()
}

/// The events of the tool change tags (`T`, `U`, `A`, `W`) without their ticks, in file order.
fn tagged(events: &[String]) -> Vec<String> {
    events
        .iter()
        .filter_map(|line| {
            let f: Vec<&str> = line.splitn(3, ' ').collect();
            (f.len() >= 2 && ["U", "A", "T", "W"].contains(&f[1])).then(|| f[1..].join(" "))
        })
        .collect()
}

// ---------------------------------------------------------------- sessions

/// What a session leaves: the event lines and the dump of the end, and every line the firmware wrote.
struct Out {
    events: Vec<String>,
    dump: Value,
    wire: Vec<String>,
}

/// One run of the built simulator with a TCP sender in mode `mode`; `body` drives it. Beside eight busy loops when
/// `load` is set. The session drains the firmware's last lines and ends the run.
fn session(name: &str, mode: u32, load: bool, body: impl FnOnce(&mut Link)) -> Out {
    let dir = scratch_in("tester-zr2q-a3", name);
    let scenario = scenario(&dir, mode);
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0", "--speed", "0"]);
    let mut link = Link::new(ctl.tcp());
    let load_guard = load.then(|| Load::start(8));
    body(&mut link);
    link.drain();
    drop(load_guard);
    ctl.stop();
    Out {
        events: read_lines(&ctl.events),
        dump: ctl.dump_file(),
        wire: link.wire.clone(),
    }
}

/// The things two runs of one script must agree on (spec zr2q, "Two runs"): the texts and order of the messages, the `T`,
/// `U` and `A` lines in their own order, the steps and the end position. The `W` lines are compared as texts: where a
/// message on the same tick as a `T` line falls in the file is not part of the claim.
fn fingerprint(run: &Out) -> Value {
    let events: Vec<String> = tagged(&run.events)
        .into_iter()
        .filter(|l| !l.starts_with("W "))
        .collect();
    serde_json::json!({
        "wire": wire_messages(&run.wire),
        "w": w_texts(&run.events),
        "tagged": events,
        "steps": run.dump["steps"].clone(),
        "end": run.dump["position"].clone(),
    })
}

fn home(link: &mut Link) {
    assert_eq!(link.reply("$H"), "ok");
    link.wait_head("Idle");
}

fn move_to(link: &mut Link, line: &str) {
    assert_eq!(link.reply(line), "ok", "{line}");
    link.wait_head("Idle");
}

/// The end of a tool change of mode 1 to 3 by the built-in sender's answers: 0xA3, then `~`, then `Idle`.
fn touch_off_and_return(link: &mut Link) {
    link.raw(&[0xA3]);
    link.raw(b"~");
    link.wait_head("Idle");
}

// ---------------------------------------------------------------- criterion 16: the firmware's messages in the events

/// Criterion 3's change: the homing, the move, `T2 M6`, the touch-off and the return. It is the same in both runs of
/// criterion 16.
fn mode3_change(name: &str, load: bool) -> Out {
    session(name, 3, load, |link| {
        home(link);
        move_to(link, "G90 G0 X100 Y60 Z-20");
        assert_eq!(link.reply("T2 M6"), "ok");
        link.wait_head("Tool");
        touch_off_and_return(link);
    })
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 16: the messages of the first mode 3 change are exactly the firmware's)"]
fn c16_first_change_messages_are_the_firmwares_and_w_lines_equal_them() {
    let run = mode3_change("c16-first", false);
    let want = owned(&["", REFERENCE]);
    assert_eq!(wire_messages(&run.wire), want, "the wire");
    assert_eq!(dump_messages(&run.dump), want, "the dump");
    assert_eq!(w_texts(&run.events), want, "the W lines");
    assert_eq!(run.dump["format_version"], 1);
    let ticks: Vec<u64> = w_lines(&run.events).iter().map(|w| w.0).collect();
    assert!(ticks.windows(2).all(|p| p[0] <= p[1]), "W ticks: {ticks:?}");
    assert_eq!(
        tagged(&run.events).iter().filter(|l| *l == "T 2").count(),
        1
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 16: two runs, one beside eight busy loops, give the same messages and order)"]
fn c16_two_runs_one_under_load_give_the_same_messages_and_order() {
    let first = mode3_change("c16-two-a", false);
    let second = mode3_change("c16-two-b", true);
    assert_eq!(fingerprint(&first), fingerprint(&second));
    assert_eq!(wire_messages(&second.wire), owned(&["", REFERENCE]));
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 16: a run with $341=0 writes no W line and no messages)"]
fn c16_a_mode_0_run_has_no_w_lines_and_no_messages() {
    let run = session("c16-mode0", 0, false, |link| {
        home(link);
        move_to(link, "G90 G0 X100 Y60 Z-20");
        assert_eq!(link.reply("T2 M6"), "ok");
        link.wait_head("Tool");
        link.raw(b"~");
        link.wait_head("Idle");
    });
    assert!(w_lines(&run.events).is_empty(), "W lines: {:?}", run.events);
    assert!(
        dump_messages(&run.dump).is_empty(),
        "{:?}",
        run.dump.get("messages")
    );
}

/// A `(msg, ...)` line that the firmware prints as `[MSG:text]` (the text is the line's own).
fn msg_line(text: &str) -> String {
    format!("(msg,{text})\n")
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 16: two messages in one write give two whole W lines, in order)"]
fn c16_two_messages_in_one_write_give_two_w_lines() {
    let run = session("c16-one-write", 3, false, |link| {
        home(link);
        link.raw(format!("{}{}", msg_line("one"), msg_line("two")).as_bytes());
        assert_eq!(link.until_reply().last().map(String::as_str), Some("ok"));
        assert_eq!(link.until_reply().last().map(String::as_str), Some("ok"));
    });
    let texts = w_texts(&run.events);
    assert_eq!(texts.len(), 3, "{texts:?}");
    assert_eq!(&texts[1..], &owned(&["one", "two"])[..]);
    assert_eq!(texts, wire_messages(&run.wire));
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 16: a message written in several pieces gives one whole W line)"]
fn c16_a_message_in_several_writes_gives_one_w_line() {
    let run = session("c16-pieces", 3, false, |link| {
        home(link);
        link.raw(b"(msg,part ");
        std::thread::sleep(Duration::from_millis(150));
        link.raw(b"one)\n");
        assert_eq!(link.until_reply().last().map(String::as_str), Some("ok"));
    });
    assert_eq!(w_texts(&run.events), owned(&["", "part one"]));
    assert_eq!(wire_messages(&run.wire), owned(&["", "part one"]));
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 16: a fast stream of 300 messages gives 300 whole W lines in order)"]
fn c16_a_fast_stream_of_300_messages_gives_300_w_lines_in_order() {
    let texts: Vec<String> = (0..300).map(|i| format!("s{i:03}")).collect();
    let run = session("c16-stream", 3, false, |link| {
        home(link);
        for chunk in texts.chunks(8) {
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
    let mut want = owned(&[""]);
    want.extend(texts);
    assert_eq!(w_texts(&run.events), want);
    assert_eq!(wire_messages(&run.wire), want);
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 16: a text over the limit is cut at 200 bytes with no marker)"]
fn c16_a_text_over_the_limit_is_cut_at_200_bytes() {
    let long = "x".repeat(220);
    let run = session("c16-long", 3, false, |link| {
        home(link);
        link.raw(msg_line(&long).as_bytes());
        assert_eq!(link.until_reply().last().map(String::as_str), Some("ok"));
    });
    let texts = w_texts(&run.events);
    assert_eq!(
        texts.last().map(String::as_str),
        Some(&long[..MESSAGE_LIMIT])
    );
    assert_eq!(
        wire_messages(&run.wire).last().map(String::as_str),
        Some(long.as_str())
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 16: a byte that is not text is written as U+FFFD, never as a broken line)"]
fn c16_bytes_that_are_not_text_are_written_whole_and_valid() {
    let run = session("c16-bytes", 3, false, |link| {
        home(link);
        link.raw(b"(msg,a\xffb)\n");
        assert_eq!(link.until_reply().last().map(String::as_str), Some("ok"));
    });
    let texts = w_texts(&run.events);
    let last = texts.last().expect("no W line").clone();
    assert_eq!(
        Some(&last),
        wire_messages(&run.wire).last(),
        "W line and wire differ"
    );
    assert!(last.starts_with('a') && last.ends_with('b'), "{last:?}");
    assert!(!last.chars().any(char::is_control), "{last:?}");
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 16: a message cut by a soft reset gives no W line)"]
fn c16_a_message_cut_by_a_soft_reset_gives_no_w_line() {
    let run = session("c16-reset", 3, false, |link| {
        home(link);
        link.raw(b"(msg,cut");
        std::thread::sleep(Duration::from_millis(200));
        link.raw(&[0x18]);
        link.until("Grbl");
        assert_eq!(link.reply(&msg_line("after").replace('\n', "")), "ok");
    });
    assert!(
        !w_texts(&run.events).iter().any(|t| t.contains("cut")),
        "W lines: {:?}",
        run.events
    );
    assert_eq!(
        w_texts(&run.events).last().map(String::as_str),
        Some("after")
    );
}

// ---------------------------------------------------------------- criterion 17: the modes 1 and 2 by a test sender

/// Mode 2 from criterion 17: the early `~` warns, `$TPW` probes and prompts, the final `~` returns and `T 2` follows.
/// The machine stands at the G59.3 position from the `M6` on.
fn mode2_change(name: &str, load: bool) -> Out {
    session(name, 2, load, |link| {
        home(link);
        move_to(link, "G90 G0 X100 Y60 Z-20");
        let g59 = g59_3(&link.command("$#"));
        assert_eq!(link.reply("T2 M6"), "ok");
        let status = link.wait_head("Tool");
        assert!(
            near(mpos(&status), g59),
            "mode 2 stands at G59.3 {g59:?}: {status}"
        );
        link.raw(&[0xA3]);
        link.raw(b"~");
        let status = link.status();
        assert_eq!(
            head(&status),
            "Tool",
            "the early ~ ended the change: {status}"
        );
        // The firmware answers a `?` that comes with the `~` in one pass before the state machine prints its warning (a controller's
        // main loop does the same), so the warning may follow the status: ask again until it is on the wire.
        let end = std::time::Instant::now() + WITHIN;
        while !wire_messages(&link.wire).contains(&WARNING.to_owned()) {
            assert!(std::time::Instant::now() < end, "no warning on the wire");
            std::thread::sleep(Duration::from_millis(10));
            link.status();
        }
        let lines = link.command("$TPW");
        assert_eq!(lines.last().map(String::as_str), Some("ok"), "{lines:?}");
        let probes = prbs(&lines);
        assert!(!probes.is_empty(), "no [PRB:] for $TPW: {lines:?}");
        assert_eq!(probes.last().unwrap().1, "1", "{lines:?}");
        assert!(lines.contains(&format!("[MSG:{PRESS}]")), "{lines:?}");
        let status = link.status();
        assert_eq!(head(&status), "Tool", "{status}");
        link.raw(b"~");
        link.wait_head("Idle");
    })
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 17: mode 2 warns on the early ~, probes, prompts, returns and T 2 follows)"]
fn c17_mode2_warns_probes_prompts_then_returns_and_t2_follows() {
    let run = mode2_change("c17-mode2", false);
    assert_eq!(
        wire_messages(&run.wire),
        owned(&["", WARNING, PRESS, ""]),
        "the firmware's messages of mode 2"
    );
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
    assert_eq!(run.dump["tool"].as_u64(), Some(2));
    assert_eq!(
        tagged(&run.events).iter().filter(|l| *l == "T 2").count(),
        1
    );
    assert!(
        near(mpos_of_dump(&run.dump), [100.0, 60.0, -20.0]),
        "{:?}",
        run.dump["position"]
    );
}

fn mpos_of_dump(dump: &Value) -> [f64; 3] {
    [
        dump["position"]["x"].as_f64().unwrap(),
        dump["position"]["y"].as_f64().unwrap(),
        dump["position"]["z"].as_f64().unwrap(),
    ]
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 17: two runs of mode 2, one beside eight busy loops, are equal)"]
fn c17_mode2_two_runs_one_beside_busy_loops_are_equal() {
    let first = mode2_change("c17-mode2-a", false);
    let second = mode2_change("c17-mode2-b", true);
    assert_eq!(fingerprint(&first), fingerprint(&second));
}

/// Mode 1 from criterion 17 as the recorded run has it: a `$TPW` that touches nothing at X 100 Y 60, then the jogs to the
/// setter (the Z of the failed probe stays), a `$TPW` that touches, the prompt, the `~` that returns.
fn mode1_change(name: &str, load: bool) -> Out {
    session(name, 1, load, |link| {
        home(link);
        move_to(link, "G90 G0 X100 Y60 Z-20");
        assert_eq!(link.reply("T2 M6"), "ok");
        link.wait_head("Tool");
        link.raw(&[0xA3]);
        link.raw(b"~");
        let status = link.status();
        assert_eq!(head(&status), "Tool", "{status}");
        let failed = link.command("$TPW");
        assert_eq!(
            failed.last().map(String::as_str),
            Some("error:47"),
            "{failed:?}"
        );
        assert_eq!(prbs(&failed).last().unwrap().1, "0", "{failed:?}");
        assert!(failed.contains(&format!("[MSG:{FAILED}]")), "{failed:?}");
        let status = link.status();
        assert_eq!(head(&status), "Tool", "{status}");
        assert_eq!(
            link.command("$J=G90 G53 X250 Y150 F5000")
                .last()
                .map(String::as_str),
            Some("ok")
        );
        assert_eq!(
            link.command("$J=G90 G53 Z-40 F5000")
                .last()
                .map(String::as_str),
            Some("ok")
        );
        link.wait_at([SETTER[0], SETTER[1], -40.0]);
        // The jog ends in the state Jog until the core has seen its cycle end; a `$TPW` sent while the status still says Jog (with
        // the machine at the target) starts the probe beside the end of the jog, and the firmware ends the probe with it (`Probe
        // failed`). A sender waits for the state the change stands in again.
        let status = link.wait_head("Tool");
        assert!(
            near(mpos(&status), [SETTER[0], SETTER[1], -40.0]),
            "{status}"
        );
        let lines = link.command("$TPW");
        assert_eq!(lines.last().map(String::as_str), Some("ok"), "{lines:?}");
        assert_eq!(prbs(&lines).last().unwrap().1, "1", "{lines:?}");
        assert!(lines.contains(&format!("[MSG:{REMOVE}]")), "{lines:?}");
        link.raw(b"~");
        link.wait_head("Idle");
    })
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 17: mode 1, the failed and the good $TPW, the prompt, the return and T 2)"]
fn c17_mode1_failed_and_good_tpw_prompt_then_returns_and_t2_follows() {
    let run = mode1_change("c17-mode1", false);
    assert_eq!(
        wire_messages(&run.wire),
        owned(&["", WARNING, FAILED, REMOVE, ""]),
        "the firmware's messages of mode 1"
    );
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
    assert_eq!(run.dump["tool"].as_u64(), Some(2));
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 17: two runs of mode 1, one beside eight busy loops, are equal)"]
fn c17_mode1_two_runs_one_beside_busy_loops_are_equal() {
    let first = mode1_change("c17-mode1-a", false);
    let second = mode1_change("c17-mode1-b", true);
    assert_eq!(fingerprint(&first), fingerprint(&second));
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 17: a $TPW that touches nothing is characterised: PRB flag 0, error:47, Tool, and a ~ warns again)"]
fn c17_a_tpw_that_touches_nothing_keeps_tool_and_a_tilde_warns_again() {
    let run = session("c17-nothing", 1, false, |link| {
        home(link);
        move_to(link, "G90 G0 X100 Y60 Z-20");
        assert_eq!(link.reply("T2 M6"), "ok");
        link.wait_head("Tool");
        link.raw(&[0xA3]);
        link.raw(b"~");
        link.status();
        let failed = link.command("$TPW");
        assert_eq!(
            failed.last().map(String::as_str),
            Some("error:47"),
            "{failed:?}"
        );
        assert_eq!(prbs(&failed).last().unwrap().1, "0", "{failed:?}");
        let status = link.status();
        assert_eq!(head(&status), "Tool", "{status}");
        link.raw(b"~");
        let status = link.status();
        assert_eq!(head(&status), "Tool", "{status}");
    });
    assert_eq!(
        wire_messages(&run.wire),
        owned(&["", WARNING, FAILED, WARNING]),
        "the messages of a failed $TPW and a second ~"
    );
    assert_eq!(w_texts(&run.events), wire_messages(&run.wire));
    assert!(
        tagged(&run.events).iter().all(|l| l != "T 2"),
        "T 2 after a failed touch-off"
    );
}

// ---------------------------------------------------------------- recorded runs of the real firmware (default suite)

/// The lines of a gzipped fixture of the real firmware's event file.
fn recorded_events(name: &str) -> Vec<String> {
    let path = root().join(format!("tests/fixtures/{name}.events.txt.gz"));
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    text.lines().map(str::to_owned).collect()
}

fn recorded_dump(name: &str) -> Value {
    read_json(&root().join(format!("tests/fixtures/{name}.dump.json")))
}

#[test]
fn d16_recorded_mode3_w_lines_are_the_dumps_messages_and_the_firmwares_texts() {
    let events = recorded_events("tool-change-mode3");
    let dump = recorded_dump("tool-change-mode3");
    let want = owned(&["", REFERENCE]);
    assert_eq!(w_texts(&events), want);
    assert_eq!(dump_messages(&dump), want);
    assert_eq!(dump["format_version"], 1);
}

#[test]
fn d16_recorded_manual_runs_have_no_w_lines() {
    for name in ["tool-length", "tool-length-fixed", "tool-length-t2-35.5"] {
        let events = recorded_events(name);
        assert!(w_lines(&events).is_empty(), "{name} has W lines");
    }
}

#[test]
fn d17_recorded_mode1_w_lines_are_the_firmwares_texts_in_order() {
    let events = recorded_events("tool-change-mode1");
    let dump = recorded_dump("tool-change-mode1");
    let want = owned(&["", WARNING, FAILED, REMOVE, ""]);
    assert_eq!(w_texts(&events), want);
    assert_eq!(dump_messages(&dump), want);
    let ticks: Vec<u64> = w_lines(&events).iter().map(|w| w.0).collect();
    assert!(ticks.windows(2).all(|p| p[0] <= p[1]), "W ticks: {ticks:?}");
}

#[test]
fn d17_recorded_mode2_w_lines_are_the_firmwares_texts_in_order() {
    let events = recorded_events("tool-change-mode2");
    let dump = recorded_dump("tool-change-mode2");
    let want = owned(&["", WARNING, PRESS, ""]);
    assert_eq!(w_texts(&events), want);
    assert_eq!(dump_messages(&dump), want);
}
