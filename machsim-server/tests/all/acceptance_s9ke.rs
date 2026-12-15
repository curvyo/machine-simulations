//! Black-box acceptance test of spec s9ke part A criterion 7: `--exit-on-stdin-eof` on the binary, with a real socket
//! client and a real stdin pipe.

use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::reap;

const BIN: &str = env!("CARGO_BIN_EXE_machsim-server");

fn fixture() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures/3axis-lines.events.txt.gz")
        .to_str()
        .unwrap()
        .to_owned()
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("s9-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Kills the server and its tree when dropped.
struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        reap::kill_tree(&mut self.0);
    }
}

fn start(socket: &Path, flags: &[&str]) -> Proc {
    Proc(
        Command::new(BIN)
            .args(["--events", &fixture()])
            .args(flags)
            .arg("--socket")
            .arg(socket)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    )
}

/// Connects (retrying up to 20 s) and reads the first line, `Hello`.
fn hello(socket: &Path) -> (UnixStream, String) {
    let end = Instant::now() + Duration::from_secs(20);
    let stream = loop {
        if let Ok(stream) = UnixStream::connect(socket) {
            break stream;
        }
        assert!(
            Instant::now() < end,
            "nothing listens at {}",
            socket.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let mut line = String::new();
    BufReader::new(stream.try_clone().unwrap())
        .read_line(&mut line)
        .unwrap();
    (stream, line)
}

/// Criterion 7: with the flag, closing stdin after the first client connected ends the server (exit 0, socket removed),
/// even though the client stays connected.
#[test]
fn c07_exit_on_stdin_eof_ends_the_server_with_exit_0_and_removes_the_socket() {
    let dir = scratch("c7");
    let socket = dir.join("s.sock");
    let mut server = start(&socket, &["--exit-on-stdin-eof"]);
    let (client, first) = hello(&socket);
    assert!(first.contains("\"format_version\""), "Hello: {first}");

    drop(server.0.stdin.take());
    let end = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = server.0.try_wait().unwrap() {
            break status;
        }
        assert!(
            Instant::now() < end,
            "the server still runs 5 s after its stdin closed"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(status.code(), Some(0), "exit code 0");
    assert!(!socket.exists(), "the socket file is removed");
    drop(client);
}

/// Criterion 7, the other half: without the flag a closed stdin changes nothing; the server still accepts clients.
#[test]
fn c07_without_the_flag_a_closed_stdin_changes_nothing() {
    let dir = scratch("c7b");
    let socket = dir.join("s.sock");
    let mut server = start(&socket, &[]);
    let (client, first) = hello(&socket);
    assert!(first.contains("\"format_version\""), "Hello: {first}");
    drop(server.0.stdin.take());
    std::thread::sleep(Duration::from_millis(1500));
    assert!(server.0.try_wait().unwrap().is_none(), "the server runs on");
    drop(client);
    let (second, again) = hello(&socket);
    assert!(
        again.contains("\"format_version\""),
        "a second client gets Hello"
    );
    drop(second);
}
