//! Edge tests of spec s9ke part A through the app binary: a server that fails at start, very long server output, the
//! log retention of 20 files, unset XDG variables, Restart pressed twice, closing the window during server start, and
//! SIGTERM to the app. Black box; window tests are `#[ignore]`d for the screenshot job (`xvfb-run`).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::acceptance_s9ke::{is_log_name, log_files};
use crate::tester_s9ke_support::*;

/// A server that writes 600 lines of stderr and then waits for its stdin to close (the lifeline of criterion 7).
const LONG_SERVER: &str = r#"#!/usr/bin/env python3
import sys
for i in range(1, 601):
    print(f"long line {i:04d} " + "x" * 200, file=sys.stderr, flush=True)
sys.stdin.read()
"#;

/// A server that never listens: it waits for its stdin to close.
const SILENT_SERVER: &str = r"#!/usr/bin/env python3
import sys
sys.stdin.read()
";

fn fake_server(dir: &Path, text: &str) -> PathBuf {
    let path = dir.join("machsim-server");
    fs::write(&path, text).unwrap();
    set_mode(&path, 0o755);
    path
}

fn with_server_bin(bin: &Path, flags: &[String]) -> Vec<String> {
    let mut args = vec!["--server-bin".to_owned(), bin.to_str().unwrap().to_owned()];
    args.extend(serve_args(flags));
    args
}

fn logs_of(dir: &Path) -> PathBuf {
    dir.join("state").join("machsim").join("logs")
}

/// A server that fails at start: the app stays open, does not start the server again, and the log holds its error.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn e01_server_failing_at_start_keeps_the_app_open_and_is_logged() {
    let dir = scratch("e1");
    let args = serve_args(&[
        "--events".to_owned(),
        "/nonexistent/e1-missing.events.txt.gz".to_owned(),
    ]);
    let mut app = spawn_app(&dir, "app", &refs(&args));
    assert!(
        wait_until(30, || log_files(&logs_of(&dir))
            .iter()
            .any(|n| is_log_name(n))),
        "a log file appears"
    );
    std::thread::sleep(Duration::from_secs(4));
    assert!(
        app.running(),
        "the app stays open; stderr: {}",
        app.stderr()
    );
    assert!(
        app.servers().iter().all(|pid| !alive(*pid)),
        "no server is running"
    );
    let name = log_files(&logs_of(&dir))
        .into_iter()
        .find(|n| is_log_name(n))
        .unwrap();
    let text = fs::read_to_string(logs_of(&dir).join(&name)).unwrap();
    assert!(
        text.contains("e1-missing"),
        "the log holds the server's error; log {name}: {text}"
    );
}

/// A server writing 600 lines: the log holds all of them in order and the app stays responsive.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn e02_six_hundred_lines_of_server_output_are_all_logged_in_order() {
    let dir = scratch("e2");
    let bin = fake_server(&dir, LONG_SERVER);
    let mut app = spawn_bin(
        &app_bin(),
        &dir,
        "app",
        &refs(&with_server_bin(&bin, &recorded_flags())),
        &[],
    );
    let found = wait_until(30, || {
        log_files(&logs_of(&dir)).iter().any(|name| {
            is_log_name(name)
                && fs::read_to_string(logs_of(&dir).join(name))
                    .is_ok_and(|t| t.lines().count() >= 600)
        })
    });
    assert!(found, "the log holds 600 lines");
    let name = log_files(&logs_of(&dir))
        .into_iter()
        .find(|n| is_log_name(n))
        .unwrap();
    let text = fs::read_to_string(logs_of(&dir).join(&name)).unwrap();
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with("long line"))
        .collect();
    assert_eq!(lines.len(), 600, "600 lines in the log");
    for (index, line) in lines.iter().enumerate() {
        assert!(
            line.starts_with(&format!("long line {:04} ", index + 1)),
            "line {} is out of order: {line:.40}",
            index + 1
        );
    }
    assert!(
        app.running(),
        "the app keeps running; stderr: {}",
        app.stderr()
    );
    app.sigkill();
}

/// Ten or more old logs: 25 old files and one new make 20 files, the newest ones, the new file included.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn e03_at_most_twenty_log_files_are_kept_and_the_oldest_are_removed() {
    let dir = scratch("e3");
    let logs = logs_of(&dir);
    fs::create_dir_all(&logs).unwrap();
    for n in 1..=25 {
        fs::write(
            logs.join(format!("server-20200101-0000{n:02}-1.log")),
            "old\n",
        )
        .unwrap();
    }
    let args = serve_args(&[
        "--events".to_owned(),
        "/nonexistent/e3.events.txt.gz".to_owned(),
    ]);
    let mut app = spawn_app(&dir, "app", &refs(&args));
    let settled = wait_until(10, || {
        let names = log_files(&logs);
        names.len() == 20 && names.iter().any(|n| !n.starts_with("server-20200101"))
    });
    let names = log_files(&logs);
    assert!(settled, "20 files remain; files: {names:?}");
    for n in 1..=6 {
        assert!(
            !names.contains(&format!("server-20200101-0000{n:02}-1.log")),
            "old file {n} is removed"
        );
    }
    for n in 7..=25 {
        assert!(
            names.contains(&format!("server-20200101-0000{n:02}-1.log")),
            "old file {n} is kept"
        );
    }
    assert!(
        names
            .iter()
            .any(|n| is_log_name(n) && !n.starts_with("server-20200101")),
        "the new file is kept"
    );
    assert!(
        app.running(),
        "the window stays open after the server failed"
    );
}

/// `XDG_RUNTIME_DIR` and `XDG_STATE_HOME` unset: the private folder is under `/tmp` with the uid, the log under
/// `~/.local/state/machsim/logs/`.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn e04_unset_xdg_variables_fall_back_to_tmp_and_home() {
    let dir = scratch("e4");
    let flags = recorded_flags();
    let mut app = spawn_bin(
        &app_bin(),
        &dir,
        "app",
        &refs(&serve_args(&flags)),
        &[("XDG_RUNTIME_DIR", None), ("XDG_STATE_HOME", None)],
    );
    let server = app.wait_server(30);
    let uid = own_uid(&dir);
    let folder = PathBuf::from(format!("/tmp/machsim-app-{uid}-{}", app.pid()));
    let cleanup = Cleanup(folder.clone());
    let socket = folder.join("server.sock");
    let got = wait_until(20, || socket.exists());
    assert!(got, "the socket lies in {}", folder.display());
    let logs = dir
        .join("home")
        .join(".local")
        .join("state")
        .join("machsim")
        .join("logs");
    let found = wait_until(10, || log_files(&logs).iter().any(|n| is_log_name(n)));
    assert!(found, "a log file is in {}", logs.display());
    let mut client = connect(&socket, 30);
    assert!(client.line(Duration::from_secs(20)).is_some(), "Hello");
    drop(cleanup);
    assert!(server > 0);
    app.sigkill();
}

/// Removes a `/tmp` folder of the test when dropped.
struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

/// Restart (Enter) pressed twice: exactly one new server child runs afterwards, and the app connects to it.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn e05_restart_pressed_twice_starts_exactly_one_server() {
    let dir = scratch("e5");
    let flags = recorded_flags();
    let mut app = spawn_app(&dir, "app", &refs(&serve_args(&flags)));
    let first = app.wait_server(30);
    assert!(
        !wait_window(app.pid(), 20).is_empty(),
        "the app has a window"
    );
    kill(first, "KILL");
    assert!(wait_until(5, || !alive(first)), "the first server is gone");
    std::thread::sleep(Duration::from_secs(2));
    press(app.pid(), "Return");
    press(app.pid(), "Return");
    std::thread::sleep(Duration::from_secs(4));
    let live: Vec<u32> = app
        .servers()
        .into_iter()
        .filter(|pid| alive(*pid))
        .collect();
    assert_eq!(
        live.len(),
        1,
        "exactly one live server after two Restart presses: {live:?}"
    );
    let socket = flag_value(&cmdline(live[0]).unwrap(), "--socket");
    let mut client = connect(&socket, 30);
    assert!(client.line(Duration::from_secs(20)).is_some(), "Hello");
    assert!(app.running(), "the app runs");
}

/// Closing the window while the server starts (its socket not yet listening): the server and the private folder are
/// gone within 6 s.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn e06_closing_the_window_during_server_start_stops_the_server() {
    let dir = scratch("e6");
    let bin = fake_server(&dir, SILENT_SERVER);
    let mut app = spawn_bin(
        &app_bin(),
        &dir,
        "app",
        &refs(&with_server_bin(&bin, &recorded_flags())),
        &[],
    );
    let server = app.wait_server(30);
    let folder = dir.join("rt").join(format!("machsim-app-{}", app.pid()));
    assert!(
        !wait_window(app.pid(), 20).is_empty(),
        "the app has a window"
    );
    close_windows(app.pid());
    let gone = wait_until(6, || !alive(server) && !folder.exists());
    assert!(
        gone,
        "within 6 s: server alive={}, folder exists={}",
        alive(server),
        folder.exists()
    );
    app.wait_exit(6);
}

/// SIGTERM to the app (spec s9ke, Scope "Shutdown"): the server's stdin closes, it stops within 6 s and the private
/// folder is removed.
#[test]
#[ignore = "needs a display: run with xvfb-run --run-ignored only"]
fn e07_sigterm_to_the_app_stops_the_server_and_removes_the_folder() {
    let dir = scratch("e7");
    let flags = recorded_flags();
    let mut app = spawn_app(&dir, "app", &refs(&serve_args(&flags)));
    let server = app.wait_server(30);
    let folder = dir.join("rt").join(format!("machsim-app-{}", app.pid()));
    assert!(
        wait_until(20, || folder.join("server.sock").exists()),
        "the socket exists"
    );
    kill(app.pid(), "TERM");
    let gone = wait_until(6, || !alive(server) && !folder.exists());
    assert!(
        gone,
        "within 6 s after SIGTERM: server alive={}, folder exists={}",
        alive(server),
        folder.exists()
    );
    app.wait_exit(6);
}

/// A conflicting command line (no display needed) leaves no private folder or socket behind.
#[test]
fn e08_no_private_folder_is_left_by_a_conflicting_command_line() {
    let dir = scratch("e8");
    let mut app = spawn_bin(
        &app_bin(),
        &dir,
        "app",
        &["--serve", "--socket", "x.sock"],
        &[("DISPLAY", None), ("WAYLAND_DISPLAY", None)],
    );
    assert_eq!(app.wait_exit(10).code(), Some(2));
    assert!(
        fs::read_dir(dir.join("rt")).unwrap().next().is_none(),
        "nothing in the runtime dir"
    );
}
