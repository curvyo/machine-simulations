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
fn controller_must_be_grblhal_or_linuxcnc() {
    let output = ctl(&["--controller", "fluidnc", "--events", "x.txt"]);
    assert_eq!(output.status.code(), Some(2));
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
