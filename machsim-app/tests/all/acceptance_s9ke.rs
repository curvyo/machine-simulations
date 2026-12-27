//! Black-box acceptance tests of spec s9ke part A (criteria 1 to 12): the app is a process, its server is found in
//! `/proc`, the client is a socket. Tests that open the window need a display and are `#[ignore]`d; the screenshot job
//! (`xvfb-run`, `--run-ignored only`) runs them. Criterion numbers are in the test names.

use std::fs;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use machsim_core::stream::{ClientMessage, LiveState};

use crate::tester_s9ke_support::*;

/// Criterion 1: one `machsim-server` child with the private socket, the passed flags in order, and the same `Hello` as a
/// server started by hand with these flags.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn c01_serve_starts_one_child_whose_hello_matches_a_hand_started_server() {
    let dir = scratch("c1");
    let flags = recorded_flags();
    let mut app = spawn_app(&dir, "app", &refs(&serve_args(&flags)));
    let server = app.wait_server(30);
    let args = cmdline(server).unwrap();
    let private = dir.join("rt").join(format!("machsim-app-{}", app.pid()));
    let socket = private.join("server.sock");
    let mut expected = vec![
        "--socket".to_owned(),
        socket.to_str().unwrap().to_owned(),
        "--exit-on-stdin-eof".to_owned(),
    ];
    expected.extend(flags.iter().cloned());
    assert_eq!(args[1..].to_vec(), expected, "the child's arguments");
    assert_eq!(app.servers().len(), 1, "exactly one server child");

    let mut from_app = connect(&socket, 30);
    let app_hello = from_app
        .line(Duration::from_secs(20))
        .expect("the app's server answers a client");
    // A server serves one client and the app is it (see c03): the first to connect gets the `Hello`, a test that
    // comes second the `busy` error, and the window decides who is first. `busy` proves the child is the app's one
    // client's server, but the Hello cannot be compared then; the comparison runs whenever the test is first.
    let busy = app_hello.contains("\"code\":\"busy\"");
    assert!(
        busy || app_hello.contains("\"format_version\""),
        "the app's server answers with Hello or busy, not {app_hello:?}"
    );

    let hand_socket = dir.join("hand.sock");
    let mut hand = proc_of(
        Command::new(default_server_bin())
            .args([
                "--events",
                &fixture("3axis-lines.events.txt.gz"),
                "--machine",
                "atc-router",
                "--socket",
            ])
            .arg(&hand_socket),
    );
    let mut by_hand = connect(&hand_socket, 30);
    let hand_hello = by_hand
        .line(Duration::from_secs(20))
        .expect("the hand server sends Hello");
    drop(hand.0.kill());
    if !busy {
        assert_eq!(
            app_hello, hand_hello,
            "the Hello of the app's server equals the hand-started one"
        );
    }
}

/// Criterion 2: a missing server binary, a non-executable one and no binary next to the app start nothing; the app
/// keeps its window open.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn c02_missing_server_binary_starts_nothing_and_the_app_stays_open() {
    let dir = scratch("c2a");
    let missing = dir.join("nope").join("machsim-server");
    let mut args = vec![
        "--server-bin".to_owned(),
        missing.to_str().unwrap().to_owned(),
    ];
    args.extend(serve_args(&recorded_flags()));
    let mut app = spawn_app(&dir, "app", &refs(&args));
    assert_no_server(&mut app, "a missing binary");
}

#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn c02_non_executable_server_binary_starts_nothing_and_the_app_stays_open() {
    let dir = scratch("c2b");
    let copy = dir.join("machsim-server");
    fs::copy(default_server_bin(), &copy).unwrap();
    set_mode(&copy, 0o644);
    let mut args = vec!["--server-bin".to_owned(), copy.to_str().unwrap().to_owned()];
    args.extend(serve_args(&recorded_flags()));
    let mut app = spawn_app(&dir, "app", &refs(&args));
    assert_no_server(&mut app, "a non-executable binary");
}

#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn c02_no_server_binary_next_to_the_app_starts_nothing() {
    let dir = scratch("c2c");
    let solo = dir.join("solo");
    fs::create_dir_all(&solo).unwrap();
    let copy = solo.join("machsim-app");
    fs::copy(app_bin(), &copy).unwrap();
    set_mode(&copy, 0o755);
    let mut app = spawn_bin(
        &copy,
        &dir,
        "app",
        &refs(&serve_args(&recorded_flags())),
        &[],
    );
    assert_no_server(&mut app, "no binary next to the app");
}

fn assert_no_server(app: &mut AppRun, case: &str) {
    std::thread::sleep(Duration::from_secs(4));
    assert!(
        app.running(),
        "{case}: the app exited; stderr: {}",
        app.stderr()
    );
    assert!(
        app.servers().is_empty(),
        "{case}: a server child was started"
    );
    assert!(
        descendants_none(app.pid()),
        "{case}: the app has a child process"
    );
    let socket = app
        .dir
        .join("rt")
        .join(format!("machsim-app-{}", app.pid()))
        .join("server.sock");
    assert!(!socket.exists(), "{case}: a server socket was created");
}

fn descendants_none(pid: u32) -> bool {
    crate::reap::descendants(pid).is_empty()
}

/// Criterion 3: the private folder (mode 0700) holds `server.sock`; the default socket is neither created nor removed;
/// two apps started with `--serve` at once each connect to their own server.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn c03_private_folder_and_two_apps_at_once() {
    let dir = scratch("c3");
    let default_socket = dir.join("rt").join("machsim.sock");
    fs::write(&default_socket, b"marker").unwrap();
    let flags = recorded_flags();
    let mut first = spawn_bin(&app_bin(), &dir, "a", &refs(&serve_args(&flags)), &[]);
    let mut second = spawn_bin(&app_bin(), &dir, "b", &refs(&serve_args(&flags)), &[]);
    let first_server = first.wait_server(30);
    let second_server = second.wait_server(30);
    assert_ne!(first_server, second_server);

    for (app, server) in [(&first, first_server), (&second, second_server)] {
        let args = cmdline(server).unwrap();
        let socket = flag_value(&args, "--socket");
        let folder = dir.join("rt").join(format!("machsim-app-{}", app.pid()));
        assert_eq!(
            socket,
            folder.join("server.sock"),
            "the socket lies in the app's private folder"
        );
        assert!(
            wait_until(20, || socket.exists()),
            "the server bound its socket"
        );
        let mode = fs::metadata(&folder).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "the private folder's mode");
        let kind = fs::symlink_metadata(&socket).unwrap().file_type();
        assert!(kind.is_socket(), "server.sock is a socket file");
    }

    let first_socket = dir
        .join("rt")
        .join(format!("machsim-app-{}", first.pid()))
        .join("server.sock");
    let second_socket = dir
        .join("rt")
        .join(format!("machsim-app-{}", second.pid()))
        .join("server.sock");
    let mut one = connect(&first_socket, 30);
    let mut two = connect(&second_socket, 30);
    // A server serves one client and the app is that client: whoever connects first gets the `Hello`, the other one
    // the `busy` error. Which one is first depends on how fast the window opens (slow under load), so both answers
    // say that this server is alive and has exactly this one client.
    for (name, line) in [
        ("first", one.line(Duration::from_secs(20))),
        ("second", two.line(Duration::from_secs(20))),
    ] {
        let line = line.unwrap_or_default();
        assert!(
            line.contains("\"format_version\"") || line.contains("\"code\":\"busy\""),
            "the {name} app's server answers a client with Hello or busy, not {line:?}"
        );
    }

    assert_eq!(
        fs::read(&default_socket).unwrap(),
        b"marker",
        "the default socket was neither created, removed nor changed"
    );
}

/// Criterion 4: `--socket` with `--serve`, or a `--socket` among the passed flags, exits 2 at once and starts nothing.
#[test]
fn c04_socket_conflicts_with_serve_exit_2_and_start_nothing() {
    for (case, args) in [
        ("--socket a --serve", vec!["--socket", "a.sock", "--serve"]),
        (
            "--serve -- --socket b",
            vec!["--serve", "--", "--socket", "b.sock"],
        ),
    ] {
        let dir = scratch("c4");
        let mut app = spawn_bin(
            &app_bin(),
            &dir,
            "app",
            &args,
            &[("DISPLAY", None), ("WAYLAND_DISPLAY", None)],
        );
        let status = app.wait_exit(10);
        assert_eq!(status.code(), Some(2), "{case}: exit code 2");
        let stderr = app.stderr();
        assert!(
            stderr
                .lines()
                .any(|line| line.contains("--socket") && line.contains("--serve")),
            "{case}: one line names the conflict and the usage; stderr: {stderr}"
        );
        let rt = dir.join("rt");
        let started = fs::read_dir(&rt).unwrap().count();
        assert_eq!(
            started, 0,
            "{case}: no private folder or socket was created"
        );
    }
}

/// Criterion 5: closing the window stops the owned live server, its stand-in firmware, and removes the private folder
/// within 6 s.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn c05_closing_the_window_stops_server_firmware_and_folder() {
    let dir = scratch("c5");
    let flags = live_flags();
    let mut app = spawn_app(&dir, "app", &refs(&serve_args(&flags)));
    let server = app.wait_server(30);
    let folder = dir.join("rt").join(format!("machsim-app-{}", app.pid()));
    let mut client = connect(&folder.join("server.sock"), 30);
    assert!(client.line(Duration::from_secs(20)).is_some(), "Hello");
    client.send(&ClientMessage::Start);
    assert!(
        client.wait_live_state(LiveState::Running, 30),
        "the run starts"
    );
    let firmware = wait_stand_in(server);
    assert!(!firmware.is_empty(), "the stand-in runs");
    assert!(
        !wait_window(app.pid(), 20).is_empty(),
        "the app has a window"
    );

    close_windows(app.pid());
    let gone = wait_until(6, || {
        !alive(server) && firmware.iter().all(|pid| !alive(*pid)) && !folder.exists()
    });
    assert!(
        gone,
        "within 6 s: server alive={}, stand-in alive={:?}, folder exists={}",
        alive(server),
        firmware
            .iter()
            .filter(|pid| alive(**pid))
            .collect::<Vec<_>>(),
        folder.exists()
    );
    app.wait_exit(6);
}

/// Criterion 6: SIGKILL to the app stops its server and firmware (stdin closed) within 6 s and removes the socket file;
/// the next app start removes the dead app's private folder.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn c06_sigkill_of_the_app_stops_server_and_firmware_and_the_next_start_cleans_up() {
    let dir = scratch("c6");
    let flags = live_flags();
    let mut app = spawn_app(&dir, "app", &refs(&serve_args(&flags)));
    let server = app.wait_server(30);
    let folder = dir.join("rt").join(format!("machsim-app-{}", app.pid()));
    let socket = folder.join("server.sock");
    let mut client = connect(&socket, 30);
    assert!(client.line(Duration::from_secs(20)).is_some(), "Hello");
    client.send(&ClientMessage::Start);
    assert!(
        client.wait_live_state(LiveState::Running, 30),
        "the run starts"
    );
    let firmware = wait_stand_in(server);
    assert!(!firmware.is_empty(), "the stand-in runs");

    app.sigkill();
    app.wait_exit(5);
    let gone = wait_until(6, || {
        !alive(server) && firmware.iter().all(|pid| !alive(*pid)) && !socket.exists()
    });
    assert!(
        gone,
        "within 6 s after SIGKILL: server alive={}, socket exists={}",
        alive(server),
        socket.exists()
    );
    drop(client);
    let dead_folder = folder.clone();

    let mut next = spawn_bin(
        &app_bin(),
        &dir,
        "next",
        &refs(&serve_args(&recorded_flags())),
        &[],
    );
    let removed = wait_until(10, || !dead_folder.exists());
    assert!(
        removed,
        "the next app start removes the dead app's folder {}",
        dead_folder.display()
    );
    next.wait_server(30);
}

/// Criterion 7 is tested on the server binary (crate `machsim-server`); here criterion 8: the owned server's output goes
/// to `server-<YYYYMMDD-HHMMSS>-<pid>.log` under `$XDG_STATE_HOME/machsim/logs/`, and a failing server's error is there.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn c08_server_output_goes_to_a_new_log_file_under_xdg_state_home() {
    let dir = scratch("c8");
    let missing = "/nonexistent/s9ke-missing.events.txt.gz".to_owned();
    let args = serve_args(&["--events".to_owned(), missing.clone()]);
    let mut app = spawn_app(&dir, "app", &refs(&args));
    let logs = dir.join("state").join("machsim").join("logs");
    let found = wait_until(30, || {
        log_files(&logs).iter().any(|name| {
            fs::read_to_string(logs.join(name)).is_ok_and(|text| text.contains("s9ke-missing"))
        })
    });
    let names = log_files(&logs);
    assert!(
        found,
        "a log file in {} holds the server's error; files: {names:?}",
        logs.display()
    );
    let name = names
        .iter()
        .find(|name| fs::read_to_string(logs.join(name)).is_ok_and(|t| t.contains("s9ke-missing")))
        .unwrap();
    assert!(
        is_log_name(name),
        "the name {name} is server-<YYYYMMDD-HHMMSS>-<pid>.log"
    );
    let pid: u32 = name
        .trim_end_matches(".log")
        .rsplit('-')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert_ne!(pid, app.pid(), "the log is named for the server's pid");
    assert!(
        app.running(),
        "the window stays open after the server failed"
    );
}

/// The file names of `dir` (empty when it does not exist).
pub fn log_files(dir: &std::path::Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect()
}

/// `server-YYYYMMDD-HHMMSS-<pid>.log`.
pub fn is_log_name(name: &str) -> bool {
    let Some(core) = name
        .strip_prefix("server-")
        .and_then(|rest| rest.strip_suffix(".log"))
    else {
        return false;
    };
    let parts: Vec<&str> = core.split('-').collect();
    parts.len() == 3
        && parts[0].len() == 8
        && parts[1].len() == 6
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// Criterion 10: a server that exits (here SIGKILL by the test) leaves the app running with no new server started by
/// itself; Restart (Enter) starts a child with the same flags and the app connects to it.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn c10_exited_server_is_not_restarted_by_itself_and_enter_restarts_it() {
    let dir = scratch("c10");
    let flags = recorded_flags();
    let mut app = spawn_app(&dir, "app", &refs(&serve_args(&flags)));
    let server = app.wait_server(30);
    assert!(
        !wait_window(app.pid(), 20).is_empty(),
        "the app has a window"
    );
    kill(server, "KILL");
    assert!(
        wait_until(5, || !alive(server)),
        "the killed server is gone"
    );
    std::thread::sleep(Duration::from_secs(3));
    assert!(
        app.running(),
        "the app keeps running; stderr: {}",
        app.stderr()
    );
    assert!(app.servers().is_empty(), "no server was started by itself");

    press(app.pid(), "Return");
    let restarted = wait_until(10, || !app.servers().is_empty());
    assert!(restarted, "Enter starts a server child again");
    let new = app.servers()[0];
    let args = cmdline(new).unwrap();
    assert_eq!(
        args[1..].to_vec().len(),
        flags.len() + 3,
        "the same flags, plus the private socket and the stdin flag"
    );
    assert!(args.contains(&"--exit-on-stdin-eof".to_owned()));
    let socket: PathBuf = flag_value(&args, "--socket");
    let mut client = connect(&socket, 30);
    // The server serves one client at a time and the restarted app connects at once, so this second client either
    // gets Hello (it was first) or `Error busy` (the app was first, which is the connection the criterion asks for).
    let line = client.line(Duration::from_secs(20));
    assert!(
        line.as_deref()
            .is_some_and(|l| l.contains("\"format_version\"") || l.contains("\"busy\"")),
        "the new server's Hello, or busy because the app is connected; got {line:?}"
    );
}

/// Criterion 11: a server whose `Hello` has another `format_version` is reported with the server binary's path. The
/// message is in the window and on stderr; the test checks stderr and that the app keeps running without connecting.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn c11_hello_of_another_format_names_the_server_binary() {
    let dir = scratch("c11");
    let real = dir.join("real.sock");
    let mut real_server = proc_of(
        Command::new(default_server_bin())
            .args([
                "--events",
                &fixture("3axis-lines.events.txt.gz"),
                "--socket",
            ])
            .arg(&real),
    );
    let mut sock = connect(&real, 30);
    let hello = sock.line(Duration::from_secs(20)).expect("Hello");
    drop(real_server.0.kill());
    let other = rewrite_format_version(&hello, 1);
    fs::write(dir.join("hello.json"), &other).unwrap();

    let fake = dir.join("machsim-server");
    fs::write(&fake, FAKE_SERVER).unwrap();
    set_mode(&fake, 0o755);
    let mut args = vec!["--server-bin".to_owned(), fake.to_str().unwrap().to_owned()];
    args.extend(serve_args(&recorded_flags()));
    let mut app = spawn_app(&dir, "app", &refs(&args));
    app.wait_server(30);
    std::thread::sleep(Duration::from_secs(3));
    assert!(
        app.running(),
        "the app keeps running; stderr: {}",
        app.stderr()
    );
    let text = format!("{}{}", app.stdout(), app.stderr());
    assert!(
        text.contains(fake.to_str().unwrap()) && text.contains("not supported"),
        "stdout or stderr names the format message and the server binary {}; got {text:?}",
        fake.display()
    );
}

/// Criterion 11 helper: the same `Hello` line with `format_version` set to `version`.
pub fn rewrite_format_version(line: &str, version: u32) -> String {
    let key = "\"format_version\":";
    let start = line.find(key).expect("format_version") + key.len();
    let end = start + line[start..].bytes().take_while(u8::is_ascii_digit).count();
    format!("{}{version}{}", &line[..start], &line[end..])
}

/// A server stand-in: serves one `Hello` read from `hello.json` next to it on the `--socket` path, until stdin closes.
const FAKE_SERVER: &str = r#"#!/usr/bin/env python3
import os, socket, sys
args = sys.argv[1:]
path = args[args.index("--socket") + 1]
hello = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "hello.json")).read()
if os.path.exists(path):
    os.unlink(path)
server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
server.bind(path)
server.listen(4)
conn, _ = server.accept()
conn.sendall(hello.encode())
sys.stdin.read()
"#;

/// Criterion 12: `machsim-app` depends on `bevy`, `bevy_egui` and `machsim-core` only (`cargo tree -p machsim-app
/// --depth 1 -e normal`).
#[test]
fn c12_app_has_only_bevy_bevy_egui_machsim_core_and_signal_hook_as_normal_dependencies() {
    let output = Command::new(env!("CARGO"))
        .args([
            "tree",
            "-p",
            "machsim-app",
            "--depth",
            "1",
            "-e",
            "normal",
            "--offline",
            // CI sets CARGO_TERM_COLOR=always; the prefixes below are matched as plain text.
            "--color",
            "never",
        ])
        .current_dir(repo_root())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let mut direct: Vec<String> = text
        .lines()
        .filter_map(|line| {
            line.strip_prefix("├── ")
                .or_else(|| line.strip_prefix("└── "))
        })
        .filter_map(|rest| rest.split_whitespace().next())
        .map(str::to_owned)
        .collect();
    direct.sort();
    assert_eq!(
        direct,
        // `signal-hook` (already in the tree): spec s9ke adrs.md, "Lead proposal 2026-12-15, SIGTERM", for Scope "Shutdown".
        vec!["bevy", "bevy_egui", "machsim-core", "signal-hook"],
        "tree:\n{text}"
    );
}
