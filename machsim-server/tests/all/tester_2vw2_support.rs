//! Black-box helpers of the tester's tests of spec 2vw2 part A: the server as a process with its standard output read line
//! by line, the stream as JSON lines, a TCP sender and a pty sender. Nothing here looks at production code: the wire is the
//! JSON of stream format 8 and the text of spec 2vw2.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use machsim_core::stream::{ClientMessage, encode_client};
use serde_json::Value;

use super::support::{root, scratch, stand_in};

/// A free loopback port: bound and dropped, so the server can take it.
pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// The `config` folder of the repository, copied below `dir` (the server may write into its folder).
fn copy_config(to: &Path) {
    let status = Command::new("cp")
        .arg("-r")
        .arg(root().join("config"))
        .arg(to)
        .status()
        .unwrap();
    assert!(status.success(), "copying config failed");
}

fn server_bin() -> &'static str {
    env!("CARGO_BIN_EXE_machsim-server")
}

/// A `machsim-server --live` with the grblHAL stand-in, strict about the feed; its standard output is read by a thread
/// into a channel, its standard error goes to `stderr.txt` in its scratch folder.
pub struct Srv {
    pub child: Child,
    pub dir: PathBuf,
    pub socket: PathBuf,
    lines: Receiver<String>,
}

/// Starts `machsim-server --live <args>` on the stand-in in the scratch folder `name` (at most 27 bytes).
pub fn start(name: &str, args: &[&str]) -> Srv {
    start_with(name, args, |_, _| stand_in())
}

/// [`start`] with a say in the copy of `config/` and in the firmware: `prepare` gets the scratch folder and the config
/// folder, may change the files, and returns the firmware to start.
pub fn start_with(name: &str, args: &[&str], prepare: impl FnOnce(&Path, &Path) -> PathBuf) -> Srv {
    let dir = scratch(name);
    let config = dir.join("config");
    copy_config(&config);
    let firmware = prepare(&dir, &config);
    let socket = dir.join("s.sock");
    let mut child = Command::new(server_bin())
        .arg("--live")
        .args(args)
        .arg("--config")
        .arg(&config)
        .arg("--firmware")
        .arg(&firmware)
        .arg("--socket")
        .arg(&socket)
        .env("STAND_IN_STRICT_FEED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(File::create(dir.join("stderr.txt")).unwrap())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (sender, lines) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    Srv {
        child,
        dir,
        socket,
        lines,
    }
}

/// The result of a server run that is expected to end by itself.
pub struct Run {
    pub status: ExitStatus,
    pub stderr: String,
}

/// Runs `machsim-server` with exactly `args` (plus the scratch `--config` and the stand-in), waits at most 20 s for it to
/// end, and returns its status and output. A run that does not end is stopped and the test fails.
pub fn run_server(name: &str, args: &[&str]) -> Run {
    let dir = scratch(name);
    let config = dir.join("config");
    copy_config(&config);
    let mut child = Command::new(server_bin())
        .args(args)
        .arg("--config")
        .arg(&config)
        .arg("--firmware")
        .arg(stand_in())
        .arg("--socket")
        .arg(dir.join("s.sock"))
        .env("STAND_IN_STRICT_FEED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > end {
            crate::reap::stop_tree(&mut child, Duration::from_secs(5));
            panic!("machsim-server {args:?} did not end within 20 s");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    Run { status, stderr }
}

/// The processes whose command line names the stand-in: empty when no firmware is left running (the group of the
/// firmware tests runs one at a time, so no other test has one).
pub fn firmware_processes() -> String {
    let out = Command::new("pgrep")
        .args(["-af", "grblhal_stand_in.py"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

impl Srv {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// The next standard output line within 60 s.
    pub fn line(&self, wait: Duration) -> Option<String> {
        self.lines.recv_timeout(wait).ok()
    }

    fn prefixed(&self, prefix: &str) -> String {
        let line = self
            .line(Duration::from_secs(60))
            .unwrap_or_else(|| panic!("no {prefix:?} line on standard output"));
        line.strip_prefix(prefix).map_or_else(
            || panic!("expected a {prefix:?} line, got {line:?}"),
            str::to_owned,
        )
    }

    /// The next standard output line, which is `tcp <addr>`; the address without the prefix.
    pub fn tcp_line(&self) -> String {
        self.prefixed("tcp ")
    }

    /// The next standard output line, which is `pty <path>`; the path without the prefix.
    pub fn pty_line(&self) -> String {
        self.prefixed("pty ")
    }

    /// The pids of the children of the server (the firmware, while it runs), read from the kernel; a child may be
    /// started by any thread of the server, so every task is read.
    pub fn children(&self) -> Vec<u32> {
        let mut out = Vec::new();
        let Ok(tasks) = std::fs::read_dir(format!("/proc/{}/task", self.pid())) else {
            return out;
        };
        for task in tasks.flatten() {
            let path = task.path().join("children");
            out.extend(
                std::fs::read_to_string(path)
                    .unwrap_or_default()
                    .split_whitespace()
                    .filter_map(|pid| pid.parse::<u32>().ok()),
            );
        }
        out
    }

    /// The standard error written so far.
    pub fn stderr(&self) -> String {
        std::fs::read_to_string(self.dir.join("stderr.txt")).unwrap_or_default()
    }

    pub fn stream(&self) -> Stream {
        Stream::connect(&self.socket)
    }

    pub fn signal(&self, name: &str) {
        let status = Command::new("kill")
            .arg(format!("-{name}"))
            .arg(self.pid().to_string())
            .status()
            .unwrap();
        assert!(status.success(), "kill -{name} failed");
    }

    /// The exit status once the server has ended, or `None` after `wait`.
    pub fn exit_within(&mut self, wait: Duration) -> Option<ExitStatus> {
        let end = Instant::now() + wait;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return Some(status);
            }
            if Instant::now() > end {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Srv {
    fn drop(&mut self) {
        crate::reap::stop_tree(&mut self.child, Duration::from_secs(10));
    }
}

/// The first line the server sends to a new client, unparsed.
pub fn first_raw_line(socket: &Path) -> String {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(stream) = UnixStream::connect(socket) {
            let mut line = String::new();
            BufReader::new(stream).read_line(&mut line).unwrap();
            return line;
        }
        assert!(Instant::now() < end, "no socket at {}", socket.display());
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A client of the stream: the JSON lines as values.
pub struct Stream {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
}

impl Stream {
    pub fn connect(socket: &Path) -> Stream {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(writer) = UnixStream::connect(socket) {
                let reader = BufReader::new(writer.try_clone().unwrap());
                return Stream { writer, reader };
            }
            assert!(Instant::now() < end, "no socket at {}", socket.display());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn send(&mut self, message: &ClientMessage) {
        self.send_raw(&encode_client(message));
    }

    pub fn send_raw(&mut self, line: &str) {
        self.writer
            .write_all(format!("{line}\n").as_bytes())
            .unwrap();
    }

    /// The next message within `wait`; `None` on a timeout or when the server closed the connection.
    pub fn next(&mut self, wait: Duration) -> Option<Value> {
        self.reader
            .get_ref()
            .set_read_timeout(Some(wait.max(Duration::from_millis(1))))
            .unwrap();
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(n) if n > 0 => Some(
                serde_json::from_str(&line)
                    .unwrap_or_else(|error| panic!("not a JSON line {line:?}: {error}")),
            ),
            _ => None,
        }
    }

    /// The first message within `wait` that `pred` accepts; the others are skipped.
    pub fn find(&mut self, wait: Duration, pred: impl Fn(&Value) -> bool) -> Option<Value> {
        let end = Instant::now() + wait;
        loop {
            let left = end.checked_duration_since(Instant::now())?;
            let message = self.next(left)?;
            if pred(&message) {
                return Some(message);
            }
        }
    }

    /// The first message of type `t` within `wait`.
    pub fn of(&mut self, t: &str, wait: Duration) -> Option<Value> {
        self.find(wait, |v| v["t"] == t)
    }

    /// Every message up to and including the first that `pred` accepts (within `wait`); all of them when none does.
    pub fn until(&mut self, wait: Duration, pred: impl Fn(&Value) -> bool) -> Vec<Value> {
        let end = Instant::now() + wait;
        let mut out = Vec::new();
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            let Some(message) = self.next(left) else {
                break;
            };
            let done = pred(&message);
            out.push(message);
            if done {
                break;
            }
        }
        out
    }

    /// Every message within `wait`.
    pub fn collect(&mut self, wait: Duration) -> Vec<Value> {
        self.until(wait, |_| false)
    }

    pub fn hello(&mut self) -> Value {
        let mut seen = Vec::new();
        let end = Instant::now() + Duration::from_secs(60);
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match self.next(left) {
                Some(v) if v["t"] == "Hello" => return v,
                Some(v) => seen.push(v.to_string()),
                None => break,
            }
        }
        panic!("no Hello from the server; messages before the end: {seen:?}")
    }
}

/// A TCP sender: lines in, replies out, as the connector or `nc` would talk.
pub struct Tx {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
    /// The sender's own address, `127.0.0.1:<port>`.
    pub local: String,
}

impl Tx {
    /// True when the server closes the connection within `wait`.
    pub fn closed_within(&mut self, wait: Duration) -> bool {
        let end = Instant::now() + wait;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            self.reader
                .get_ref()
                .set_read_timeout(Some(left.max(Duration::from_millis(1))))
                .unwrap();
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        false
    }

    /// Connects, retrying for 10 s while nothing listens.
    pub fn connect(addr: &str) -> Tx {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(tx) = Tx::try_connect(addr) {
                return tx;
            }
            assert!(Instant::now() < end, "nothing listens on {addr}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn try_connect(addr: &str) -> Option<Tx> {
        let writer = TcpStream::connect(addr).ok()?;
        let local = writer.local_addr().ok()?.to_string();
        let reader = BufReader::new(writer.try_clone().ok()?);
        Some(Tx {
            writer,
            reader,
            local,
        })
    }

    /// Raw bytes, without a line end (realtime bytes such as `?`, `~`, `!` and 0x18).
    pub fn bytes(&mut self, bytes: &[u8]) {
        self.writer.write_all(bytes).unwrap();
    }

    /// A line with its line end.
    pub fn send(&mut self, line: &str) {
        self.bytes(format!("{line}\n").as_bytes());
    }

    /// The next line within `wait`, without its line end; `None` on a timeout or at the end of the connection.
    pub fn read(&mut self, wait: Duration) -> Option<String> {
        self.reader
            .get_ref()
            .set_read_timeout(Some(wait.max(Duration::from_millis(1))))
            .unwrap();
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(n) if n > 0 => Some(line.trim_end_matches(['\r', '\n']).to_owned()),
            _ => None,
        }
    }

    /// The lines of one answer: up to and including the first `ok`, `error:` or `ALARM:` line (10 s each).
    pub fn reply(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        loop {
            let line = self
                .read(Duration::from_secs(10))
                .unwrap_or_else(|| panic!("no reply after {out:?}"));
            let done = line == "ok" || line.starts_with("error:") || line.starts_with("ALARM:");
            out.push(line);
            if done {
                return out;
            }
        }
    }

    /// A status report after a `?` byte; other lines in between are skipped.
    pub fn status(&mut self) -> String {
        self.bytes(b"?");
        loop {
            let line = self
                .read(Duration::from_secs(10))
                .unwrap_or_else(|| panic!("no status report"));
            if line.starts_with('<') {
                return line;
            }
        }
    }
}

/// A pty sender: the device opened as a serial port would be. Reads block (no thread), so a test never leaves a second
/// handle on the device: dropping this closes it for the server.
pub struct Pty {
    file: File,
}

impl Pty {
    pub fn open(path: &str) -> Pty {
        Pty {
            file: File::options()
                .read(true)
                .write(true)
                .open(path)
                .unwrap_or_else(|error| panic!("cannot open {path}: {error}")),
        }
    }

    pub fn send(&mut self, line: &str) {
        self.file.write_all(format!("{line}\n").as_bytes()).unwrap();
    }

    /// One line, blocking.
    pub fn line(&mut self) -> String {
        let mut out = Vec::new();
        let mut byte = [0_u8; 1];
        loop {
            assert_eq!(self.file.read(&mut byte).unwrap(), 1, "the device closed");
            if byte[0] == b'\n' {
                return String::from_utf8_lossy(&out)
                    .trim_end_matches('\r')
                    .to_owned();
            }
            out.push(byte[0]);
        }
    }

    /// The lines of one answer, up to and including `ok` or an `error:` line.
    pub fn reply(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        loop {
            let line = self.line();
            let done = line == "ok" || line.starts_with("error:");
            out.push(line);
            if done {
                return out;
            }
        }
    }
}

/// The stream messages of type `t` among `messages`.
pub fn of_type<'a>(messages: &'a [Value], t: &str) -> Vec<&'a Value> {
    messages.iter().filter(|v| v["t"] == t).collect()
}

/// A probe-router run with the manual changer of the job probe-demo (spec hzak), with `tcp` on a free loopback port.
pub fn probe_args(tcp: &str) -> Vec<&str> {
    vec![
        "--machine",
        "probe-router",
        "--tools",
        "probe-tools",
        "--material",
        "pine-probe",
        "--job",
        "probe-demo",
        "--tcp",
        tcp,
    ]
}

/// A hobby-router run on the free loopback port `tcp`.
pub fn hobby_args(tcp: &str) -> Vec<&str> {
    vec![
        "--machine",
        "hobby-router",
        "--tools",
        "hobby-tools",
        "--tcp",
        tcp,
    ]
}

/// Gives the changer of `probe-router` in the config copy `config` the 2 s a person takes for a change. The shipped machine
/// has `change_time_s = 0`, and a change without a wait sends `Tool` and no `ToolChange` (the playback in `run.rs`; the lead note
/// of hzak criterion 36 and of spec 2vw2's adrs.md), so a test that expects a `ToolChange` needs this copy.
pub fn two_second_changer(config: &Path) {
    let file = config.join("machines").join("probe-router.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("change_time_s = 0"));
    std::fs::write(
        &file,
        text.replace("change_time_s = 0", "change_time_s = 2"),
    )
    .unwrap();
}
