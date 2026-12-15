//! Black-box process tests of spec s9ke part B for the app (criterion 25, the parts a process can show): `--serve` without
//! passed flags starts an idle server; `--socket` to a server started by hand with run flags starts nothing and leaves that
//! run alone. The start screen's pixels are not checked here (see the report of the tester run).

use std::time::Duration;

use super::tester_s9ke_support::{
    Proc, cmdline, default_server_bin, fixture, flag_value, repo_root, scratch, spawn_app,
};
use std::process::Command;

/// Criterion 25: `machsim-app --serve` without passed flags starts a server with no run flags; its socket answers Hello
/// with source none and run null (the start screen is then shown over the idle server).
#[test]
#[ignore = "needs a display: run with xvfb-run (the screenshot job)"]
fn c25_serve_without_flags_starts_an_idle_server() {
    let dir = scratch("b25");
    let mut app = spawn_app(&dir, "idle", &["--serve"]);
    let server = app.wait_server(20);
    let command = cmdline(server).expect("the server's command line");
    assert!(
        !command
            .iter()
            .any(|arg| arg == "--events" || arg == "--live"),
        "the server was started with run flags: {command:?}"
    );
    let socket = flag_value(&command, "--socket");
    let mut sock = super::tester_s9ke_support::connect(&socket, 20);
    let hello = sock
        .line(Duration::from_secs(20))
        .expect("no Hello from the idle server");
    assert!(hello.contains("\"source\":\"none\""), "{hello}");
    assert!(hello.contains("\"run\":null"), "{hello}");
    assert!(app.running(), "the app ended when its idle server started");
}

/// Criterion 25: `machsim-app --socket <path>` with a server started by hand with run flags: the app starts no server, and
/// the run of that server goes on (the server stays up, with its run, while the app is open).
#[test]
#[ignore = "needs a display: run with xvfb-run (the screenshot job)"]
fn c25_socket_to_a_hand_started_run_server_starts_no_server_and_leaves_the_run() {
    let dir = scratch("b25s");
    let socket = dir.join("rt").join("hand.sock");
    let mut hand = Proc(
        Command::new(default_server_bin())
            .arg("--config")
            .arg(repo_root().join("config"))
            .args([
                "--events",
                &fixture("3axis-lines.events.txt.gz"),
                "--machine",
                "atc-router",
                "--socket",
            ])
            .arg(&socket)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut app = spawn_app(&dir, "sock", &["--socket", socket.to_str().unwrap()]);
    std::thread::sleep(Duration::from_secs(3));
    assert!(app.running(), "the app ended");
    assert!(
        app.servers().is_empty(),
        "the app started a server for a --socket it was given"
    );
    assert!(
        hand.0.try_wait().unwrap().is_none(),
        "the hand-started server ended while the app was open"
    );
}
