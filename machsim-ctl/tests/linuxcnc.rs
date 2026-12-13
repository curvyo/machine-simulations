//! Acceptance tests of spec td2h part B for the binary (criteria 10 to 13). The gate runs the ones that need no LinuxCNC;
//! those with the real LinuxCNC are `#[ignore]` (run once with `cargo nextest run --workspace --run-ignored only`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use machsim_core::{ClockRate, FirmwareEvent, parse_events};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ctl-lcnc-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ctl(extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .args(extra)
        .output()
        .unwrap()
}

fn stderr_line(output: &Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(text.trim().lines().count(), 1, "{text:?}");
    text
}

fn leftovers() -> String {
    let output = Command::new("pgrep")
        .args([
            "-l",
            "-x",
            "linuxcnc|linuxcncrsh|milltask|rtapi_app|halsampler",
        ])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn c11_a_speed_other_than_1_is_refused_in_one_line() {
    for speed in ["0", "2"] {
        let output = ctl(&[
            "--controller",
            "linuxcnc",
            "--speed",
            speed,
            "--events",
            "x.txt",
        ]);
        assert!(!output.status.success());
        assert!(stderr_line(&output).contains("real time only"));
    }
}

#[test]
fn c12_pty_is_refused_in_one_line() {
    let output = ctl(&["--controller", "linuxcnc", "--pty", "--events", "x.txt"]);
    assert!(!output.status.success());
    assert!(stderr_line(&output).contains("no serial protocol"));
}

#[test]
fn c13_a_missing_install_is_one_line_naming_the_build_script() {
    let output = ctl(&[
        "--controller",
        "linuxcnc",
        "--firmware",
        "/nonexistent/linuxcnc-env.sh",
        "--events",
        "x.txt",
    ]);
    assert!(!output.status.success());
    assert!(stderr_line(&output).contains("scripts/build_linuxcnc.sh"));
}

#[test]
fn an_unknown_controller_is_refused_and_the_message_lists_the_three() {
    let output = ctl(&["--controller", "foo", "--events", "x.txt"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr_line(&output).contains("grblhal, linuxcnc, fluidnc"));
}

#[test]
#[ignore = "needs LinuxCNC from scripts/build_linuxcnc.sh and takes about 45 s (criterion 10, 13)"]
fn c10_a_job_runs_to_its_end_and_writes_events_that_sum_to_the_final_position() {
    let events = scratch("job").join("out.txt");
    let output = ctl(&[
        "--controller",
        "linuxcnc",
        "--gcode",
        root()
            .join("tests/fixtures/grblhal-3axis.nc")
            .to_str()
            .unwrap(),
        "--events",
        events.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(stdout.starts_with("tcp 127.0.0.1:"), "{stdout:?}");
    assert!(stdout.contains("position 0.000 0.000 5.000"), "{stdout:?}");
    let parsed = parse_events(
        &std::fs::read_to_string(&events).unwrap(),
        ClockRate::GRBLHAL_SIM,
    )
    .unwrap();
    let mut sum = [0_i64; 3];
    for event in parsed {
        if let FirmwareEvent::Step { axes, negative, .. } = event {
            for (axis, total) in sum.iter_mut().enumerate() {
                if axes.0 >> axis & 1 == 1 {
                    *total += if negative.0 >> axis & 1 == 1 { -1 } else { 1 };
                }
            }
        }
    }
    assert_eq!(sum, [0, 0, 1250]);
    assert_eq!(leftovers(), "", "processes left over");
}

#[test]
#[ignore = "needs LinuxCNC from scripts/build_linuxcnc.sh and takes about 30 s (criterion 13)"]
fn c13_sigterm_leaves_no_process_behind() {
    let events = scratch("sigterm").join("out.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args([
            "run",
            "--controller",
            "linuxcnc",
            "--events",
            events.to_str().unwrap(),
        ])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_secs(25));
    Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    child.wait().unwrap();
    assert_eq!(leftovers(), "", "processes left over");
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/linuxcnc")
}

#[test]
fn c10_16_the_stand_in_runs_the_controller_path_and_the_events_are_the_converted_recording() {
    let events = scratch("stand-in").join("out.txt");
    let output = ctl(&[
        "--controller",
        "linuxcnc",
        "--firmware",
        stand_in().to_str().unwrap(),
        "--gcode",
        root()
            .join("tests/fixtures/linuxcnc-min.nc")
            .to_str()
            .unwrap(),
        "--events",
        events.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(stdout.starts_with("tcp 127.0.0.1:"), "{stdout:?}");
    assert!(stdout.contains("position 0.000 0.000 0.000"), "{stdout:?}");
    assert_eq!(
        std::fs::read_to_string(&events).unwrap(),
        std::fs::read_to_string(root().join("tests/fixtures/linuxcnc-min.events.txt")).unwrap()
    );
    assert_eq!(leftovers(), "", "processes left over");
}

#[test]
fn c13_linuxcnc_exiting_early_is_one_line_with_the_cause() {
    let events = scratch("early").join("out.txt");
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--controller", "linuxcnc", "--firmware"])
        .arg(stand_in())
        .args(["--events", events.to_str().unwrap()])
        .env("MACHSIM_STAND_IN", "exit-early")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(stderr_line(&output).contains("exited early"));
    assert_eq!(leftovers(), "", "processes left over");
}

/// The listening TCP sockets of `ss -ltnp` that belong to `linuxcncrsh`.
fn rsh_listeners() -> Vec<String> {
    let output = Command::new("ss").args(["-ltnp"]).output().unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|l| l.contains("linuxcncrsh"))
        .map(str::to_owned)
        .collect()
}

#[test]
#[ignore = "td2h criterion 12: needs the patched LinuxCNC from scripts/build_linuxcnc.sh and takes about 30 s"]
fn c12_nothing_listens_on_a_non_loopback_address_while_a_job_runs() {
    use std::io::{BufRead, BufReader};
    let events = scratch("loopback").join("out.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args([
            "run",
            "--controller",
            "linuxcnc",
            "--events",
            events.to_str().unwrap(),
        ])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut first)
        .unwrap();
    let listeners = rsh_listeners();
    Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    child.wait().unwrap();
    assert!(first.starts_with("tcp 127.0.0.1:"), "{first:?}");
    assert!(!listeners.is_empty(), "no linuxcncrsh listener seen");
    for line in &listeners {
        assert!(line.contains(" 127.0.0.1:"), "{line}");
    }
    assert_eq!(leftovers(), "", "processes left over");
}

/// One run driven by a sender that types MDI lines and waits `pause` seconds between the two moves.
fn driven_run(name: &str, pause: u64) -> String {
    use std::io::{BufRead, BufReader, Write};
    let dir = scratch(name);
    let (events, rebased) = (dir.join("out.txt"), dir.join("rebased.txt"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args([
            "run",
            "--controller",
            "linuxcnc",
            "--events",
            events.to_str().unwrap(),
        ])
        .args(["--rebased", rebased.to_str().unwrap()])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut first)
        .unwrap();
    let address = first.trim().strip_prefix("tcp ").unwrap().to_owned();
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    let mut send = |line: &str, wait: u64| {
        stream.write_all(format!("{line}\r\n").as_bytes()).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(wait));
    };
    for line in [
        "hello EMC machsim 1.0",
        "set enable EMCTOO",
        "set estop off",
        "set machine on",
        "set mode mdi",
    ] {
        send(line, 1);
    }
    send("set mdi G21 G90", 1);
    send("set mdi G1 X5 F600", pause);
    send("set mdi G1 X0 F600", 3);
    Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    child.wait().unwrap();
    std::fs::read_to_string(&rebased).unwrap()
}

#[test]
#[ignore = "td2h criterion 15: needs LinuxCNC from scripts/build_linuxcnc.sh and takes about 2 minutes"]
fn c15_two_driven_runs_with_a_wait_between_two_lines_give_the_same_rebased_motion() {
    let a = driven_run("driven-a", 5);
    let b = driven_run("driven-b", 12);
    let ticks = |text: &str| -> Vec<u64> {
        text.lines()
            .filter(|l| l.split_whitespace().nth(1) == Some("S"))
            .map(|l| l.split_whitespace().next().unwrap().parse().unwrap())
            .collect()
    };
    let (a, b) = (ticks(&a), ticks(&b));
    assert_eq!(a.len(), 2500, "5 mm out and back is 2500 steps");
    assert_eq!(a.len(), b.len());
    // 2 base periods are 800 ticks; the intervals, not the sums, are compared.
    let differing = a
        .windows(2)
        .zip(b.windows(2))
        .filter(|(x, y)| (x[1] - x[0]).abs_diff(y[1] - y[0]) > 800)
        .count();
    assert!(
        differing * 1000 <= a.len(),
        "{differing} of {} intervals differ",
        a.len()
    );
    assert_eq!(leftovers(), "", "processes left over");
}
