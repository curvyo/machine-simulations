//! Acceptance tests of spec kthx parts B and C (`specs/kthx-test-harness-scenario-dump-faults/specification.md`, criteria
//! 15 to 28) for `machsim-ctl`: wire faults at a line and `reset`. The gate runs them against
//! `tests/stand-in/grblhal_stand_in.py`; the tests that need the built simulator are `#[ignore]` (run with `--run-ignored
//! only`) and name the criterion. Expected values are the spec's, written by hand. A sender here polls with the bare `?`,
//! waits for the end position before it trusts a move, and no test depends on host timing: it waits for bytes, not for time.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

#[path = "../../tests/support/reap.rs"]
mod reap;

const WITHIN: Duration = Duration::from_secs(90);
const SETTINGS: &str =
    "job = \"probe-demo\"\nsettings = [\"$110=5000\", \"$111=4000\", \"$112=3000\"]\n";
const WELCOME: &str = "GrblHAL 1.1f ['$' or '$HELP' for help]";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// An empty directory below the target directory; the socket in it must fit the 107 bytes of a socket path.
fn scratch(name: &str) -> PathBuf {
    assert!(
        name.len() <= 14,
        "{name} would make the socket path too long"
    );
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("kb-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes `scenario.toml` in `dir`: the settings of criterion 1 and `faults` (`[[fault]]` tables).
fn scenario(dir: &Path, faults: &str) -> PathBuf {
    let path = dir.join("scenario.toml");
    std::fs::write(&path, format!("format_version = 1\n{SETTINGS}\n{faults}")).unwrap();
    path
}

fn fault(kind_and_keys: &str, line: u32) -> String {
    format!("[[fault]]\nline = {line}\n{kind_and_keys}\n\n")
}

/// A running `machsim-ctl run` with a control socket and a dump file. Dropping it kills the command and what it started.
struct Ctl {
    child: Child,
    out: BufReader<ChildStdout>,
    dir: PathBuf,
    events: PathBuf,
    real: bool,
}

impl Ctl {
    fn start(dir: &Path, scenario: &Path, real: bool, extra: &[&str]) -> Ctl {
        let events = dir.join("e.txt");
        let mut command = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"));
        command
            .args(["run", "--events"])
            .arg(&events)
            .arg("--scenario")
            .arg(scenario)
            .arg("--dump")
            .arg(dir.join("d.json"))
            .arg("--control")
            .arg(dir.join("c.sock"));
        if !real {
            command
                .arg("--firmware")
                .arg(root().join("tests/stand-in/grblhal_stand_in.py"));
        }
        let mut child = command
            .args(extra)
            // Run directories land here, so that a test can count them.
            .env("TMPDIR", dir)
            .current_dir(root())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Ctl {
            child,
            out,
            dir: dir.to_path_buf(),
            events,
            real,
        }
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        line.trim_end_matches(['\r', '\n']).to_owned()
    }

    fn address(&mut self) -> SocketAddr {
        let line = self.line();
        line.strip_prefix("tcp ")
            .unwrap_or_else(|| panic!("not a tcp line: {line:?}"))
            .parse()
            .unwrap()
    }

    fn control(&self) -> PathBuf {
        self.dir.join("c.sock")
    }

    /// `machsim-ctl <command> --control c.sock <extra>`.
    fn tool(&self, command: &str, extra: &[&Path]) -> (ExitStatus, String, String) {
        let mut tool = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"));
        tool.arg(command).arg("--control").arg(self.control());
        for path in extra {
            tool.arg("--scenario").arg(path);
        }
        let output = tool.current_dir(root()).output().unwrap();
        (
            output.status,
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    }

    fn dump(&self) -> Value {
        let (status, out, err) = self.tool("dump", &[]);
        assert!(status.success(), "{err}");
        serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"))
    }

    fn reset(&self, scenario: Option<&Path>) -> (ExitStatus, String, String) {
        let extra: Vec<&Path> = scenario.into_iter().collect();
        self.tool("reset", &extra)
    }

    /// What the stand-in was sent, line by line (a soft reset is the line `0x18`).
    fn received(&self) -> Vec<String> {
        let text = std::fs::read_to_string(format!("{}.received", self.events.display()))
            .unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    /// Ends the run with SIGTERM and returns its exit status.
    fn finish(&mut self) -> ExitStatus {
        let pid = self.child.id().to_string();
        assert!(
            Command::new("kill")
                .args(["-TERM", &pid])
                .status()
                .unwrap()
                .success()
        );
        let end = Instant::now() + WITHIN;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < end, "machsim-ctl did not end");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Ctl {
    fn drop(&mut self) {
        reap::kill_tree(&mut self.child);
        drop(Command::new("pkill").arg("-f").arg(&self.events).status());
        let _ = self.real;
    }
}

/// A TCP sender: the lines it sent and the replies, with the `ok` handshake.
struct Sender {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
    trace: Vec<String>,
}

impl Sender {
    fn connect(address: SocketAddr) -> Sender {
        let writer = TcpStream::connect(address).unwrap();
        writer
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let reader = BufReader::new(writer.try_clone().unwrap());
        Sender {
            writer,
            reader,
            trace: Vec::new(),
        }
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.trace.push(format!("> {bytes:?}"));
        self.writer.write_all(bytes).unwrap();
    }

    /// The next line (without its end); `None` when the connection ended.
    fn next_line(&mut self) -> Option<String> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) | Err(_) => {
                self.trace.push("< (end)".to_owned());
                None
            }
            Ok(_) => {
                self.trace.push(format!("< {}", line.trim_end()));
                Some(line.trim_end_matches(['\r', '\n']).to_owned())
            }
        }
    }

    fn read_line(&mut self) -> String {
        match self.next_line() {
            Some(line) => line,
            None => panic!("connection ended; trace:\n{}", self.trace.join("\n")),
        }
    }

    /// Sends one line; returns the reply lines up to and including the `ok` or `error:` line.
    fn send(&mut self, text: &str) -> Vec<String> {
        self.raw(format!("{text}\n").as_bytes());
        let mut reply = Vec::new();
        loop {
            let line = self.read_line();
            let last = line == "ok" || line.starts_with("error:");
            reply.push(line);
            if last {
                return reply;
            }
        }
    }

    /// The last line of the reply: `ok`, `error:<n>`, or whatever a fault made of it.
    fn answer(&mut self, text: &str) -> String {
        self.send(text).pop().unwrap()
    }

    /// The status line, asked with the bare `?`.
    fn status(&mut self) -> String {
        self.raw(b"?");
        loop {
            let line = self.read_line();
            if line.starts_with('<') {
                return line;
            }
        }
    }

    /// The settings as `$$` lists them: number to text.
    fn settings(&mut self) -> std::collections::BTreeMap<u32, String> {
        self.send("$$")
            .iter()
            .filter_map(|line| line.strip_prefix('$')?.split_once('='))
            .map(|(number, value)| (number.parse().unwrap(), value.to_owned()))
            .collect()
    }

    /// Reads until the welcome line; the lines before it are returned too.
    fn until_welcome(&mut self) -> Vec<String> {
        let mut seen = Vec::new();
        loop {
            let line = self.read_line();
            let done = line == WELCOME;
            seen.push(line);
            if done {
                return seen;
            }
        }
    }
}

/// A new sender after another one left: the broker answers `busy` to a peer that writes while the old owner's close is still
/// being handled, so the first line is sent again on a new connection until it is let in. Returns the sender and the
/// reply lines to that first line.
fn reconnect(address: SocketAddr, line: &str) -> (Sender, Vec<String>) {
    loop {
        let mut sender = Sender::connect(address);
        sender.raw(format!("{line}\n").as_bytes());
        let first = sender.read_line();
        if first.starts_with("[MSG:busy") {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        let mut reply = vec![first];
        while !reply
            .last()
            .is_some_and(|last| last == "ok" || last.starts_with("error:"))
        {
            reply.push(sender.read_line());
        }
        return (sender, reply);
    }
}

/// Starts a stand-in run for `faults` and connects one sender.
fn run_with(name: &str, faults: &str) -> (Ctl, Sender, PathBuf) {
    let dir = scratch(name);
    let scenario = scenario(&dir, faults);
    let mut ctl = Ctl::start(&dir, &scenario, false, &["--tcp", "0"]);
    let address = ctl.address();
    assert!(ctl.line().starts_with("control "));
    let sender = Sender::connect(address);
    (ctl, sender, dir)
}

fn fault_of<'a>(dump: &'a Value, id: &str) -> &'a Value {
    dump["faults"]
        .as_array()
        .unwrap()
        .iter()
        .find(|fault| fault["id"] == id)
        .unwrap_or_else(|| panic!("no fault {id} in {dump}"))
}

// ---------------------------------------------------------------- criterion 15

#[test]
fn c15_an_error_fault_answers_line_3_and_the_firmware_never_sees_it() {
    let (ctl, mut sender, _) = run_with(
        "c15",
        &fault("kind = \"error\"\ncode = 3\nid = \"third\"", 3),
    );
    assert_eq!(sender.answer("$110=5001"), "ok");
    assert_eq!(sender.answer("$111=4001"), "ok");
    assert_eq!(sender.answer("$112=3001"), "error:3");
    let settings = sender.settings();
    assert_eq!(
        settings[&112], "3000.000",
        "line 3 never reached the firmware"
    );
    assert_eq!(settings[&110], "5001.000");
    let dump = ctl.dump();
    let third = fault_of(&dump, "third");
    assert_eq!(third["fired"], true);
    assert_eq!(third["effect"], "injected");
    assert_eq!(third["line"], 3);
    assert_eq!(third["kind"], "error");
    assert_eq!(third["trigger"]["line"], 3);
    assert_eq!(third["detail"]["replied"], "error:3");
    // The firmware was sent two lines and the `$$`; the harness answered the third itself.
    assert_eq!(dump["lines"]["started"], 4);
    assert_eq!(dump["lines"]["forwarded"], 3);
    assert_eq!(dump["lines"]["answered"], 4);
}

#[test]
fn c15_the_injected_error_comes_after_the_replies_a_streaming_sender_is_still_owed() {
    let (_ctl, mut sender, _) = run_with("c15-stream", &fault("kind = \"error\"\ncode = 7", 3));
    // Three lines in one write, no handshake: the error is the third reply, not the first.
    sender.raw(b"$110=5001\n$111=4001\n$112=3001\n");
    let replies: Vec<String> = (0..3).map(|_| sender.read_line()).collect();
    assert_eq!(replies, ["ok", "ok", "error:7"]);
}

#[test]
#[ignore = "kthx criterion 15: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c15_the_built_simulator_never_sees_the_line_that_got_error_3() {
    let dir = scratch("c15-real");
    let scenario = scenario(&dir, &fault("kind = \"error\"\ncode = 3", 3));
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let address = ctl.address();
    assert!(ctl.line().starts_with("control "));
    let mut sender = Sender::connect(address);
    assert_eq!(sender.answer("$110=5001"), "ok");
    assert_eq!(sender.answer("$111=4001"), "ok");
    assert_eq!(sender.answer("$112=3001"), "error:3");
    // The firmware repeats its own last error until a `$` line; the injected one it never had, so the next line is `ok`.
    assert_eq!(sender.answer("G0 X1"), "ok");
    // After `ok` the move may not have started: wait for the end position, then `$$` is answered.
    while !sender.status().starts_with("<Idle|MPos:1.000,0.000,0.000") {}
    assert_eq!(sender.settings()[&112], "3000.000");
    let dump = ctl.dump();
    assert_eq!(dump["faults"].as_array().unwrap().len(), 1);
    assert_eq!(
        dump["lines"]["forwarded"],
        dump["lines"]["answered"].as_u64().unwrap() - 1
    );
}

// ---------------------------------------------------------------- criterion 16

#[test]
fn c16_a_drop_gives_the_firmware_the_first_bytes_then_the_end_of_line_rule_and_closes_the_cable() {
    let faults = format!(
        "{}{}",
        fault("kind = \"drop\"\nbytes = 4", 2),
        fault("kind = \"error\"\ncode = 3", 3)
    );
    let (ctl, mut sender, _) = run_with("c16", &faults);
    let address = sender.writer.peer_addr().unwrap();
    assert_eq!(sender.answer("$110=5001"), "ok");
    sender.raw(b"$111=4001\n");
    assert_eq!(sender.next_line(), None, "the broker closed the connection");
    // A new client owns the machine; its first line is line 3.
    let (mut again, reply) = reconnect(address, "$112=3001");
    assert_eq!(reply, ["error:3"]);
    let settings = again.settings();
    assert_eq!(settings[&111], "4000.000", "`$111` keeps its value");
    // What the firmware received of the dropped line: its first four bytes, ended with a word it rejects.
    let received = ctl.received();
    assert!(received.iter().any(|line| line == "$111#"), "{received:?}");
    assert!(
        !received.iter().any(|line| line.contains("4001")),
        "{received:?}"
    );
    let dump = ctl.dump();
    let dropped = fault_of(&dump, "fault-0");
    assert_eq!(
        (dropped["fired"].clone(), dropped["line"].clone()),
        (true.into(), 2.into())
    );
    assert_eq!(dropped["detail"]["bytes"], 4);
}

#[test]
#[ignore = "kthx criterion 16: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_the_built_simulator_swallows_the_error_of_the_unfinished_line() {
    let dir = scratch("c16-real");
    let scenario = scenario(&dir, &fault("kind = \"drop\"\nbytes = 4", 2));
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let address = ctl.address();
    assert!(ctl.line().starts_with("control "));
    let mut sender = Sender::connect(address);
    assert_eq!(sender.answer("$110=5001"), "ok");
    sender.raw(b"$111=4001\n");
    assert_eq!(sender.next_line(), None);
    let mut again = Sender::connect(address);
    // The `error` of `$111#` is swallowed: the first reply the new owner gets is the answer to its own line.
    let reply = again.send("$I");
    assert!(
        reply[0].starts_with("[VER:"),
        "nothing of the unfinished line's reply is left: {reply:?}"
    );
    assert_eq!(reply.last().unwrap(), "ok");
    assert_eq!(again.settings()[&111], "4000.000");
}

// ---------------------------------------------------------------- criterion 17

#[test]
fn c17_a_drop_on_a_pty_ends_the_old_path_and_opens_a_new_one() {
    let dir = scratch("c17");
    let scenario = scenario(&dir, &fault("kind = \"drop\"\nbytes = 4", 2));
    let mut ctl = Ctl::start(&dir, &scenario, false, &["--pty"]);
    let first = ctl.line().strip_prefix("pty ").unwrap().to_owned();
    assert!(ctl.line().starts_with("control "));
    let open = |path: &str| {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap()
    };
    let mut old = open(&first);
    old.write_all(b"$110=5001\n").unwrap();
    let mut reply = [0_u8; 4];
    old.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, b"ok\r\n");
    old.write_all(b"$111=4001\n").unwrap();
    // The sender's reads end.
    let mut rest = Vec::new();
    let ended = old.read_to_end(&mut rest);
    assert!(ended.is_err() || rest.is_empty(), "{ended:?} {rest:?}");
    // stdout prints a second `pty <path>` with a new path.
    let second = ctl.line().strip_prefix("pty ").unwrap().to_owned();
    assert_ne!(second, first);
    let mut fresh = open(&second);
    fresh.write_all(b"$I\n").unwrap();
    let mut text = Vec::new();
    let mut byte = [0_u8; 1];
    while !text.ends_with(b"ok\r\n") {
        fresh.read_exact(&mut byte).unwrap();
        text.push(byte[0]);
    }
    assert!(String::from_utf8(text).unwrap().contains("[VER:"));
    assert_eq!(ctl.dump()["transport"]["pty"], second);
}

fn open_pty(path: &str) -> std::fs::File {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap()
}

/// Reads one reply line of a pty sender (up to and including `\r\n`).
fn pty_line(pty: &mut std::fs::File) -> String {
    let mut text = Vec::new();
    let mut byte = [0_u8; 1];
    while !text.ends_with(b"\r\n") {
        pty.read_exact(&mut byte).unwrap();
        text.push(byte[0]);
    }
    String::from_utf8(text).unwrap().trim_end().to_owned()
}

/// What a drop fault on a pty has to show: the old path ends, a second `pty <path>` is printed, a sender on it gets `$I`
/// answered, and the dump's `transport.pty` is the new path.
fn assert_pty_reopened(ctl: &mut Ctl, mut old: std::fs::File, first: &str, moving: bool) {
    let mut rest = Vec::new();
    let ended = old.read_to_end(&mut rest);
    assert!(ended.is_err() || rest.is_empty(), "{ended:?} {rest:?}");
    let second = ctl.line().strip_prefix("pty ").unwrap().to_owned();
    assert_ne!(second, first, "a new path");
    let mut fresh = open_pty(&second);
    if moving {
        // While a move is on the firmware answers a `$` command with `error:8`, and the rest of the dropped line gets its
        // answer in its own time: the new sender waits for the move to end with the status request, always answered.
        loop {
            fresh.write_all(b"?").unwrap();
            if pty_line(&mut fresh).starts_with("<Idle") {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fresh.write_all(b"$I\n").unwrap();
    let mut seen = Vec::new();
    loop {
        let line = pty_line(&mut fresh);
        let done = line == "ok";
        seen.push(line);
        if done {
            break;
        }
    }
    assert!(
        seen.iter().any(|line| line.starts_with("[VER:")),
        "{seen:?}"
    );
    assert_eq!(ctl.dump()["transport"]["pty"], second);
}

/// Issue 116, criterion 17 on the release path of a soft reset: the dropping line sits behind a `reset` fault in the same
/// write, so it is let through by `release_welcome`, not by the sender's own write.
#[test]
fn c17_a_drop_met_when_the_welcome_line_releases_the_lines_behind_a_reset_reopens_the_pty() {
    let dir = scratch("c17-welcome");
    let faults = format!(
        "{}{}",
        fault("kind = \"reset\"\nid = \"cut\"", 3),
        fault("kind = \"drop\"\nbytes = 2", 4)
    );
    let scenario = scenario(&dir, &faults);
    let mut ctl = Ctl::start(&dir, &scenario, false, &["--pty"]);
    let first = ctl.line().strip_prefix("pty ").unwrap().to_owned();
    assert!(ctl.line().starts_with("control "));
    let mut old = open_pty(&first);
    for line in ["$110=5001", "$111=4001"] {
        old.write_all(format!("{line}\n").as_bytes()).unwrap();
        assert_eq!(pty_line(&mut old), "ok");
    }
    // Line 3 makes the broker reset the firmware; line 4 waits behind it and meets the drop when the welcome line frees it.
    old.write_all(b"G0 X1\nG0 X2\n").unwrap();
    assert_pty_reopened(&mut ctl, old, &first, false);
    let dump = ctl.dump();
    assert_eq!(fault_of(&dump, "fault-1")["fired"], true);
    assert_eq!(fault_of(&dump, "cut")["fired"], true);
}

/// Issue 116, criterion 17 on the release path of a dump's hold: a move is on, the dump waits for it to end and holds the
/// sender's lines, and the line written meanwhile meets the drop when `release_hold` lets it through. (If the dump had not
/// begun to hold yet, the line goes the plain way and the test checks that path again: it never fails for the timing.)
#[test]
#[ignore = "kthx criterion 17: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c17_the_built_simulator_a_drop_met_when_a_dumps_hold_ends_reopens_the_pty() {
    let dir = scratch("c17-hold");
    let scenario = scenario(&dir, &fault("kind = \"drop\"\nbytes = 2", 3));
    // Real time, so that the move below takes the 5 s it says.
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--pty", "--speed", "1"]);
    let first = ctl.line().strip_prefix("pty ").unwrap().to_owned();
    assert!(ctl.line().starts_with("control "));
    let mut old = open_pty(&first);
    old.write_all(b"G0 X1\n").unwrap();
    assert_eq!(pty_line(&mut old), "ok");
    // A move of about 5 s: the dump waits for it, up to the second it gives the firmware to be quiet.
    old.write_all(b"G1 X100 F1200\n").unwrap();
    assert_eq!(pty_line(&mut old), "ok");
    let dump = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["dump", "--control"])
        .arg(ctl.control())
        .current_dir(root())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    old.write_all(b"G0 X2\n").unwrap();
    let output = dump.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_pty_reopened(&mut ctl, old, &first, true);
}

// ---------------------------------------------------------------- criterion 18

#[test]
fn c18_flipping_bit_0_of_byte_0_turns_the_reply_ok_into_nk() {
    let faults = fault(
        "kind = \"garble\"\nmode = \"flip\"\nbyte = 0\nbit = 0\nid = \"flip\"",
        2,
    );
    let (ctl, mut sender, _) = run_with("c18-flip", &faults);
    assert_eq!(sender.answer("$110=5001"), "ok");
    sender.raw(b"G0 X1\n");
    assert_eq!(sender.read_line(), "nk");
    // The next reply is unchanged: a fault fires once.
    assert_eq!(sender.answer("G0 X2"), "ok");
    let dump = ctl.dump();
    let flip = fault_of(&dump, "flip");
    assert_eq!(flip["detail"]["before"], "ok");
    assert_eq!(flip["detail"]["after"], "nk");
    assert_eq!(dump["lines"]["answered"], 3);
}

#[test]
fn c18_a_reply_truncated_to_one_byte_is_an_o_without_a_line_end_followed_by_the_next_output() {
    let faults = fault("kind = \"garble\"\nmode = \"truncate\"\nbyte = 1", 2);
    let (_ctl, mut sender, _) = run_with("c18-cut", &faults);
    assert_eq!(sender.answer("$110=5001"), "ok");
    sender.raw(b"G0 X1\n");
    // `o`, no line end, and directly behind it the next output line.
    sender.raw(b"G0 X2\n");
    assert_eq!(
        sender.read_line(),
        "ook",
        "`o` and the next reply `ok`, joined"
    );
}

#[test]
fn c18_a_status_between_line_2_and_its_reply_is_answered_unchanged() {
    let faults = fault("kind = \"garble\"\nmode = \"flip\"\nbyte = 0\nbit = 0", 2);
    let (_ctl, mut sender, _) = run_with("c18-status", &faults);
    assert_eq!(sender.answer("$110=5001"), "ok");
    // Line 2 and a `?` in one write: whichever comes first, the report is whole and the reply is `nk`.
    sender.raw(b"G0 X1\n?");
    let mut lines = vec![sender.read_line(), sender.read_line()];
    lines.sort();
    assert!(lines[0].starts_with("<Idle|MPos:"), "{lines:?}");
    assert!(lines[0].ends_with('>'), "{lines:?}");
    assert_eq!(lines[1], "nk");
}

// ---------------------------------------------------------------- criterion 19

#[test]
fn c19_a_stuck_fault_swallows_lines_until_the_senders_reset_and_the_welcome_line_comes() {
    let (ctl, mut sender, _) = run_with("c19", &fault("kind = \"stuck\"\nid = \"hung\"", 4));
    for line in ["$110=5001", "$111=4001", "$112=3001"] {
        assert_eq!(sender.answer(line), "ok");
    }
    // Lines 4 and 5 neither reach the firmware nor get a reply; `?` is answered, `!` and `~` are forwarded.
    sender.raw(b"G0 X1\nG0 X2\n");
    assert!(sender.status().starts_with("<Idle|"));
    sender.raw(b"!");
    assert!(
        sender.status().starts_with("<Hold:0|"),
        "`!` reached the firmware"
    );
    sender.raw(b"~");
    assert!(
        sender.status().starts_with("<Idle|"),
        "`~` reached the firmware"
    );
    let received = ctl.received();
    assert!(
        !received.iter().any(|line| line.starts_with("G0 ")),
        "{received:?}"
    );
    // The sender's 0x18: the welcome line, then the next line is forwarded and answered.
    sender.raw(&[0x18]);
    assert_eq!(sender.until_welcome().last().unwrap(), WELCOME);
    assert_eq!(sender.answer("$110=5002"), "ok");
    let dump = ctl.dump();
    let hung = fault_of(&dump, "hung");
    assert_eq!(hung["detail"]["swallowed"], 2);
    assert_eq!(hung["fired"], true);
    assert_eq!(dump["lines"]["started"], 6);
    assert_eq!(dump["lines"]["forwarded"], 4);
}

#[test]
#[ignore = "kthx criterion 19: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c19_the_built_simulator_prints_its_welcome_line_after_the_senders_reset() {
    let dir = scratch("c19-real");
    let scenario = scenario(&dir, &fault("kind = \"stuck\"", 2));
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let address = ctl.address();
    assert!(ctl.line().starts_with("control "));
    let mut sender = Sender::connect(address);
    assert_eq!(sender.answer("$110=5001"), "ok");
    sender.raw(b"$111=4001\n");
    assert!(sender.status().starts_with("<Idle|"));
    sender.raw(&[0x18]);
    // The text of the built firmware, verified 2026-12-25.
    assert_eq!(
        sender.until_welcome().last().unwrap(),
        "GrblHAL 1.1f ['$' or '$HELP' for help]"
    );
    assert_eq!(sender.answer("$110=5002"), "ok");
}

// ---------------------------------------------------------------- criterion 20

#[test]
fn c20_a_reset_fault_sends_the_soft_reset_before_line_5_and_forwards_the_line_after_it() {
    let (ctl, mut sender, _) = run_with("c20", &fault("kind = \"reset\"\nid = \"cut\"", 5));
    for line in ["$110=5001", "$111=4001", "$112=3001", "G1 X100 F300"] {
        assert_eq!(sender.answer(line), "ok");
    }
    sender.raw(b"G0 X1\n");
    // The firmware's welcome line reaches the sender, then the answer to line 5.
    assert_eq!(sender.until_welcome().last().unwrap(), WELCOME);
    assert_eq!(sender.read_line(), "ok");
    let received = ctl.received();
    let at = received
        .iter()
        .position(|line| line == "0x18")
        .expect("the reset");
    assert_eq!(received[at - 1], "G1 X100 F300");
    assert_eq!(
        received[at + 1],
        "G0 X1",
        "line 5 is forwarded after the reset"
    );
    let dump = ctl.dump();
    let cut = fault_of(&dump, "cut");
    assert_eq!(
        (
            cut["effect"].clone(),
            cut["fired"].clone(),
            cut["line"].clone()
        ),
        ("firmware".into(), true.into(), 5.into())
    );
    assert_eq!(dump["lines"]["started"], 5, "the line is counted once");
}

#[test]
#[ignore = "kthx criterion 20: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c20_the_built_simulator_resets_in_motion_and_gets_line_5_after_the_welcome_line() {
    let dir = scratch("c20-real");
    let scenario = scenario(&dir, &fault("kind = \"reset\"", 5));
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0", "--speed", "1"]);
    let address = ctl.address();
    assert!(ctl.line().starts_with("control "));
    let mut sender = Sender::connect(address);
    for line in ["$110=5001", "$111=4001", "$112=3001"] {
        assert_eq!(sender.answer(line), "ok");
    }
    // At real speed `G1 X100 F300` runs for 20 s; line 5 comes while it moves (after `ok` a move may not have started:
    // the firmware says it runs).
    sender.raw(b"G1 X100 F300\n");
    while !sender.status().starts_with("<Run|") {}
    sender.raw(b"G0 X1\n");
    // The welcome line of the soft reset, then the answer to line 5; the line before it was dropped by the reset.
    assert_eq!(
        sender.until_welcome().last().unwrap(),
        "GrblHAL 1.1f ['$' or '$HELP' for help]"
    );
    let mut answers = Vec::new();
    while answers
        .last()
        .is_none_or(|line: &String| line != "ok" && !line.starts_with("error:"))
    {
        answers.push(sender.read_line());
    }
    let dump = ctl.dump();
    assert_eq!(dump["faults"][0]["effect"], "firmware");
    assert_eq!(dump["faults"][0]["fired"], true);
    assert_eq!(dump["lines"]["started"], 5);
    // Whether the firmware alarms is its own business and depends on the stepper's moment (the built one raised `ALARM:3` in
    // some runs and none in others, 2026-12-25): when it did, the dump has it with the code the firmware gave.
    if let Some(alarm) = dump["alarms"].get(0) {
        assert_eq!(alarm["code"], 3, "{dump}");
    }
}

// ---------------------------------------------------------------- criterion 21

fn refused(name: &str, fixture: &str) -> String {
    let dir = scratch(name);
    let path = root().join("tests/fixtures/scenarios").join(fixture);
    let mut ctl = Ctl::start(&dir, &path, false, &["--tcp", "0"]);
    let end = Instant::now() + WITHIN;
    let status = loop {
        if let Some(status) = ctl.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(!status.success());
    let mut stderr = String::new();
    ctl.child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert_eq!(stderr.trim_end().lines().count(), 1, "{stderr:?}");
    let orphans = Command::new("pgrep")
        .arg("-f")
        .arg(&ctl.events)
        .output()
        .unwrap();
    assert!(!orphans.status.success(), "a simulator process was started");
    stderr
}

#[test]
fn c21_each_bad_fault_script_exits_non_zero_with_one_line_and_starts_no_simulator() {
    for (name, fixture, expected) in [
        (
            "c21-twice",
            "bad-fault-two-on-one-line.toml",
            ":10:8: `line` 3 is the line of fault",
        ),
        (
            "c21-zero",
            "bad-fault-line-zero.toml",
            ":5:8: `line` is 0; allowed: 1 to 1000000",
        ),
        (
            "c21-two",
            "bad-fault-two-triggers.toml",
            ":6:8: `time` and `line` are two triggers",
        ),
        ("c21-none", "bad-fault-no-trigger.toml", "needs one trigger"),
        (
            "c21-kind",
            "bad-fault-unknown-kind.toml",
            ":4:8: `kind` \"explode\" is not one of",
        ),
        (
            "c21-mode",
            "bad-fault-garble-no-mode.toml",
            "needs the key `mode`",
        ),
    ] {
        let stderr = refused(name, fixture);
        assert!(stderr.starts_with("machsim-ctl: "), "{stderr}");
        assert!(
            stderr.contains(&format!("{fixture}:")) && stderr.contains(expected),
            "{fixture}: {stderr}"
        );
    }
}

#[test]
fn c21_faults_are_refused_with_the_other_controllers() {
    let dir = scratch("c21-ctrl");
    let path = root().join("tests/fixtures/scenarios/fault-error-3.toml");
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--controller", "fluidnc", "--events"])
        .arg(dir.join("e.txt"))
        .arg("--scenario")
        .arg(path)
        .current_dir(root())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("--scenario") && stderr.contains("fluidnc"),
        "{stderr}"
    );
}

// ---------------------------------------------------------------- criterion 22

#[test]
fn c22_a_fault_that_did_not_fire_is_listed_and_one_that_did_does_not_fire_again() {
    let faults = format!(
        "{}{}",
        fault("kind = \"error\"\ncode = 3\nid = \"once\"", 3),
        fault("kind = \"stuck\"\nid = \"never\"", 50)
    );
    let (ctl, mut first, _) = run_with("c22", &faults);
    let address = first.writer.peer_addr().unwrap();
    for line in ["$110=5001", "$111=4001"] {
        assert_eq!(first.answer(line), "ok");
    }
    assert_eq!(first.answer("$112=3001"), "error:3");
    // Ten lines in all.
    for line in [
        "G0 X1", "G0 X2", "G0 X3", "G0 X4", "G0 X5", "G0 X6", "G0 X0",
    ] {
        assert_eq!(first.answer(line), "ok");
    }
    drop(first);
    // A second sender session of the same run: line 3 was counted already, so nothing fires.
    let (mut second, reply) = reconnect(address, "$110=5003");
    assert_eq!(reply, ["ok"]);
    for _ in 0..3 {
        assert_eq!(second.answer("$110=5003"), "ok");
    }
    let dump = ctl.dump();
    assert_eq!(fault_of(&dump, "never")["fired"], false);
    assert!(fault_of(&dump, "never").get("line").is_none());
    assert_eq!(fault_of(&dump, "once")["fired"], true);
    assert_eq!(dump["lines"]["started"], 14);
}

// ---------------------------------------------------------------- criterion 23

/// One run of the transcript with a fault of each kind: the bytes the sender got (no `?` replies) and the end dump.
fn transcript(name: &str) -> (Vec<u8>, String) {
    let dir = scratch(name);
    let scenario = root().join("tests/fixtures/scenarios/fault-all-kinds.toml");
    // The dump names the port: a fixed one makes two runs comparable.
    let mut ctl = Ctl::start(&dir, &scenario, false, &["--tcp", "49714"]);
    let address = ctl.address();
    assert!(ctl.line().starts_with("control "));
    let mut got = Vec::new();
    let mut sender = Sender::connect(address);
    let note = |got: &mut Vec<u8>, text: &str| {
        got.extend(text.as_bytes());
        got.push(b'|');
    };
    note(&mut got, &sender.send("$110=5001").join("\n")); // 1
    sender.raw(b"$111=4001\n"); // 2: the reply is `nk`
    note(&mut got, &sender.read_line());
    note(&mut got, &sender.send("$112=3001").join("\n")); // 3: error:3
    note(&mut got, &sender.send("G0 X1").join("\n")); // 4
    sender.raw(b"$110=5002\n"); // 5: dropped after `$110`
    assert_eq!(sender.next_line(), None);
    let (mut sender, reply) = reconnect(address, "G0 X2"); // 6
    note(&mut got, &reply.join("\n"));
    sender.raw(b"G0 X3\nG0 X4\n"); // 7: `o` and no line end; 8: `ok`
    note(&mut got, &sender.read_line());
    sender.raw(b"G0 X5\nG0 X6\n"); // 9 and 10: stuck, swallowed
    assert!(sender.status().starts_with("<Idle|"));
    sender.raw(&[0x18]);
    note(&mut got, &sender.until_welcome().join("\n"));
    sender.raw(b"G0 X7\n"); // 11: reset fault; the welcome line first, then `ok`
    note(&mut got, &sender.until_welcome().join("\n"));
    note(&mut got, &sender.read_line());
    drop(sender);
    let dump = ctl.dump();
    let kinds: Vec<&str> = dump["faults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fault| fault["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        ["error", "drop", "garble", "garble", "stuck", "reset"]
    );
    assert!(
        dump["faults"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["fired"] == true),
        "{dump}"
    );
    let status = ctl.finish();
    assert!(status.success());
    let end = std::fs::read_to_string(dir.join("d.json")).unwrap();
    (got, end)
}

#[test]
fn c23_two_runs_of_the_same_transcript_give_the_same_bytes_and_the_same_dump() {
    let (bytes_a, dump_a) = transcript("c23-a");
    let (bytes_b, dump_b) = transcript("c23-b");
    assert_eq!(
        String::from_utf8_lossy(&bytes_a),
        String::from_utf8_lossy(&bytes_b)
    );
    assert_eq!(dump_a, dump_b);
    let text = String::from_utf8_lossy(&bytes_a);
    assert!(text.contains("nk|") && text.contains("error:3"), "{text}");
}

// ---------------------------------------------------------------- criterion 24

/// Moves to X 20, changes `$110`, hits the error fault: the state the reset must undo.
fn dirty(sender: &mut Sender) {
    assert_eq!(sender.answer("$110=7000"), "ok");
    assert_eq!(sender.answer("G0 X20"), "ok");
    assert_eq!(sender.answer("G0 X21"), "error:3");
}

#[test]
fn c24_a_reset_writes_the_ended_runs_dump_and_the_next_run_starts_from_the_scenario() {
    let scenario_faults = fault("kind = \"error\"\ncode = 3", 3);
    let (ctl, mut sender, dir) = run_with("c24", &scenario_faults);
    dirty(&mut sender);
    let before = std::fs::read_to_string(&ctl.events).unwrap();
    assert!(before.contains(" S "), "the first run stepped");
    let (status, out, err) = ctl.reset(None);
    assert!(status.success(), "{err}");
    assert_eq!(out.trim_end(), "{\"reset\":\"ok\"}");
    // `--dump` holds the run that ended.
    let ended: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("d.json")).unwrap()).unwrap();
    assert_eq!(ended["reason"], "reset");
    assert_eq!(ended["position"]["x"], 20.0);
    assert_eq!(ended["firmware"]["settings"]["values"]["110"], "7000.000");
    assert_eq!(ended["faults"][0]["fired"], true);
    // The sender's connection stayed: it gets the welcome line first (criterion 25).
    assert_eq!(sender.until_welcome().last().unwrap(), WELCOME);
    let settings = sender.settings();
    assert_eq!(settings[&110], "5000.000", "the scenario's value is back");
    assert!(sender.status().contains("MPos:0.000,0.000,0.000"));
    let after = std::fs::read_to_string(&ctl.events).unwrap();
    assert!(
        !after.contains(" S "),
        "the event file holds only the new run: {after}"
    );
    // The count starts again: `$$` and the status were lines 1, `?` is not a line; two more lines, the third gets error:3.
    assert_eq!(sender.answer("G0 X1"), "ok");
    assert_eq!(sender.answer("G0 X2"), "error:3");
    let dump = ctl.dump();
    assert_eq!(dump["faults"][0]["fired"], true);
    assert_eq!(dump["faults"][0]["line"], 3);
}

#[test]
fn c25_a_sender_connected_during_the_reset_stays_connected_and_stays_the_owner() {
    let (ctl, mut sender, _) = run_with("c25", "");
    assert_eq!(sender.answer("$110=7000"), "ok");
    let address = sender.writer.peer_addr().unwrap();
    // A second connection that has written nothing: it is not the owner and need not stay.
    let (status, _, err) = ctl.reset(None);
    assert!(status.success(), "{err}");
    assert_eq!(sender.until_welcome().last().unwrap(), WELCOME);
    assert_eq!(
        sender.answer("$110=7001"),
        "ok",
        "it still owns the machine"
    );
    // Another sender that writes is told the machine is busy: the owner is the first one.
    let mut other = Sender::connect(address);
    other.raw(b"$I\n");
    assert!(other.read_line().starts_with("[MSG:busy"));
}

// ---------------------------------------------------------------- criterion 26

#[test]
fn c26_another_scenario_applies_and_an_invalid_one_is_refused_with_everything_as_it_was() {
    let (ctl, mut sender, dir) = run_with("c26", &fault("kind = \"error\"\ncode = 3", 3));
    assert_eq!(sender.answer("$110=7000"), "ok");
    let other = dir.join("other.toml");
    std::fs::write(
        &other,
        format!(
            "format_version = 1\nsettings = [\"$110=6000\"]\n\n{}",
            fault("kind = \"error\"\ncode = 9", 2)
        ),
    )
    .unwrap();
    // Invalid first: refused before anything stops.
    let bad = dir.join("bad.toml");
    std::fs::write(&bad, "format_version = 1\nsettings = [\"G0 X1\"]\n").unwrap();
    let events_before = std::fs::read(&ctl.events).unwrap();
    let (status, out, err) = ctl.reset(Some(&bad));
    assert!(!status.success(), "{out}");
    assert_eq!(err.trim_end().lines().count(), 1, "{err:?}");
    assert!(
        err.contains("bad.toml:2:13") && err.contains("is not of the form $<n>=<value>"),
        "{err}"
    );
    assert_eq!(std::fs::read(&ctl.events).unwrap(), events_before);
    assert_eq!(
        sender.settings()[&110],
        "7000.000",
        "the running firmware kept its state"
    );
    // A valid one: its settings and its fault apply.
    let (status, _, err) = ctl.reset(Some(&other));
    assert!(status.success(), "{err}");
    assert_eq!(sender.until_welcome().last().unwrap(), WELCOME);
    assert_eq!(sender.settings()[&110], "6000.000");
    // `$$` was line 1 after the reset; line 2 gets the other scenario's error:9.
    assert_eq!(sender.answer("G0 X1"), "error:9");
    let dump = ctl.dump();
    assert!(dump["scenario"].as_str().unwrap().ends_with("other.toml"));
}

/// The command line of the process `pid` (the stand-in's or the simulator's), arguments separated by a blank.
fn command_line(pid: u32) -> String {
    let bytes = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    String::from_utf8_lossy(&bytes).replace('\0', " ")
}

/// The firmware process of the run and the value of its flag `flag`, if it has one.
fn firmware_flag(ctl: &Ctl, flag: &str) -> Option<String> {
    let firmware = reap::descendants(ctl.child.id());
    assert_eq!(firmware.len(), 1, "{firmware:?}");
    let words: Vec<String> = command_line(firmware[0])
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let at = words.iter().position(|word| word == flag)?;
    words.get(at + 1).cloned()
}

/// Issue 116, criterion 26 black box: the other scenario names another machine, tools, material and speed, and the firmware
/// that starts is given them: its speed flag, and the contact rules (`-P`) that only a machine with a tool setter has and
/// that hold one disc and one box per tool of the library, at the depths the tools and the material give.
#[test]
fn c26_the_other_scenarios_machine_tools_material_and_speed_are_the_ones_the_new_run_uses() {
    let dir = scratch("c26-names");
    let first = dir.join("first.toml");
    std::fs::write(
        &first,
        "format_version = 1\nmachine = \"hobby-router\"\nspeed = 0\n",
    )
    .unwrap();
    let second = dir.join("second.toml");
    std::fs::write(
        &second,
        "format_version = 1\nmachine = \"probe-router\"\ntools = \"probe-tools\"\nmaterial = \"pine-probe\"\nspeed = 4\n",
    )
    .unwrap();
    let third = dir.join("third.toml");
    std::fs::write(
        &third,
        "format_version = 1\nmachine = \"probe-router\"\ntools = \"atc-tools\"\nmaterial = \"pine\"\nspeed = 2\n",
    )
    .unwrap();
    let mut ctl = Ctl::start(&dir, &first, false, &["--tcp", "0"]);
    let _address = ctl.address();
    assert!(ctl.line().starts_with("control "));
    assert_eq!(firmware_flag(&ctl, "-t").as_deref(), Some("0"));
    assert_eq!(
        firmware_flag(&ctl, "-P"),
        None,
        "a hobby router has no tool setter"
    );
    let rules_of = |ctl: &Ctl| {
        let path = firmware_flag(ctl, "-P").expect("the contact rules");
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    };

    let (status, _, err) = ctl.reset(Some(&second));
    assert!(status.success(), "{err}");
    assert_eq!(
        firmware_flag(&ctl, "-t").as_deref(),
        Some("4"),
        "the other scenario's speed"
    );
    let rules = rules_of(&ctl);
    assert_eq!(
        rules.matches("\ndisc ").count(),
        3,
        "probe-tools has three tools: {rules}"
    );
    assert!(
        rules.contains("\nbox 0 1250 1250 8750 8750 -12500\n"),
        "{rules}"
    );
    assert!(
        rules.contains("\nbox 1 1250 1250 8750 8750 -2500\n"),
        "{rules}"
    );
    assert!(
        rules.contains("\nbox 2 1250 1250 8750 8750 -4375\n"),
        "{rules}"
    );
    assert_eq!(
        ctl.dump()["scenario"].as_str().unwrap(),
        second.to_str().unwrap()
    );

    // And again to a third one: nothing of the second one is left (every value is the third one's).
    let (status, _, err) = ctl.reset(Some(&third));
    assert!(status.success(), "{err}");
    assert_eq!(firmware_flag(&ctl, "-t").as_deref(), Some("2"));
    let rules = rules_of(&ctl);
    assert_eq!(
        rules.matches("\ndisc ").count(),
        7,
        "atc-tools has seven tools: {rules}"
    );
    assert!(
        rules.contains("\nbox 6 1250 1250 8750 8750 -17500\n"),
        "{rules}"
    );
}

/// Issue 116: a hand-written client (same user, socket 0600) can send a name with a control character; the run refuses it
/// with one error line and goes on as it was.
#[test]
fn c26_a_hand_written_reset_with_a_control_character_in_the_name_is_refused() {
    use std::os::unix::net::UnixStream;
    let (ctl, mut sender, dir) = run_with("c26-ctl", "");
    assert_eq!(sender.answer("$110=7000"), "ok");
    let other = dir.join("other.toml");
    std::fs::write(&other, "format_version = 1\nsettings = [\"$110=6000\"]\n").unwrap();
    let events_before = std::fs::read(&ctl.events).unwrap();
    // (A line end at the very end is a client's CRLF, which the run strips like any blank.)
    for name in [
        format!("{}\rx", other.display()),
        format!("{}\x1b[2J", other.display()),
    ] {
        let mut stream = UnixStream::connect(ctl.control()).unwrap();
        stream
            .write_all(format!("reset {name}\n").as_bytes())
            .unwrap();
        let mut answer = String::new();
        BufReader::new(stream).read_line(&mut answer).unwrap();
        let answer: Value =
            serde_json::from_str(&answer).unwrap_or_else(|e| panic!("{e}: {answer}"));
        let error = answer["error"]
            .as_str()
            .unwrap_or_else(|| panic!("{answer}"));
        assert!(error.contains("control character"), "{error}");
    }
    assert_eq!(std::fs::read(&ctl.events).unwrap(), events_before);
    assert_eq!(
        sender.settings()[&110],
        "7000.000",
        "the run was not touched"
    );
}

// ---------------------------------------------------------------- criterion 27

#[test]
fn c27_the_senders_own_soft_reset_keeps_settings_fired_faults_and_the_count() {
    let (ctl, mut sender, _) = run_with("c27", &fault("kind = \"error\"\ncode = 3", 3));
    assert_eq!(sender.answer("$110=7000"), "ok");
    assert_eq!(sender.answer("G0 X1"), "ok");
    assert_eq!(sender.answer("G0 X2"), "error:3");
    sender.raw(&[0x18]);
    assert_eq!(sender.until_welcome().last().unwrap(), WELCOME);
    assert_eq!(sender.settings()[&110], "7000.000", "its settings stay");
    // Line 4 was `$$`; line 5 does not fire anything, and the count goes on.
    assert_eq!(sender.answer("G0 X3"), "ok");
    let dump = ctl.dump();
    assert_eq!(dump["faults"][0]["fired"], true);
    assert_eq!(dump["lines"]["started"], 5);
}

// ---------------------------------------------------------------- criterion 28

/// The run directories of the command `pid` below `dir` (`TMPDIR` of the run).
fn run_directories(dir: &Path, pid: u32) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(&format!("machsim-{pid}-"))
        })
        .count()
}

/// The sockets the command listens on, from `/proc/net/tcp` (state 0A is LISTEN) by the socket inodes it holds.
fn listening_sockets(pid: u32) -> usize {
    let inodes: Vec<String> = std::fs::read_dir(format!("/proc/{pid}/fd"))
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|fd| std::fs::read_link(fd.path()).ok())
        .filter_map(|link| {
            let text = link.to_string_lossy().into_owned();
            text.strip_prefix("socket:[")?
                .strip_suffix(']')
                .map(str::to_owned)
        })
        .collect();
    let table = std::fs::read_to_string("/proc/net/tcp").unwrap();
    table
        .lines()
        .skip(1)
        .filter(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            fields.get(3) == Some(&"0A")
                && fields
                    .get(9)
                    .is_some_and(|inode| inodes.iter().any(|i| i == inode))
        })
        .count()
}

#[test]
fn c28_a_reset_while_a_move_runs_completes_and_twenty_in_a_row_leave_one_of_everything() {
    let (ctl, mut sender, dir) = run_with("c28", "");
    let pid = ctl.child.id();
    // The stand-in reports `Run` for two seconds after this line's `ok`, as a planner buffer that is still executing.
    assert_eq!(sender.answer("G1 X100 F300 (run 2)"), "ok");
    for round in 0..20 {
        let (status, _, err) = ctl.reset(None);
        assert!(status.success(), "reset {round}: {err}");
    }
    assert_eq!(sender.until_welcome().last().unwrap(), WELCOME);
    let simulators = Command::new("pgrep")
        .arg("-f")
        .arg(&ctl.events)
        .output()
        .unwrap();
    let count = String::from_utf8_lossy(&simulators.stdout)
        .split_whitespace()
        .count();
    // The python stand-in and nothing else: `pgrep -f` matches the command line that names the event file (ours, once).
    assert!(count >= 1, "a simulator runs");
    let firmware = String::from_utf8_lossy(
        &Command::new("pgrep")
            .args(["-f", "grblhal_stand_in.py"])
            .output()
            .unwrap()
            .stdout,
    )
    .split_whitespace()
    .filter(|word| word.parse::<u32>().ok() != Some(pid))
    .filter(|word| {
        std::fs::read_to_string(format!("/proc/{word}/cmdline"))
            .is_ok_and(|c| c.contains(&ctl.events.display().to_string()))
    })
    .count();
    assert_eq!(firmware, 1, "exactly one simulator process");
    assert_eq!(
        listening_sockets(pid),
        1,
        "one listening socket per front end"
    );
    assert_eq!(run_directories(&dir, pid), 1, "one run directory");
    // And it still works.
    assert_eq!(sender.answer("$110=5001"), "ok");
}

#[test]
#[ignore = "kthx criterion 28: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c28_the_built_simulator_resets_while_it_moves_and_twenty_resets_leave_one_simulator() {
    let dir = scratch("c28-real");
    let scenario = scenario(&dir, "");
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let address = ctl.address();
    assert!(ctl.line().starts_with("control "));
    let mut sender = Sender::connect(address);
    sender.raw(b"G1 X100 F300\n");
    for round in 0..20 {
        let (status, _, err) = ctl.reset(None);
        assert!(status.success(), "reset {round}: {err}");
    }
    assert_eq!(sender.until_welcome().last().unwrap(), WELCOME);
    let pid = ctl.child.id();
    assert_eq!(run_directories(&dir, pid), 1);
    assert_eq!(listening_sockets(pid), 1);
    let firmware = reap::descendants(pid);
    assert_eq!(firmware.len(), 1, "{firmware:?}");
}

#[test]
#[ignore = "kthx criterion 24: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c24_the_built_simulator_starts_the_next_run_from_the_scenario() {
    let dir = scratch("c24-real");
    let scenario = scenario(&dir, &fault("kind = \"error\"\ncode = 3", 3));
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let address = ctl.address();
    assert!(ctl.line().starts_with("control "));
    let mut sender = Sender::connect(address);
    assert_eq!(sender.answer("$110=7000"), "ok");
    assert_eq!(sender.answer("G0 X20"), "ok");
    // After `ok` the move may not have started: wait for the end position.
    while !sender.status().contains("MPos:20.000,0.000,0.000") {}
    assert_eq!(sender.answer("G0 X21"), "error:3");
    let (status, _, err) = ctl.reset(None);
    assert!(status.success(), "{err}");
    let ended: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("d.json")).unwrap()).unwrap();
    assert_eq!(ended["reason"], "reset");
    assert_eq!(sender.until_welcome().last().unwrap(), WELCOME);
    assert_eq!(sender.settings()[&110], "5000.000");
    assert!(sender.status().contains("MPos:0.000,0.000,0.000"));
    assert_eq!(sender.answer("G0 X1"), "ok");
    assert_eq!(sender.answer("G0 X2"), "error:3");
}
