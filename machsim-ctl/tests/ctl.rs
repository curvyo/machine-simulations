//! Acceptance tests of spec yq50 for the binary (criteria 1, 4, 7, 9, 12 and the rebased file of 14), run against the stand-in.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use machsim_core::{ClockRate, parse_events};

#[path = "../../tests/support/reap.rs"]
mod reap;

fn stand_in() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/stand-in/grblhal_stand_in.py")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ctl-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Ctl {
    child: Child,
    stdout: BufReader<std::process::ChildStdout>,
}

fn ctl(extra: &[&str]) -> Ctl {
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    Ctl { child, stdout }
}

impl Drop for Ctl {
    fn drop(&mut self) {
        reap::kill_tree(&mut self.child);
    }
}

impl Ctl {
    fn line(&mut self) -> String {
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        line
    }

    fn tcp(&mut self) -> TcpStream {
        let line = self.line();
        let address = line
            .trim()
            .strip_prefix("tcp ")
            .unwrap_or_else(|| panic!("{line:?}"));
        assert!(address.starts_with("127.0.0.1:"), "{line:?}");
        let stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream
    }

    fn finish(mut self) -> (std::process::ExitStatus, String) {
        let end = Instant::now() + Duration::from_secs(20);
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < end, "machsim-ctl did not exit");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut stderr = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        (status, stderr)
    }
}

fn say(stream: &mut TcpStream, text: &str) -> String {
    stream.write_all(text.as_bytes()).unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut all = String::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        all.push_str(&line);
        if line.starts_with("ok") || line.is_empty() {
            return all;
        }
    }
}

fn events_args(dir: &Path) -> (String, String) {
    (
        dir.join("events.txt").to_str().unwrap().to_owned(),
        stand_in().to_str().unwrap().to_owned(),
    )
}

fn parse(path: &Path) -> Vec<machsim_core::FirmwareEvent> {
    let text = std::fs::read_to_string(path).unwrap();
    assert!(
        text.is_empty() || text.ends_with('\n'),
        "ends with a full line"
    );
    parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap()
}

fn orphans(marker: &str) -> bool {
    Command::new("pgrep")
        .args(["-f", marker])
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
fn c01_c04_it_prints_the_port_serves_a_client_and_stops_on_sigterm() {
    let dir = scratch("c01");
    let (events, firmware) = events_args(&dir);
    let mut ctl = ctl(&["--tcp", "0", "--events", &events, "--firmware", &firmware]);
    let mut stream = ctl.tcp();
    assert!(say(&mut stream, "$I\n").contains("[VER:"));
    say(&mut stream, "G0 X1\n");
    let pid = ctl.child.id().to_string();
    assert!(
        Command::new("kill")
            .args(["-TERM", &pid])
            .status()
            .unwrap()
            .success()
    );
    let (status, stderr) = ctl.finish();
    assert!(status.success(), "{status} {stderr}");
    assert!(
        parse(&dir.join("events.txt")).len() >= 250,
        "250 steps of X1 at least"
    );
    assert!(!orphans(&events));
}

#[test]
fn c09_exit_when_idle_stops_after_the_client_has_finished() {
    let dir = scratch("c09");
    let (events, firmware) = events_args(&dir);
    let mut ctl = ctl(&[
        "--events",
        &events,
        "--firmware",
        &firmware,
        "--exit-when-idle",
    ]);
    let mut stream = ctl.tcp();
    say(&mut stream, "G0 X1\n");
    say(&mut stream, "G0 X0\n");
    drop(stream);
    let (status, stderr) = ctl.finish();
    assert!(status.success(), "{status} {stderr}");
    let steps = parse(&dir.join("events.txt"))
        .iter()
        .filter(|e| matches!(e, machsim_core::FirmwareEvent::Step { .. }))
        .count();
    assert_eq!(steps, 500, "250 steps out and 250 back");
    assert!(!orphans(&events));
}

#[test]
fn c07_a_missing_firmware_exits_non_zero_with_one_line_naming_the_build_script() {
    let dir = scratch("c07a");
    let events = dir.join("events.txt");
    let ctl = ctl(&[
        "--events",
        events.to_str().unwrap(),
        "--firmware",
        dir.join("nope").to_str().unwrap(),
    ]);
    let (status, stderr) = ctl.finish();
    assert_eq!(status.code(), Some(1));
    assert_eq!(stderr.trim().lines().count(), 1, "{stderr}");
    assert!(stderr.contains("scripts/build_grblhal.sh"), "{stderr}");
}

#[test]
fn c07_a_taken_port_and_an_early_exit_are_named() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let dir = scratch("c07b");
    let (events, firmware) = events_args(&dir);
    let (status, stderr) =
        ctl(&["--tcp", &port, "--events", &events, "--firmware", &firmware]).finish();
    assert_eq!(status.code(), Some(1));
    assert!(
        stderr.contains(&port) && stderr.trim().lines().count() == 1,
        "{stderr}"
    );
    assert!(!orphans(&events), "no simulator left behind");

    let (status, stderr) = ctl(&["--events", &events, "--firmware", "/bin/false"]).finish();
    assert_eq!(status.code(), Some(1));
    assert!(stderr.contains("exited early"), "{stderr}");
}

#[test]
fn bad_arguments_exit_with_2_and_one_line() {
    let (status, stderr) = ctl(&["--bogus"]).finish();
    assert_eq!(status.code(), Some(2));
    assert!(stderr.contains("usage:"));
}

#[test]
fn c12_pty_prints_a_device_path() {
    let dir = scratch("c12");
    let (events, firmware) = events_args(&dir);
    let mut ctl = ctl(&["--pty", "--events", &events, "--firmware", &firmware]);
    let line = ctl.line();
    let path = line
        .trim()
        .strip_prefix("pty ")
        .unwrap_or_else(|| panic!("{line:?}"));
    assert!(Path::new(path).exists(), "{path}");
    // SIGKILL on the command; the stand-in under it is killed with it.
    reap::kill_tree(&mut ctl.child);
}

#[test]
fn c14_the_rebased_file_has_no_markers_and_the_fixed_gap() {
    let dir = scratch("c14");
    let (events, firmware) = events_args(&dir);
    let rebased = dir.join("rebased.txt");
    let mut ctl = ctl(&[
        "--events",
        &events,
        "--firmware",
        &firmware,
        "--exit-when-idle",
        "--idle-gap",
        "2",
        "--rebased",
        rebased.to_str().unwrap(),
    ]);
    let mut stream = ctl.tcp();
    say(&mut stream, "G0 X0.004\n");
    std::thread::sleep(Duration::from_millis(600));
    say(&mut stream, "G0 X0.008\n");
    drop(stream);
    let (status, stderr) = ctl.finish();
    assert!(status.success(), "{status} {stderr}");
    let text = std::fs::read_to_string(&rebased).unwrap();
    assert!(!text.contains(" I "), "{text}");
    let ticks: Vec<u64> = text
        .lines()
        .map(|l| l.split(' ').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(ticks.len(), 2, "{text}");
    // The steps are exactly the gap apart, and the first one is the gap after tick 0: 2 s at 16 MHz.
    assert_eq!(ticks, vec![32_000_000, 64_000_000], "{text}");
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c01_c03_c09_live_the_spike_program_through_the_binary() {
    let dir = scratch("live");
    let events = dir.join("events.txt");
    let rebased = dir.join("rebased.txt");
    let mut ctl = ctl(&[
        "--events",
        events.to_str().unwrap(),
        "--setup",
        "$341=0",
        "--exit-when-idle",
        "--rebased",
        rebased.to_str().unwrap(),
    ]);
    let mut stream = ctl.tcp();
    assert!(say(&mut stream, "$I\n").contains("[VER:"));
    let program = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/grblhal-3axis.nc"),
    )
    .unwrap();
    for line in program.lines() {
        assert!(
            say(&mut stream, &format!("{line}\n")).contains("ok"),
            "{line}"
        );
        if line.contains("M6") {
            while !say_status(&mut stream).starts_with("<Tool") {}
            stream.write_all(b"~").unwrap();
        }
    }
    while !say_status(&mut stream).starts_with("<Idle") {}
    assert!(say_status(&mut stream).contains("MPos:0.000,0.000,5.000"));
    drop(stream);
    let (status, stderr) = ctl.finish();
    assert!(status.success(), "{status} {stderr}");
    let steps = parse(&events)
        .iter()
        .filter(|e| matches!(e, machsim_core::FirmwareEvent::Step { .. }))
        .count();
    assert_eq!(steps, 71_983);
    assert!(!std::fs::read_to_string(&rebased).unwrap().contains(" I "));
}

fn say_status(stream: &mut TcpStream) -> String {
    stream.write_all(b"?").unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line.starts_with('<') || line.is_empty() {
            return line;
        }
    }
}

#[test]
fn issue22_help_prints_the_usage_and_exits_zero() {
    for flag in ["--help", "-h"] {
        let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(output.status.success(), "{flag}: {:?}", output.status);
        assert!(String::from_utf8_lossy(&output.stdout).starts_with("usage: machsim-ctl"));
    }
}
