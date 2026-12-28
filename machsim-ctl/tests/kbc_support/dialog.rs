//! A test sender that keeps every line the firmware wrote, in the order it read them (spec zr2q part A-iii): the wire a
//! message is compared with, a run of the built simulator with a TCP sender, and a guard for busy loops that always ends them.

#![allow(dead_code, unused_imports, clippy::unwrap_used, clippy::expect_used)]

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{Ctl, Sender, WITHIN, read_lines, root, scratch_in, text};

/// The firmware's own tool-change acknowledgement (`CMD_TOOL_ACK`, `grbl.h:157`).
pub const TOOL_ACK: u8 = 0xA3;

/// The lines of the firmware, read through `try_line`: every one is kept in `wire`.
pub struct Dialog {
    pub sender: Sender,
    /// Every line read so far (a line end removed; bytes that are not UTF-8 read as U+FFFD).
    pub wire: Vec<String>,
    pending: Vec<u8>,
}

impl Dialog {
    pub fn new(sender: Sender) -> Dialog {
        Dialog {
            sender,
            wire: Vec::new(),
            pending: Vec::new(),
        }
    }

    pub fn raw(&mut self, bytes: &[u8]) {
        self.sender.raw(bytes);
    }

    /// The next line, or `None` when nothing came within the read timeout (a half line stays for the next call).
    pub fn try_line(&mut self) -> Option<String> {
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

    pub fn line(&mut self) -> String {
        self.try_line().expect("the connection closed or timed out")
    }

    /// Lines up to and including the next `ok` or `error:<n>`.
    pub fn until_reply(&mut self) -> Vec<String> {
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
    pub fn command(&mut self, line: &str) -> Vec<String> {
        self.sender.send(&format!("{line}\n"));
        self.until_reply()
    }

    /// Lines up to and including the first one that contains `needle`.
    pub fn until(&mut self, needle: &str) -> Vec<String> {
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

    /// A bare `?` and its status line; every other line read meanwhile stays in `wire` and is returned with it.
    pub fn status(&mut self) -> String {
        self.sender.raw(b"?");
        loop {
            let line = self.line();
            if line.starts_with('<') {
                return line;
            }
        }
    }

    /// Polls `?` until the state word is `state` (and, when given, `MPos:` is `at`); returns that status.
    pub fn wait_state(&mut self, state: &str, at: Option<&str>) -> String {
        let end = Instant::now() + WITHIN;
        loop {
            let status = self.status();
            if status.starts_with(&format!("<{state}"))
                && at.is_none_or(|at| status.contains(&format!("MPos:{at}|")))
            {
                return status;
            }
            assert!(
                Instant::now() < end,
                "no {state} at {at:?}: last status {status}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Reads until the firmware has been silent for `quiet`; returns what came.
    pub fn quiet(&mut self, quiet: Duration) -> Vec<String> {
        self.sender
            .reader
            .get_ref()
            .set_read_timeout(Some(quiet))
            .unwrap();
        let mut all = Vec::new();
        while let Some(line) = self.try_line() {
            all.push(line);
        }
        self.sender
            .reader
            .get_ref()
            .set_read_timeout(Some(WITHIN))
            .unwrap();
        all
    }

    /// The texts of the `[MSG:...]` lines read so far, in the order of the wire: a line is a message when it starts with
    /// `[MSG:` and ends with `]`.
    pub fn messages(&self) -> Vec<String> {
        messages_of(&self.wire)
    }
}

pub fn messages_of(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|line| line.strip_prefix("[MSG:")?.strip_suffix(']'))
        .map(str::to_owned)
        .collect()
}

/// The texts of the `W` lines of an event file, in file order.
pub fn w_texts(events: &[String]) -> Vec<String> {
    events
        .iter()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ' ');
            let (_, tag, text) = (parts.next()?, parts.next()?, parts.next().unwrap_or(""));
            (tag == "W").then(|| text.to_owned())
        })
        .collect()
}

/// The position an `MPos:` field of a status line says.
pub fn mpos(status: &str) -> String {
    status
        .split('|')
        .find_map(|part| part.strip_prefix("MPos:"))
        .unwrap()
        .to_owned()
}

/// One run of the built simulator with a TCP sender.
pub struct Run {
    pub ctl: Ctl,
    pub dialog: Dialog,
    pub rebased: PathBuf,
}

/// What a finished run left: the rebased and the raw event lines, and the dump of the end.
pub struct Finished {
    pub rebased: Vec<String>,
    pub raw: Vec<String>,
    pub dump: Value,
    pub wire: Vec<String>,
    /// The raw event file.
    pub events_path: PathBuf,
}

impl Run {
    pub fn start(prefix: &str, name: &str, scenario: &Path, speed: &str) -> Run {
        Run::start_with_env(prefix, name, scenario, speed, &[])
    }

    /// As `start`, with environment variables for the simulator (the test hooks of the tap).
    pub fn start_with_env(
        prefix: &str,
        name: &str,
        scenario: &Path,
        speed: &str,
        env: &[(&str, &str)],
    ) -> Run {
        let dir = scratch_in(prefix, name);
        let rebased = dir.join("rebased.txt");
        let args = [
            "--tcp",
            "0",
            "--speed",
            speed,
            "--rebased",
            rebased.to_str().unwrap(),
        ];
        let ctl = Ctl::start_with_env(&dir, scenario, true, &args, env);
        let dialog = Dialog::new(Sender::connect(ctl.tcp()));
        Run {
            ctl,
            dialog,
            rebased,
        }
    }

    /// A line that must be answered `ok`.
    pub fn line(&mut self, line: &str) {
        let reply = self.dialog.command(line);
        assert_eq!(
            reply.last().map(String::as_str),
            Some("ok"),
            "{line}: {reply:?}"
        );
    }

    /// `$H`, then a move to X 100, Y 60, Z -20.
    pub fn homed_and_placed(&mut self) {
        self.line("$H");
        self.line("G90 G0 X100 Y60 Z-20");
    }

    /// The end of a tool change the way the built-in senders do it for `$341=3`: 0xA3, `~`, and the wait for `Idle`.
    pub fn touch_off(&mut self) {
        self.dialog.raw(&[TOOL_ACK]);
        self.dialog.raw(b"~");
        self.dialog.wait_state("Idle", None);
    }

    /// Ends the run (the dump of the end, the files read after it).
    pub fn finish(mut self) -> Finished {
        let dump = self.ctl.dump_now();
        self.dialog.raw(&[0x06]);
        self.ctl.stop();
        Finished {
            rebased: read_lines(&self.rebased),
            raw: read_lines(&self.ctl.events),
            dump,
            wire: self.dialog.wire.clone(),
            events_path: self.ctl.events.clone(),
        }
    }
}

/// Busy loops that share the host while the guard lives; every one runs under `timeout` and is killed and reaped when the
/// guard is dropped, also when the test panics.
pub struct Load(Vec<Child>);

impl Load {
    pub fn start(threads: usize) -> Load {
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
            super::reap::kill_tree(child);
        }
    }
}
