//! Issue 140: the lines of one tick come in the order in which the firmware does things, in every run. Two faults of the patched
//! simulator gave another order in some runs of the same program:
//!
//! - the empty `W` of the last `M6` of the manual tool change (modes 1 and 2) was written by the simulator thread when the last byte
//!   of the message had left the simulated UART, about 9 byte slots after the grbl thread had put it in the send buffer; `T 2` and
//!   `R idle` are written by the grbl thread. It is now written where the grbl thread puts the message in the buffer;
//! - at a held start (`start` with a `duration`, pressed at a program line) the press starts a timer in simulated time, the line that
//!   the press lets go comes in host time: the clock now waits for it (and for the grbl thread to take it) before the release is
//!   written, so `R run` falls between the press and the release, not before or after, and the release is on the same tick.
//!
//! Every test runs its case several times, each run in its own process, and compares the files with each other and the order with the
//! one the firmware source gives. Needs `firmware/grblhal-sim/build/grblHAL_sim` from `scripts/build_grblhal.sh` and
//! `cargo build -p machsim-ctl` (the test takes the binary of its own build).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const RUNS: usize = 4;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("o140-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs `make(i)` for `RUNS` runs at once; returns the rebased file of each.
fn in_parallel(make: impl Fn(usize) -> String + Sync) -> Vec<String> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..RUNS)
            .map(|i| {
                let make = &make;
                scope.spawn(move || make(i))
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

fn run_held_start(dir: &Path, i: usize, scenario: &Path, program: &Path) -> String {
    let run = dir.join(i.to_string());
    std::fs::create_dir_all(&run).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--speed", "0", "--events"])
        .arg(run.join("raw.txt"))
        .arg("--rebased")
        .arg(run.join("rebased.txt"))
        .arg("--scenario")
        .arg(scenario)
        .arg("--gcode")
        .arg(program)
        .arg("--exit-when-idle")
        .current_dir(root())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "run {i}: {:?}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    std::fs::read_to_string(run.join("rebased.txt")).unwrap()
}

/// The `F`, `N` and `R` lines up to and including the release of the first press.
fn press_window(text: &str) -> Vec<&str> {
    let mut window = Vec::new();
    for line in text.lines() {
        let rest = line.split_once(' ').map_or("", |(_, rest)| rest);
        if ["F ", "N ", "R "].iter().any(|tag| rest.starts_with(tag)) {
            // `F <n>`: the number is the fault's place in the scenario, not what this is about.
            window.push(if rest.starts_with("F ") { "F" } else { rest });
            if rest == "N -" {
                break;
            }
        }
    }
    window
}

/// Every run gives the same file, and the press window is the firmware's order: the press, the line it lets go brings `R run`, the
/// release comes after.
fn held_start(name: &str, scenario: &str, program: &str) {
    let dir = scratch(name);
    let (scenario, program) = (root().join(scenario), root().join(program));
    let files = in_parallel(|i| run_held_start(&dir, i, &scenario, &program));
    for (i, file) in files.iter().enumerate() {
        assert_eq!(
            press_window(file),
            ["F", "N S", "R run", "F", "N -"],
            "run {i}"
        );
    }
    for (i, file) in files.iter().enumerate().skip(1) {
        assert!(file == &files[0], "run {i} differs from run 0");
    }
}

#[test]
#[ignore = "issue 140: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_held_start_gives_the_same_file_and_the_run_between_press_and_release() {
    held_start(
        "hold-start",
        "tests/fixtures/scenarios/input-hold-start.toml",
        "tests/fixtures/hold-start.nc",
    );
}

/// The line the press lets go is not a motion (`M3 S1000`): the motion comes with a later line, and the run state after it.
#[test]
#[ignore = "issue 140: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_held_start_behind_a_line_that_moves_nothing_gives_the_same_file() {
    let dir = scratch("held-m3");
    let scenario = dir.join("scenario.toml");
    std::fs::write(
        &scenario,
        "format_version = 1\n\n[[fault]]\nid = \"a\"\nkind = \"input\"\npin = \"start\"\nlevel = \"on\"\nduration = 0.01\nline = 2\n",
    )
    .unwrap();
    let program = dir.join("program.nc");
    std::fs::write(&program, "G21 G90\nM3 S1000\nG1 X10 F3000\nM5\n").unwrap();
    let files = in_parallel(|i| run_held_start(&dir, i, &scenario, &program));
    for (i, file) in files.iter().enumerate() {
        assert_eq!(
            press_window(file),
            ["F", "N S", "R run", "F", "N -"],
            "run {i}"
        );
    }
    for (i, file) in files.iter().enumerate().skip(1) {
        assert!(file == &files[0], "run {i} differs from run 0");
    }
}

/// A `duration` of 50 ms ends among the steps of the move: the tick of the release is the same in every run.
#[test]
#[ignore = "issue 140: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_held_start_that_ends_among_the_steps_gives_the_same_file() {
    let dir = scratch("held-50ms");
    let scenario = dir.join("scenario.toml");
    std::fs::write(
        &scenario,
        "format_version = 1\n\n[[fault]]\nid = \"a\"\nkind = \"input\"\npin = \"start\"\nlevel = \"on\"\nduration = 0.05\nline = 2\n",
    )
    .unwrap();
    let program = dir.join("program.nc");
    std::fs::write(&program, "G21 G90\nG1 X10 F3000\nG1 X0\n").unwrap();
    let files = in_parallel(|i| run_held_start(&dir, i, &scenario, &program));
    for (i, file) in files.iter().enumerate() {
        assert_eq!(
            press_window(file),
            ["F", "N S", "R run", "F", "N -"],
            "run {i}"
        );
    }
    for (i, file) in files.iter().enumerate().skip(1) {
        assert!(file == &files[0], "run {i} differs from run 0");
    }
}

fn run_tool_change(dir: &Path, i: usize, mode: &str) -> String {
    let prefix = dir.join(format!("r{i}"));
    let out = Command::new("python3")
        .env("MACHSIM_CTL", env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg(root().join("tests/support/record_manual_tool_change.py"))
        .arg(mode)
        .arg(&prefix)
        .current_dir(root())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "run {i}: {:?}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let text = Command::new("gzip")
        .arg("-dc")
        .arg(dir.join(format!("r{i}.events.txt.gz")))
        .output()
        .unwrap();
    String::from_utf8(text.stdout).unwrap()
}

/// The last tick of the manual tool change: the firmware says the empty message, then the tool changes, then it is idle.
fn tool_change(mode: &str) {
    let dir = scratch(&format!("mode{mode}"));
    let files = in_parallel(|i| run_tool_change(&dir, i, mode));
    for (i, file) in files.iter().enumerate() {
        let lines: Vec<&str> = file.lines().collect();
        let last_tick = lines
            .iter()
            .rev()
            .find(|l| l.split_once(' ').is_some_and(|(_, rest)| rest == "T 2"))
            .and_then(|l| l.split(' ').next())
            .expect("a T 2 line");
        let tail: Vec<&str> = lines
            .iter()
            .filter(|l| l.split(' ').next() == Some(last_tick))
            .filter_map(|l| l.split_once(' ').map(|(_, rest)| rest.trim_end()))
            .filter(|rest| ["W", "T 2", "R idle"].contains(rest))
            .collect();
        assert_eq!(tail, ["W", "T 2", "R idle"], "run {i}");
    }
    for (i, file) in files.iter().enumerate().skip(1) {
        assert!(file == &files[0], "run {i} differs from run 0");
    }
}

#[test]
#[ignore = "issue 140: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn the_last_tool_change_of_mode_1_says_the_message_before_the_tool_and_the_idle() {
    tool_change("1");
}

#[test]
#[ignore = "issue 140: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn the_last_tool_change_of_mode_2_says_the_message_before_the_tool_and_the_idle() {
    tool_change("2");
}

/// A run of `program` (no scenario) with the test hook `MACHSIM_TAP_MESSAGE_LATE_PASSES=late` (0: none); the rebased file.
fn run_with_messages(dir: &Path, i: usize, program: &Path, late: u32) -> String {
    let run = dir.join(i.to_string());
    std::fs::create_dir_all(&run).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .env("MACHSIM_TAP_MESSAGE_LATE_PASSES", late.to_string())
        .args(["run", "--speed", "0", "--events"])
        .arg(run.join("raw.txt"))
        .arg("--rebased")
        .arg(run.join("rebased.txt"))
        .arg("--gcode")
        .arg(program)
        .arg("--exit-when-idle")
        .current_dir(root())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(out.status.success(), "run {i}: {:?}", out.status);
    std::fs::read_to_string(run.join("rebased.txt")).unwrap()
}

/// The stepper interrupt posts the message of a block as a foreground task and goes on stepping: the `W` line took the tick and the
/// place among the `S` lines from when the host let the grbl thread run it. The test hook makes the grbl thread late by 60 passes;
/// the file must be the one of a run without the hook.
#[test]
#[ignore = "issue 140: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn the_message_of_a_block_in_motion_is_written_at_the_same_place_when_the_grbl_thread_is_late() {
    let dir = scratch("message-late");
    let program = dir.join("program.nc");
    std::fs::write(
        &program,
        "$341=1\nG21 G90\nG1 X10 F3000\nG1 X20 (msg,hi)\nG1 X0 (msg,ho)\nG1 X5\n",
    )
    .unwrap();
    let plain = run_with_messages(&dir, 99, &program, 0);
    assert_eq!(plain.lines().filter(|l| l.contains(" W ")).count(), 2);
    let files = in_parallel(|i| run_with_messages(&dir, i, &program, 60));
    for (i, file) in files.iter().enumerate() {
        assert!(
            file == &plain,
            "run {i} with the late grbl thread differs from the run without"
        );
    }
}

/// A press with a `duration` at a feed hold on an idle machine: grbl sits in the hold and reads no line, so nothing the simulator
/// waits for can come. It must not wait (the clock standing, every `?` unanswered) at the press nor at the release: the release
/// (`N -`) is in the file within a few seconds of real time; the waits used to add 4 s or more.
#[test]
#[ignore = "issue 140: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_timed_hold_on_an_idle_machine_does_not_stop_the_clock_for_seconds() {
    let dir = scratch("hold-stall");
    let scenario = dir.join("scenario.toml");
    std::fs::write(
        &scenario,
        "format_version = 1\n\n[[fault]]\nid = \"a\"\nkind = \"input\"\npin = \"hold\"\nlevel = \"on\"\nduration = 0.01\nline = 2\n",
    )
    .unwrap();
    let program = dir.join("program.nc");
    std::fs::write(&program, "G21 G90\nG1 X10 F3000\nG1 X0\nM5\n").unwrap();
    let raw = dir.join("raw.txt");
    // The machine stays in the hold (nothing resumes it), so the run never ends by itself: it is stopped once the release is there.
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--speed", "0", "--events"])
        .arg(&raw)
        .arg("--scenario")
        .arg(&scenario)
        .arg("--gcode")
        .arg(&program)
        .arg("--exit-when-idle")
        .current_dir(root())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let began = std::time::Instant::now();
    let mut released = None;
    while began.elapsed() < std::time::Duration::from_secs(20) {
        if std::fs::read_to_string(&raw).is_ok_and(|text| text.contains(" N -")) {
            released = Some(began.elapsed());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    let released = released.expect("the release is in the file within 20 s");
    assert!(
        released < std::time::Duration::from_secs(4),
        "the release came after {released:?} of real time"
    );
}
