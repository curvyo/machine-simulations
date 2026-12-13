//! Spec avqf for the binary (criteria 12, 15, 16). The gate runs the tests against the stand-in
//! `tests/stand-in/g2core_stand_in.py`; the ones with the real g2core are `#[ignore]` (`g2core_live.rs` of the library
//! and the ones below, after `scripts/build_g2core.sh`). Criterion numbers refer to the specification.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use machsim_core::{ClockRate, FirmwareEvent, parse_events};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ctl-g2core-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A copy of the stand-in in `dir`, so that `leftovers(dir)` sees only one test's processes.
fn stand_in(dir: &Path) -> PathBuf {
    let copy = dir.join("g2core-program");
    std::fs::copy(root().join("tests/stand-in/g2core_stand_in.py"), &copy).unwrap();
    copy
}

/// A copy of the real program in `dir` (same reason as [`stand_in`]); `None` when it is not built.
fn real_copy(dir: &Path) -> PathBuf {
    let copy = dir.join("g2core-real");
    std::fs::copy(root().join("firmware/g2core/sim/build/g2core-sim"), &copy).unwrap();
    copy
}

fn script(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("g2core-script");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn ctl(extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .args(["--controller", "g2core"])
        .args(extra)
        .output()
        .unwrap()
}

fn stderr_line(output: &Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(text.trim().lines().count(), 1, "{text:?}");
    text
}

fn leftovers(pattern: &str) -> String {
    let output = Command::new("pgrep")
        .args(["-f", pattern])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn final_steps(events: &str) -> [i64; 3] {
    let mut sum = [0_i64; 3];
    for event in parse_events(events, ClockRate::GRBLHAL_SIM).unwrap() {
        if let FirmwareEvent::Step { axes, negative, .. } = event {
            for (axis, total) in sum.iter_mut().enumerate() {
                if axes.0 >> axis & 1 == 1 {
                    *total += if negative.0 >> axis & 1 == 1 { -1 } else { 1 };
                }
            }
        }
    }
    sum
}

fn fixture_program() -> String {
    root()
        .join("tests/fixtures/fluidnc-3axis.nc")
        .to_str()
        .unwrap()
        .to_owned()
}

#[test]
fn c16_tcp_pty_a_missing_gcode_and_a_real_time_speed_are_refused_in_one_line() {
    let program = fixture_program();
    for (extra, reason) in [
        (vec!["--tcp", "0"], "batch only"),
        (vec!["--pty", "--gcode", program.as_str()], "batch only"),
        (vec![], "--gcode is required"),
        (
            vec!["--gcode", program.as_str(), "--speed", "1"],
            "simulated clock",
        ),
    ] {
        let mut args = vec!["--events", "x.txt"];
        args.extend(extra.iter().copied());
        let output = ctl(&args);
        assert!(!output.status.success(), "{extra:?}");
        assert!(stderr_line(&output).contains(reason), "{extra:?}");
    }
}

#[test]
fn c16_speed_zero_is_accepted_and_a_missing_build_names_the_script() {
    let output = ctl(&[
        "--gcode",
        &fixture_program(),
        "--speed",
        "0",
        "--firmware",
        "/nonexistent/g2core-sim",
        "--events",
        "x.txt",
    ]);
    assert!(!output.status.success());
    let line = stderr_line(&output);
    assert!(line.contains("scripts/build_g2core.sh"), "{line}");
}

#[test]
fn c16_an_unknown_controller_lists_the_four() {
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--controller", "foo", "--events", "x.txt"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&output.stderr).contains("grblhal, linuxcnc, fluidnc, g2core"));
}

#[test]
fn c15_the_stand_in_runs_a_job_prints_the_batch_line_first_and_the_events_sum_to_the_position() {
    let dir = scratch("job");
    let events = dir.join("out.txt");
    let raw = dir.join("raw");
    let started = Instant::now();
    let output = ctl(&[
        "--firmware",
        stand_in(&dir).to_str().unwrap(),
        "--gcode",
        &fixture_program(),
        "--events",
        events.to_str().unwrap(),
        "--raw",
        raw.to_str().unwrap(),
    ]);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(stdout, format!("batch g2core {}\n", events.display()));
    let text = std::fs::read_to_string(&events).unwrap();
    assert!(text.ends_with('\n'));
    // The stand-in draws no arc (G2): the program ends where it ends, at X0 Y0 Z5.
    assert_eq!(final_steps(&text), [0, 0, 1250]);
    assert!(raw.join("steps.txt").is_file() && raw.join("recording.jsonl").is_file());
    assert_eq!(leftovers(dir.to_str().unwrap()), "", "no process left over");
}

#[test]
fn c15_the_rebased_file_is_written_from_the_events() {
    let dir = scratch("rebased");
    let (events, rebased) = (dir.join("out.txt"), dir.join("rebased.txt"));
    let output = ctl(&[
        "--firmware",
        stand_in(&dir).to_str().unwrap(),
        "--gcode",
        &fixture_program(),
        "--events",
        events.to_str().unwrap(),
        "--rebased",
        rebased.to_str().unwrap(),
    ]);
    assert!(output.status.success());
    let text = std::fs::read_to_string(&rebased).unwrap();
    assert!(!text.contains(" I "), "the idle markers are consumed");
    assert_eq!(final_steps(&text), [0, 0, 1250]);
}

#[test]
fn c12_rejected_lines_go_to_stderr_one_each_and_the_exit_code_stays_zero() {
    let dir = scratch("g81");
    let gcode = dir.join("g81.nc");
    std::fs::write(&gcode, "G0 X1\nG81 X2 Z-1 R1\nG0 X0\nG81 X3\n").unwrap();
    let events = dir.join("out.txt");
    let output = ctl(&[
        "--firmware",
        stand_in(&dir).to_str().unwrap(),
        "--gcode",
        gcode.to_str().unwrap(),
        "--events",
        events.to_str().unwrap(),
    ]);
    assert!(output.status.success());
    let lines: Vec<String> = String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("line 2") && lines[0].contains("G81 X2 Z-1 R1"));
    assert!(lines[0].contains("Gcode command unsupported"));
    assert!(lines[1].contains("line 4"));
    assert_eq!(
        final_steps(&std::fs::read_to_string(&events).unwrap()),
        [0, 0, 0]
    );
}

#[test]
fn c12_a_program_g2core_rejects_whole_exits_non_zero_without_an_event_file() {
    let dir = scratch("whole");
    let gcode = dir.join("g81.nc");
    std::fs::write(&gcode, "G81 X2\nG81 X3\n").unwrap();
    let events = dir.join("out.txt");
    let output = ctl(&[
        "--firmware",
        stand_in(&dir).to_str().unwrap(),
        "--gcode",
        gcode.to_str().unwrap(),
        "--events",
        events.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(stderr_line(&output).contains("rejected every line"));
    assert!(!events.exists());
}

#[test]
fn c16_a_missing_program_and_a_failing_simulator_are_one_line_and_leave_nothing() {
    let dir = scratch("failing");
    let events = dir.join("out.txt");
    let output = ctl(&[
        "--firmware",
        stand_in(&dir).to_str().unwrap(),
        "--gcode",
        dir.join("nope.nc").to_str().unwrap(),
        "--events",
        events.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(stderr_line(&output).contains("nope.nc"));
    let output = ctl(&[
        "--firmware",
        script(&dir, "echo it broke >&2; exit 3").to_str().unwrap(),
        "--gcode",
        &fixture_program(),
        "--events",
        events.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(stderr_line(&output).contains("it broke"));
    assert!(!events.exists());
    assert_eq!(leftovers(dir.to_str().unwrap()), "");
}

#[test]
fn c16_sigterm_stops_the_run_cleanly_exits_zero_and_leaves_no_process_and_no_file() {
    let dir = scratch("sigterm");
    let events = dir.join("out.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--controller", "g2core", "--firmware"])
        .arg(script(&dir, "sleep 600 & wait"))
        .args(["--gcode", &fixture_program()])
        .args(["--events", events.to_str().unwrap()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(
        !leftovers(dir.to_str().unwrap()).is_empty(),
        "the child runs"
    );
    Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    let status = child.wait().unwrap();
    assert!(status.success(), "{status}");
    assert!(!events.exists());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(leftovers(dir.to_str().unwrap()), "", "no process left over");
}

#[test]
fn c16_a_machine_with_a_tool_setter_needs_grblhal() {
    let dir = scratch("setter");
    let output = ctl(&[
        "--firmware",
        stand_in(&dir).to_str().unwrap(),
        "--gcode",
        &fixture_program(),
        "--config",
        root().join("config").to_str().unwrap(),
        "--machine",
        "probe-router",
        "--events",
        "x.txt",
    ]);
    assert!(!output.status.success());
    assert!(stderr_line(&output).contains("needs --controller grblhal"));
}

#[test]
#[ignore = "needs g2core from scripts/build_g2core.sh (criteria 3, 15)"]
fn c15_a_job_with_the_real_g2core_ends_within_one_step_of_the_final_position_in_under_ten_seconds()
{
    let dir = scratch("real-job");
    let events = dir.join("out.txt");
    let started = Instant::now();
    let output = ctl(&[
        "--gcode",
        &fixture_program(),
        "--events",
        events.to_str().unwrap(),
    ]);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("batch g2core {}\n", events.display())
    );
    let found = final_steps(&std::fs::read_to_string(&events).unwrap());
    for (axis, expected) in found.iter().zip([0, 0, 1250]) {
        assert!((axis - expected).abs() <= 1, "{found:?}");
    }
    assert_eq!(leftovers(dir.to_str().unwrap()), "");
}

#[test]
#[ignore = "needs g2core from scripts/build_g2core.sh (criterion 12)"]
fn c12_the_real_g2core_rejects_g81_and_the_run_goes_on() {
    let dir = scratch("real-g81");
    let events = dir.join("out.txt");
    let output = ctl(&[
        "--firmware",
        real_copy(&dir).to_str().unwrap(),
        "--gcode",
        root()
            .join("tests/fixtures/grblhal-3axis.nc")
            .to_str()
            .unwrap(),
        "--events",
        events.to_str().unwrap(),
    ]);
    assert!(output.status.success());
    let lines = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        lines
            .lines()
            .any(|l| l.contains("line 22") && l.contains("G98 G81")),
        "{lines}"
    );
    let found = final_steps(&std::fs::read_to_string(&events).unwrap());
    assert!((found[2] - 1250).abs() <= 1, "{found:?}");
}

#[test]
#[ignore = "needs g2core from scripts/build_g2core.sh (criterion 16)"]
fn c16_sigterm_with_the_real_g2core_leaves_no_process() {
    let dir = scratch("real-sigterm");
    let events = dir.join("out.txt");
    // A long program: 40 moves of 30 s each keep the simulator busy for about a minute of wall time.
    std::fs::write(dir.join("long.nc"), "G1 X300 F600\nG1 X0 F600\n".repeat(20)).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--controller", "g2core", "--firmware"])
        .arg(real_copy(&dir))
        .arg("--gcode")
        .arg(dir.join("long.nc"))
        .args(["--events", events.to_str().unwrap()])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        !leftovers(dir.to_str().unwrap()).is_empty(),
        "the simulator runs"
    );
    Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(child.wait().unwrap().success());
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(leftovers(dir.to_str().unwrap()), "");
    assert!(!events.exists());
}
