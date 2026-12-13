//! Spec 08pf for the binary (criteria 10 to 13). The gate runs the tests against the stand-in
//! `tests/stand-in/fluidnc_stand_in.py`; the ones with the real FluidNC are `#[ignore]` (`cargo nextest run
//! --workspace --run-ignored only` after `scripts/build_fluidnc.sh`). Criterion numbers refer to the specification.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::cast_precision_loss)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use machsim_core::{ClockRate, FirmwareEvent, parse_events};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ctl-fluidnc-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A copy of the stand-in in `dir` (a symlink would be resolved), so that `leftovers(dir)` sees only one test's processes.
fn stand_in(dir: &Path) -> PathBuf {
    let link = dir.join("fluidnc-program");
    std::fs::copy(root().join("tests/stand-in/fluidnc_stand_in.py"), &link).unwrap();
    link
}

fn ctl(extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .args(["--controller", "fluidnc"])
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

/// Collects the pids of every descendant of `root_pid` until `stop` is set (polling /proc every 20 ms): what a run
/// started, whatever else runs on the machine.
fn watch_descendants(
    root_pid: u32,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::thread::JoinHandle<std::collections::BTreeSet<u32>> {
    std::thread::spawn(move || {
        let mut seen = std::collections::BTreeSet::new();
        loop {
            let mut todo = vec![root_pid];
            while let Some(pid) = todo.pop() {
                let children = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))
                    .unwrap_or_default();
                for child in children
                    .split_whitespace()
                    .filter_map(|c| c.parse::<u32>().ok())
                {
                    if seen.insert(child) {
                        todo.push(child);
                    }
                }
            }
            if stop.load(std::sync::atomic::Ordering::SeqCst) {
                return seen;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    })
}

/// Runs `machsim-ctl run --controller fluidnc` and returns its output with the pids it started.
fn ctl_watched(extra: &[&str]) -> (Output, std::collections::BTreeSet<u32>) {
    let child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .args(["--controller", "fluidnc"])
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watcher = watch_descendants(child.id(), stop.clone());
    let output = child.wait_with_output().unwrap();
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    (output, watcher.join().unwrap())
}

/// The pids of `started` that are still alive after a grace period of 5 s (a killed process group needs a moment).
fn alive_after_grace(started: &std::collections::BTreeSet<u32>) -> Vec<u32> {
    let end = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let alive: Vec<u32> = started
            .iter()
            .copied()
            .filter(|pid| {
                std::fs::read_to_string(format!("/proc/{pid}/stat"))
                    .is_ok_and(|stat| !stat.contains(") Z "))
            })
            .collect();
        if alive.is_empty() || std::time::Instant::now() > end {
            return alive;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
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

#[test]
fn c12_a_real_time_speed_is_refused_in_one_line_and_zero_is_not() {
    let output = ctl(&["--speed", "1", "--events", "x.txt"]);
    assert!(!output.status.success());
    assert!(stderr_line(&output).contains("no real-time pacing"));
    let dir = scratch("speed0");
    let output = ctl(&[
        "--speed",
        "0",
        "--firmware",
        stand_in(&dir).to_str().unwrap(),
        "--gcode",
        root().join("tests/fixtures/hold.nc").to_str().unwrap(),
        "--events",
        dir.join("e.txt").to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn c13_a_missing_build_is_one_line_naming_the_script() {
    let output = ctl(&["--firmware", "/nonexistent/program", "--events", "x.txt"]);
    assert!(!output.status.success());
    assert!(stderr_line(&output).contains("scripts/build_fluidnc.sh"));
}

#[test]
fn a_tool_setter_machine_needs_grblhal() {
    let dir = scratch("setter");
    let output = ctl(&[
        "--firmware",
        stand_in(&dir).to_str().unwrap(),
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
fn c10_the_stand_in_runs_a_job_prints_the_port_first_and_the_events_sum_to_the_position() {
    let dir = scratch("job");
    let (events, tap) = (dir.join("out.txt"), dir.join("tap.txt"));
    let output = ctl(&[
        "--firmware",
        stand_in(&dir).to_str().unwrap(),
        "--gcode",
        root()
            .join("tests/fixtures/fluidnc-3axis.nc")
            .to_str()
            .unwrap(),
        "--events",
        events.to_str().unwrap(),
        "--tap",
        tap.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(stdout.starts_with("tcp 127.0.0.1:"), "{stdout:?}");
    let text = std::fs::read_to_string(&events).unwrap();
    // The stand-in has no arcs (G2): the program ends where it ends, at X0 Y0 Z5.
    assert_eq!(final_steps(&text), [0, 0, 1250]);
    assert!(std::fs::read_to_string(&tap).unwrap().ends_with('\n'));
    assert_eq!(leftovers(dir.to_str().unwrap()), "", "no process left over");
}

#[test]
fn c13_sigterm_after_a_clean_stop_exits_zero_with_a_full_last_line_and_no_process() {
    let dir = scratch("sigterm");
    let events = dir.join("out.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--controller", "fluidnc", "--firmware"])
        .arg(stand_in(&dir))
        .args(["--events", events.to_str().unwrap()])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_secs(2));
    Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    let status = child.wait().unwrap();
    assert!(status.success(), "{status}");
    assert!(std::fs::read_to_string(&events).unwrap().ends_with('\n'));
    assert_eq!(leftovers(dir.to_str().unwrap()), "", "no process left over");
}

#[test]
fn c13_a_program_line_fluidnc_rejects_stops_the_run_with_its_reply() {
    let dir = scratch("g81");
    let gcode = dir.join("g81.nc");
    std::fs::write(&gcode, "G0 X1\nG81 X2 Z-1 R1\n").unwrap();
    let output = ctl(&[
        "--firmware",
        stand_in(&dir).to_str().unwrap(),
        "--gcode",
        gcode.to_str().unwrap(),
        "--events",
        dir.join("out.txt").to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    let message = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        message.contains("G81") && message.contains("error:20"),
        "{message}"
    );
    assert_eq!(leftovers(dir.to_str().unwrap()), "");
}

#[test]
#[ignore = "needs FluidNC from scripts/build_fluidnc.sh (criterion 10, 13)"]
fn c10_a_job_runs_to_its_end_and_writes_events_that_sum_to_the_final_position() {
    let dir = scratch("real-job");
    let events = dir.join("out.txt");
    let (output, started) = ctl_watched(&[
        "--gcode",
        root()
            .join("tests/fixtures/fluidnc-3axis.nc")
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
    assert_eq!(
        final_steps(&std::fs::read_to_string(&events).unwrap()),
        [0, 0, 1250]
    );
    assert!(!started.is_empty(), "the run started no process");
    assert_eq!(alive_after_grace(&started), Vec::<u32>::new(), "left over");
}

#[test]
#[ignore = "needs FluidNC from scripts/build_fluidnc.sh (criterion 7)"]
fn c07_two_runs_write_identical_tap_files_and_identical_events() {
    let dir = scratch("real-twice");
    let mut results = Vec::new();
    for name in ["a", "b"] {
        let (events, tap) = (
            dir.join(format!("{name}.txt")),
            dir.join(format!("{name}.tap")),
        );
        let output = ctl(&[
            "--gcode",
            root()
                .join("tests/fixtures/fluidnc-3axis.nc")
                .to_str()
                .unwrap(),
            "--events",
            events.to_str().unwrap(),
            "--tap",
            tap.to_str().unwrap(),
        ]);
        assert!(output.status.success());
        results.push((
            std::fs::read(&tap).unwrap(),
            std::fs::read(&events).unwrap(),
        ));
    }
    assert!(results[0].0 == results[1].0, "tap files differ");
    assert!(results[0].1 == results[1].1, "event files differ");
}

#[test]
#[ignore = "needs FluidNC from scripts/build_fluidnc.sh (criterion 13)"]
fn c13_sigterm_leaves_no_process_behind_with_the_real_firmware() {
    let dir = scratch("real-sigterm");
    let events = dir.join("out.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--controller", "fluidnc", "--events"])
        .arg(&events)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watcher = watch_descendants(child.id(), stop.clone());
    std::thread::sleep(Duration::from_secs(4));
    Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(child.wait().unwrap().success());
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    let started = watcher.join().unwrap();
    assert!(std::fs::read_to_string(&events).unwrap().ends_with('\n'));
    assert!(!started.is_empty(), "the run started no process");
    assert_eq!(alive_after_grace(&started), Vec::<u32>::new(), "left over");
}

#[test]
#[ignore = "needs FluidNC from scripts/build_fluidnc.sh (criterion 8)"]
fn c08_a_dwell_keeps_two_seconds_and_a_waiting_sender_changes_nothing() {
    let dir = scratch("real-dwell");
    let gcode = dir.join("dwell.nc");
    std::fs::write(&gcode, "G21 G90\nG1 X2 F600\nG4 P2\nG1 X0\n").unwrap();
    let events = dir.join("out.txt");
    let rebased = dir.join("rebased.txt");
    let output = ctl(&[
        "--gcode",
        gcode.to_str().unwrap(),
        "--events",
        events.to_str().unwrap(),
        "--rebased",
        rebased.to_str().unwrap(),
    ]);
    assert!(output.status.success());
    let text = std::fs::read_to_string(&rebased).unwrap();
    let ticks: Vec<u64> = text
        .lines()
        .filter(|l| l.split(' ').nth(1) == Some("S"))
        .map(|l| l.split(' ').next().unwrap().parse().unwrap())
        .collect();
    // 500 steps out, the dwell, 500 steps back: the largest gap between two steps is the dwell plus the last step time.
    let widest = ticks.windows(2).map(|w| w[1] - w[0]).max().unwrap();
    let seconds = widest as f64 / 16_000_000.0;
    assert!((2.0..2.01).contains(&seconds), "{seconds}");
}
