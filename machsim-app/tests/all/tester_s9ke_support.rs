//! Process helpers of the spec s9ke tester tests: the app binary as a child, its server children found in `/proc`,
//! a socket client and the window (`xdotool`). Black box: nothing here reads the app's own code.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use machsim_core::stream::{ClientMessage, LiveState, ServerMessage, decode_server, encode_client};

use crate::reap;

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

pub fn app_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_machsim-app"))
}

/// The server binary next to the app's own executable (criterion 2's default).
pub fn default_server_bin() -> PathBuf {
    app_bin().parent().unwrap().join("machsim-server")
}

pub fn fixture(name: &str) -> String {
    repo_root()
        .join("tests/fixtures")
        .join(name)
        .to_str()
        .unwrap()
        .to_owned()
}

pub fn stand_in() -> String {
    repo_root()
        .join("tests/stand-in/grblhal_stand_in.py")
        .to_str()
        .unwrap()
        .to_owned()
}

/// An empty directory for one test. Names are at most 4 bytes so that `$XDG_RUNTIME_DIR/machsim-app-<pid>/server.sock`
/// fits the 107 bytes of a Unix socket path on the CI runner.
pub fn scratch(name: &str) -> PathBuf {
    assert!(
        name.len() <= 4,
        "scratch name {name:?} is too long for a socket path"
    );
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("s9-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(dir.join("rt")).unwrap();
    dir
}

/// Kills a child and its whole tree when dropped.
pub struct Proc(pub Child);

impl Drop for Proc {
    fn drop(&mut self) {
        reap::kill_tree(&mut self.0);
    }
}

/// An app started by a test; its children are killed when it is dropped.
pub struct AppRun {
    pub child: Child,
    /// Every server and firmware pid seen, killed on drop even when the app is already dead.
    pub seen: Vec<u32>,
    pub dir: PathBuf,
    pub tag: String,
}

/// Starts `bin` with `args` in the repository root. `XDG_RUNTIME_DIR`, `XDG_STATE_HOME` and `HOME` point into `dir`
/// unless `env` names them (`None` removes the variable). stdout and stderr go to `<dir>/<tag>.out` and `.err`.
pub fn spawn_bin(
    bin: &Path,
    dir: &Path,
    tag: &str,
    args: &[&str],
    env: &[(&str, Option<&str>)],
) -> AppRun {
    let out = File::create(dir.join(format!("{tag}.out"))).unwrap();
    let err = File::create(dir.join(format!("{tag}.err"))).unwrap();
    let mut command = Command::new(bin);
    command
        .args(args)
        .current_dir(repo_root())
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .env("XDG_RUNTIME_DIR", dir.join("rt"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("HOME", dir.join("home"));
    for (key, value) in env {
        match value {
            Some(value) => command.env(key, value),
            None => command.env_remove(key),
        };
    }
    let child = command.spawn().unwrap();
    AppRun {
        child,
        seen: Vec::new(),
        dir: dir.to_path_buf(),
        tag: tag.to_owned(),
    }
}

pub fn spawn_app(dir: &Path, tag: &str, args: &[&str]) -> AppRun {
    spawn_bin(&app_bin(), dir, tag, args, &[])
}

impl AppRun {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// The `machsim-server` children of the app now (direct children); each is remembered in `seen`.
    pub fn servers(&mut self) -> Vec<u32> {
        let found = direct_children_named(self.pid(), "machsim-server");
        for pid in &found {
            if !self.seen.contains(pid) {
                self.seen.push(*pid);
            }
        }
        found
    }

    /// The first server child, waiting up to `secs`.
    pub fn wait_server(&mut self, secs: u64) -> u32 {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            if let Some(pid) = self.servers().first() {
                return *pid;
            }
            assert!(
                Instant::now() < end,
                "the app {} started no server within {secs} s; stderr: {}",
                self.tag,
                self.stderr()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn stderr(&self) -> String {
        fs::read_to_string(self.dir.join(format!("{}.err", self.tag))).unwrap_or_default()
    }

    pub fn stdout(&self) -> String {
        fs::read_to_string(self.dir.join(format!("{}.out", self.tag))).unwrap_or_default()
    }

    /// True while the app process runs (a zombie counts as gone).
    pub fn running(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    /// Waits for the app to exit, up to `secs`; panics when it is still running.
    pub fn wait_exit(&mut self, secs: u64) -> ExitStatus {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(
                Instant::now() < end,
                "the app {} still runs after {secs} s; stderr: {}",
                self.tag,
                self.stderr()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn sigkill(&self) {
        kill(self.pid(), "KILL");
    }
}

impl Drop for AppRun {
    fn drop(&mut self) {
        let seen = self.seen.clone();
        reap::kill_all(&seen);
        reap::kill_tree(&mut self.child);
    }
}

/// Sends `signal` to `pid` with `kill(1)`.
pub fn kill(pid: u32, signal: &str) {
    let status = Command::new("kill")
        .arg(format!("-{signal}"))
        .arg(pid.to_string())
        .status()
        .unwrap();
    assert!(status.success(), "kill -{signal} {pid} failed");
}

/// Direct children of `pid` whose command name (`argv[0]`) ends in `name`.
pub fn direct_children_named(pid: u32, name: &str) -> Vec<u32> {
    let output = Command::new("pgrep")
        .args(["-P", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .filter_map(|word| word.parse::<u32>().ok())
        .filter(|child| {
            // A script runs as `python3 <script> ...`: its name is the second argument.
            cmdline(*child).is_some_and(|args| args.iter().take(2).any(|arg| arg.ends_with(name)))
        })
        .collect()
}

/// The command line of a process, split at its NUL bytes.
pub fn cmdline(pid: u32) -> Option<Vec<String>> {
    let bytes = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    Some(
        bytes
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .collect(),
    )
}

/// The value after `flag` in a command line.
pub fn flag_value(args: &[String], flag: &str) -> PathBuf {
    let index = args
        .iter()
        .position(|arg| arg == flag)
        .unwrap_or_else(|| panic!("no {flag} in {args:?}"));
    PathBuf::from(&args[index + 1])
}

/// True while the process exists and is not a zombie.
pub fn alive(pid: u32) -> bool {
    match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => {
            let state = stat
                .rsplit(')')
                .next()
                .unwrap_or("")
                .split_whitespace()
                .next()
                .unwrap_or("");
            state != "Z" && state != "X"
        }
        Err(_) => false,
    }
}

/// Polls `condition` every 20 ms for up to `secs`; true when it held.
pub fn wait_until(secs: u64, mut condition: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        if condition() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Every descendant of `pid` (the server's firmware, for one) whose command line contains `needle`.
pub fn descendants_with(pid: u32, needle: &str) -> Vec<u32> {
    reap::descendants(pid)
        .into_iter()
        .filter(|child| {
            cmdline(*child).is_some_and(|args| args.iter().any(|arg| arg.contains(needle)))
        })
        .collect()
}

/// A client of a server's socket.
pub struct Sock {
    pub writer: UnixStream,
    pub reader: BufReader<UnixStream>,
}

/// Connects to `path`, retrying for up to `secs`.
pub fn connect(path: &Path, secs: u64) -> Sock {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Ok(stream) = UnixStream::connect(path) {
            return Sock {
                reader: BufReader::new(stream.try_clone().unwrap()),
                writer: stream,
            };
        }
        assert!(
            Instant::now() < end,
            "nothing listens at {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

impl Sock {
    /// The next line, or `None` on end of stream or after `wait`.
    pub fn line(&mut self, wait: Duration) -> Option<String> {
        self.reader.get_ref().set_read_timeout(Some(wait)).unwrap();
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line),
        }
    }

    pub fn send(&mut self, message: &ClientMessage) {
        self.writer
            .write_all(format!("{}\n", encode_client(message)).as_bytes())
            .unwrap();
    }

    /// Reads lines until `LiveState` with `state`, up to `secs`.
    pub fn wait_live_state(&mut self, state: LiveState, secs: u64) -> bool {
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            let Some(line) = self.line(Duration::from_millis(500)) else {
                continue;
            };
            if let Ok(Some(ServerMessage::LiveState { state: got, .. })) = decode_server(1, &line)
                && got == state
            {
                return true;
            }
        }
        false
    }
}

/// The X window ids of a process (`xdotool search --pid`).
pub fn window_ids(pid: u32) -> Vec<String> {
    let output = Command::new("xdotool")
        .args(["search", "--pid", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// Waits up to `secs` for the app's window.
pub fn wait_window(pid: u32, secs: u64) -> Vec<String> {
    let mut found = Vec::new();
    wait_until(secs, || {
        found = window_ids(pid);
        !found.is_empty()
    });
    found
}

/// A `WM_DELETE_WINDOW` client message to each window id (what a window manager sends to close a window), through
/// libX11 with ctypes. `xdotool windowquit` does not reach winit under Xvfb, so the tests do not use it.
const WM_DELETE_SCRIPT: &str = r#"#!/usr/bin/env python3
import ctypes, sys
x = ctypes.CDLL("libX11.so.6")
x.XOpenDisplay.restype = ctypes.c_void_p
x.XOpenDisplay.argtypes = [ctypes.c_char_p]
x.XInternAtom.restype = ctypes.c_ulong
x.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
x.XSendEvent.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_long, ctypes.c_void_p]
x.XFlush.argtypes = [ctypes.c_void_p]
dpy = x.XOpenDisplay(None)
protocols = x.XInternAtom(dpy, b"WM_PROTOCOLS", 0)
delete = x.XInternAtom(dpy, b"WM_DELETE_WINDOW", 0)
for wid in sys.argv[1:]:
    buf = (ctypes.c_long * 24)()
    buf[0] = 33
    buf[4] = int(wid)
    buf[5] = protocols
    buf[6] = 32
    buf[7] = delete
    x.XSendEvent(dpy, int(wid), 0, 0, ctypes.byref(buf))
    x.XFlush(dpy)
"#;

/// Closes every window of the process the way a window manager does (`WM_DELETE_WINDOW`).
pub fn close_windows(pid: u32) {
    let script = Path::new(env!("CARGO_TARGET_TMPDIR")).join("s9-wm-delete.py");
    fs::write(&script, WM_DELETE_SCRIPT).unwrap();
    let ids = window_ids(pid);
    assert!(!ids.is_empty(), "no window to close");
    let status = Command::new("python3")
        .arg("-I")
        .arg(&script)
        .args(&ids)
        .status()
        .unwrap();
    assert!(status.success(), "sending the close request failed");
}

/// Focuses the process's window and presses `key` once.
pub fn press(pid: u32, key: &str) {
    if let Some(id) = window_ids(pid).last() {
        drop(
            Command::new("xdotool")
                .args(["windowfocus", "--sync", id])
                .status(),
        );
    }
    drop(Command::new("xdotool").args(["key", key]).status());
}

/// The uid that owns a scratch directory (the test's own).
pub fn own_uid(dir: &Path) -> u32 {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(dir).unwrap().uid()
}

/// Makes `path` executable (0755) or not (0644).
pub fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// The live run of spec s9ke's demo with the stand-in firmware (`--live --gcode ... --job pine-sign --firmware ...`).
pub fn live_flags() -> Vec<String> {
    vec![
        "--live".into(),
        "--gcode".into(),
        fixture("grblhal-3axis.nc"),
        "--job".into(),
        "pine-sign".into(),
        "--firmware".into(),
        stand_in(),
    ]
}

/// The recorded run of spec s9ke's criterion 1.
pub fn recorded_flags() -> Vec<String> {
    vec![
        "--events".into(),
        fixture("3axis-lines.events.txt.gz"),
        "--machine".into(),
        "atc-router".into(),
    ]
}

/// `--serve --` followed by `flags`, as the app's command line.
pub fn serve_args(flags: &[String]) -> Vec<String> {
    let mut args = vec!["--serve".to_owned(), "--".to_owned()];
    args.extend(flags.iter().cloned());
    args
}

pub fn refs(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

/// Waits until the server's firmware (the stand-in) runs, up to 20 s.
pub fn wait_stand_in(server: u32) -> Vec<u32> {
    let mut found = Vec::new();
    wait_until(20, || {
        found = descendants_with(server, "grblhal_stand_in");
        !found.is_empty()
    });
    found
}

/// A `Proc` for a fresh command, killed on drop.
pub fn proc_of(command: &mut Command) -> Proc {
    Proc(
        command
            .current_dir(repo_root())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    )
}
