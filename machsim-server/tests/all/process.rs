//! Criterion 12: start-up errors, the socket file and the signals.

use std::os::unix::fs::PermissionsExt;

use crate::support::{Server, fixture, scratch};

fn assert_one_line_failure(server: &mut Server, mention: &str) {
    let (status, stderr) = server.wait(20);
    assert_eq!(status.code(), Some(1), "{stderr}");
    assert_eq!(stderr.trim().lines().count(), 1, "{stderr}");
    assert!(stderr.contains(mention), "{stderr}");
    assert!(!server.socket.exists());
}

#[test]
fn c12_a_missing_event_file_is_one_line_naming_it() {
    let dir = scratch("c12-missing");
    let mut server = Server::start(&dir, &["--events", "/nonexistent/events.txt"]);
    assert_one_line_failure(&mut server, "/nonexistent/events.txt");
}

#[test]
fn c12_a_parse_error_names_the_line() {
    let dir = scratch("c12-parse");
    let file = dir.join("bad.txt");
    std::fs::write(&file, "100 S 1 0\n200 S 1 0\n300 Q 1\n").unwrap();
    let mut server = Server::start(&dir, &["--events", file.to_str().unwrap()]);
    assert_one_line_failure(&mut server, "line 3");
}

#[test]
fn c12_an_unusable_socket_path_is_named() {
    let dir = scratch("c12-path");
    let events = fixture("stdin-min.events.txt");
    let child = std::process::Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .args([
            "--events",
            events.to_str().unwrap(),
            "--socket",
            "/nonexistent/dir/s.sock",
        ])
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut server = Server {
        child,
        socket: dir.join("none"),
    };
    assert_one_line_failure(&mut server, "/nonexistent/dir/s.sock");
}

#[test]
fn c12_a_socket_another_server_holds_is_refused_and_left_alone() {
    let dir = scratch("c12-held");
    let mut first = Server::recorded(&dir, "stdin-min.events.txt");
    drop(first.connect());
    let mut second = Server::recorded(&dir, "stdin-min.events.txt");
    let (status, stderr) = second.wait(20);
    assert_eq!(status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("held by another"), "{stderr}");
    assert!(
        first.socket.exists(),
        "the first server's socket is still there"
    );
    drop(first.connect());
}

#[test]
fn c12_a_stale_socket_file_is_replaced_and_the_mode_is_0600() {
    let dir = scratch("c12-stale");
    let mut first = Server::recorded(&dir, "stdin-min.events.txt");
    drop(first.connect());
    crate::reap::kill_tree(&mut first.child);
    assert!(first.socket.exists(), "a killed server leaves its file");
    let mut second = Server::recorded(&dir, "stdin-min.events.txt");
    drop(second.connect());
    let mode = std::fs::metadata(&second.socket)
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn c12_sigint_and_sigterm_remove_the_socket_and_exit_zero() {
    for signal in ["INT", "TERM"] {
        let dir = scratch(&format!("c12-{signal}"));
        let mut server = Server::recorded(&dir, "stdin-min.events.txt");
        drop(server.connect());
        server.signal(signal);
        let (status, stderr) = server.wait(20);
        assert_eq!(status.code(), Some(0), "{signal}: {stderr}");
        assert!(!server.socket.exists(), "{signal}: socket left behind");
    }
}

#[test]
fn issue22_help_prints_the_usage_and_exits_zero() {
    for flag in ["--help", "-h"] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_machsim-server"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(output.status.success(), "{flag}: {:?}", output.status);
        assert!(String::from_utf8_lossy(&output.stdout).starts_with("usage: machsim-server"));
    }
}

#[test]
fn td2h_c11_a_speed_other_than_1_is_refused_for_linuxcnc() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .args([
            "--live",
            "--controller",
            "linuxcnc",
            "--gcode",
            "x.nc",
            "--speed",
            "0",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("real time only"));
}

#[test]
fn p08pf_c12_a_real_time_speed_is_refused_for_fluidnc_and_zero_is_not() {
    let run = |speed: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_machsim-server"))
            .args([
                "--live",
                "--controller",
                "fluidnc",
                "--gcode",
                "x.nc",
                "--firmware",
                "/nonexistent/program",
                "--speed",
                speed,
            ])
            .output()
            .unwrap()
    };
    let refused = run("1");
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("no real-time pacing"));
    // Zero gets past the argument check and fails later, on the missing G-code file.
    let accepted = run("0");
    assert!(!String::from_utf8_lossy(&accepted.stderr).contains("no real-time pacing"));
}

#[test]
fn p08pf_c14_an_unknown_controller_exits_non_zero_listing_the_three() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .args(["--live", "--controller", "foo", "--gcode", "x.nc"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("grblhal, linuxcnc, fluidnc"));
}

#[test]
fn avqf_c16_a_real_time_speed_is_refused_for_g2core_and_zero_is_not() {
    let run = |speed: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_machsim-server"))
            .args([
                "--live",
                "--controller",
                "g2core",
                "--gcode",
                "x.nc",
                "--firmware",
                "/nonexistent/program",
                "--speed",
                speed,
            ])
            .output()
            .unwrap()
    };
    let refused = run("1");
    assert!(!refused.status.success());
    let message = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(message.contains("no real-time pacing"), "{message}");
    let accepted = run("0");
    assert!(!String::from_utf8_lossy(&accepted.stderr).contains("no real-time pacing"));
}

#[test]
fn avqf_c17_an_unknown_controller_lists_the_four() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .args(["--live", "--controller", "foo", "--gcode", "x.nc"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("grblhal, linuxcnc, fluidnc, g2core"));
}

#[test]
fn avqf_c16_a_missing_g2core_build_is_one_line_naming_the_script() {
    let dir = scratch("avqf-c16-missing");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .args(["--live", "--controller", "g2core", "--gcode"])
        .arg(crate::support::fixture("fluidnc-3axis.nc"))
        .args(["--firmware", "/nonexistent/program", "--socket"])
        .arg(dir.join("s.sock"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("scripts/build_g2core.sh"));
}
