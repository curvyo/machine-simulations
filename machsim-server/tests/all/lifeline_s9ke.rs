//! Spec s9ke criterion 7: `--exit-on-stdin-eof` ends the server when its stdin closes, and only with the flag.

use std::process::{Command, Stdio};
use std::time::Duration;

use crate::support::{Server, fixture, scratch};

/// A recorded server whose stdin is a pipe held by the test; `flag` adds `--exit-on-stdin-eof`.
fn start(name: &str, flag: bool) -> (Server, std::process::ChildStdin) {
    let dir = scratch(name);
    let socket = dir.join("s.sock");
    let mut command = Command::new(env!("CARGO_BIN_EXE_machsim-server"));
    command
        .args([
            "--events",
            fixture("stdin-min.events.txt").to_str().unwrap(),
        ])
        .arg("--socket")
        .arg(&socket);
    if flag {
        command.arg("--exit-on-stdin-eof");
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    (Server { child, socket }, stdin)
}

#[test]
fn c7_closed_stdin_ends_the_server_as_sigterm_does() {
    let (mut server, stdin) = start("c7-flag", true);
    let client = server.connect();
    drop(stdin);
    let (status, stderr) = server.wait(6);
    assert_eq!(status.code(), Some(0), "exit 0 as on SIGTERM: {stderr}");
    assert!(!server.socket.exists(), "the socket file is removed");
    drop(client);
}

#[test]
fn c7_without_the_flag_a_closed_stdin_changes_nothing() {
    let (mut server, stdin) = start("c7-noflag", false);
    drop(server.connect());
    drop(stdin);
    std::thread::sleep(Duration::from_millis(1500));
    assert!(server.child.try_wait().unwrap().is_none(), "still running");
    drop(server.connect());
}
