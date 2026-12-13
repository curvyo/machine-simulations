//! White-box edge tests of spec avqf for g2core as a controller, written after reading `git diff main...HEAD`: the
//! launcher's error paths (program file, steps file, recording, executable bit), the `.part` file of the event file and
//! the flags g2core refuses. They run `machsim-ctl run` against a fake `g2core-sim` (a shell script) and the recorded
//! fixtures; no real g2core is needed. Criterion numbers refer to `specs/avqf-g2core-controller/specification.md`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]

use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

#[path = "../../tests/support/reap.rs"]
mod reap;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures").join(name)
}

fn s(path: &Path) -> String {
    path.display().to_string()
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("edge-avqf-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn gunzip(path: &Path) -> String {
    let mut text = String::new();
    flate2::read::GzDecoder::new(fs::File::open(path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn non_empty_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

struct Run {
    status: ExitStatus,
    stdout: Vec<String>,
    stderr: Vec<String>,
}

fn run_ctl(args: &[String]) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= end {
            reap::kill_all(&reap::descendants(child.id()));
            reap::kill_tree(&mut child);
            panic!("machsim-ctl run still running after 60 s: {args:?}");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    Run {
        status,
        stdout: non_empty_lines(&out),
        stderr: non_empty_lines(&err),
    }
}

/// An executable fake `g2core-sim`: parses `--out`, `--steps`, `--setup`, `--max-seconds` and the program, then runs
/// `body` (shell code with `$OUT`, `$STEPS` and `$PROG`).
fn fake_g2core(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("g2core-sim");
    let script = format!(
        "#!/bin/sh\nOUT=\"\"\nSTEPS=\"\"\nPROG=\"\"\nwhile [ $# -gt 0 ]; do\n  case \"$1\" in\n    --out) OUT=\"$2\"; shift 2;;\n    --steps) STEPS=\"$2\"; shift 2;;\n    --setup|--max-seconds) shift 2;;\n    *) PROG=\"$1\"; shift;;\n  esac\ndone\n{body}\n"
    );
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// The fixtures as plain files in `dir`: a recording and a steps file.
fn fixture_files(dir: &Path) -> (PathBuf, PathBuf) {
    let recording = dir.join("recording.jsonl");
    fs::write(
        &recording,
        gunzip(&fixture("g2core-3axis.recording.jsonl.gz")),
    )
    .unwrap();
    let steps = dir.join("steps.txt");
    fs::write(&steps, gunzip(&fixture("g2core-3axis.steps.txt.gz"))).unwrap();
    (recording, steps)
}

/// A fake that copies the fixture recording and steps: a good run.
fn good_body(dir: &Path) -> String {
    let (recording, steps) = fixture_files(dir);
    format!(
        "cp '{}' \"$OUT\"\ncp '{}' \"$STEPS\"",
        s(&recording),
        s(&steps)
    )
}

fn args(events: &Path, firmware: &Path, gcode: &Path, extra: &[&str]) -> Vec<String> {
    let mut all = vec![
        "--controller".to_owned(),
        "g2core".to_owned(),
        "--events".to_owned(),
        s(events),
        "--firmware".to_owned(),
        s(firmware),
        "--gcode".to_owned(),
        s(gcode),
    ];
    all.extend(extra.iter().map(|item| (*item).to_owned()));
    all
}

fn program() -> PathBuf {
    fixture("fluidnc-3axis.nc")
}

/// No event file and no `.part` file (the event file is written whole or not at all) in `dir`.
fn no_events_written(dir: &Path) -> bool {
    !dir.join("out.txt").exists() && !dir.join("out.txt.part").exists()
}

#[test]
fn edge_a_missing_program_file_is_refused_before_the_batch_line() {
    let dir = scratch("missing-program");
    let events = dir.join("out.txt");
    let firmware = fake_g2core(&dir, &good_body(&dir));
    let run = run_ctl(&args(&events, &firmware, &dir.join("no-such.nc"), &[]));
    assert!(!run.status.success(), "a missing program was accepted");
    assert!(
        run.stdout.iter().all(|line| !line.starts_with("batch")),
        "the batch line was printed before the program was read: {:?}",
        run.stdout
    );
    assert_eq!(
        run.stderr.len(),
        1,
        "stderr is not one line: {:?}",
        run.stderr
    );
    assert!(no_events_written(&dir));
}

#[test]
fn edge_a_clean_exit_without_a_steps_file_is_one_line_and_writes_nothing() {
    let dir = scratch("no-steps");
    let events = dir.join("out.txt");
    let (recording, _) = fixture_files(&dir);
    let firmware = fake_g2core(&dir, &format!("cp '{}' \"$OUT\"", s(&recording)));
    let run = run_ctl(&args(&events, &firmware, &program(), &[]));
    assert!(!run.status.success(), "a run without steps was accepted");
    assert_eq!(
        run.stderr.len(),
        1,
        "stderr is not one line: {:?}",
        run.stderr
    );
    assert!(!run.stderr[0].contains("panicked"));
    assert!(no_events_written(&dir));
}

#[test]
fn edge_a_recording_without_its_end_record_is_an_incomplete_run_in_one_line() {
    let dir = scratch("truncated-recording");
    let events = dir.join("out.txt");
    let (recording, steps) = fixture_files(&dir);
    let body = format!(
        "head -n 100 '{}' > \"$OUT\"\ncp '{}' \"$STEPS\"",
        s(&recording),
        s(&steps)
    );
    let firmware = fake_g2core(&dir, &body);
    let run = run_ctl(&args(&events, &firmware, &program(), &[]));
    assert!(
        !run.status.success(),
        "an incomplete recording was accepted"
    );
    assert_eq!(
        run.stderr.len(),
        1,
        "stderr is not one line: {:?}",
        run.stderr
    );
    assert!(
        run.stderr[0].contains("incomplete") || run.stderr[0].contains("recording"),
        "{:?}",
        run.stderr
    );
    assert!(no_events_written(&dir));
}

#[test]
fn edge_a_firmware_path_that_is_a_directory_is_refused_in_one_line() {
    let dir = scratch("firmware-dir");
    let events = dir.join("out.txt");
    let run = run_ctl(&args(&events, &dir, &program(), &[]));
    assert!(!run.status.success());
    assert_eq!(
        run.stderr.len(),
        1,
        "stderr is not one line: {:?}",
        run.stderr
    );
    assert!(no_events_written(&dir));
}

#[test]
fn edge_a_firmware_without_the_executable_bit_is_refused_in_one_line() {
    let dir = scratch("not-executable");
    let events = dir.join("out.txt");
    let firmware = fake_g2core(&dir, &good_body(&dir));
    fs::set_permissions(&firmware, fs::Permissions::from_mode(0o644)).unwrap();
    let run = run_ctl(&args(&events, &firmware, &program(), &[]));
    assert!(!run.status.success(), "a non-executable g2core-sim was run");
    assert_eq!(
        run.stderr.len(),
        1,
        "stderr is not one line: {:?}",
        run.stderr
    );
    assert!(!run.stderr[0].contains("panicked"));
    assert!(no_events_written(&dir));
}

#[test]
fn edge_a_clean_run_writes_the_batch_line_once_and_leaves_no_part_file() {
    let dir = scratch("clean-part");
    let events = dir.join("out.txt");
    let firmware = fake_g2core(&dir, &good_body(&dir));
    let run = run_ctl(&args(&events, &firmware, &program(), &[]));
    assert!(run.status.success(), "{:?}", run.stderr);
    let batch: Vec<&String> = run
        .stdout
        .iter()
        .filter(|l| l.starts_with("batch"))
        .collect();
    assert_eq!(batch.len(), 1, "batch lines: {:?}", run.stdout);
    assert!(events.is_file(), "no event file");
    assert!(
        !dir.join("out.txt.part").exists(),
        "a .part file was left behind"
    );
}

#[test]
fn edge_tap_with_g2core_is_refused_in_one_line() {
    let dir = scratch("tap");
    let events = dir.join("out.txt");
    let firmware = fake_g2core(&dir, &good_body(&dir));
    let tap = dir.join("tap.bin");
    fs::write(&tap, "").unwrap();
    let run = run_ctl(&args(&events, &firmware, &program(), &["--tap", &s(&tap)]));
    assert!(!run.status.success(), "--tap with g2core was accepted");
    assert_eq!(
        run.stderr.len(),
        1,
        "stderr is not one line: {:?}",
        run.stderr
    );
    assert!(no_events_written(&dir));
}

#[test]
fn edge_raw_with_grblhal_is_refused_in_one_line() {
    let dir = scratch("raw-grblhal");
    let events = dir.join("out.txt");
    let run = run_ctl(&[
        "--controller".to_owned(),
        "grblhal".to_owned(),
        "--events".to_owned(),
        s(&events),
        "--gcode".to_owned(),
        s(&program()),
        "--raw".to_owned(),
        s(&dir.join("raw")),
    ]);
    assert!(!run.status.success(), "--raw with grblhal was accepted");
    assert_eq!(
        run.stderr.len(),
        1,
        "stderr is not one line: {:?}",
        run.stderr
    );
}

#[test]
fn edge_sigint_before_the_end_writes_no_event_file_and_no_part_file() {
    let dir = scratch("sigint-no-file");
    let events = dir.join("out.txt");
    let started = dir.join("started");
    let firmware = fake_g2core(&dir, &format!("touch '{}'\nsleep 600", s(&started)));
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .args(args(&events, &firmware, &program(), &[]))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while !started.exists() {
        assert!(Instant::now() < end, "the fake firmware never started");
        std::thread::sleep(Duration::from_millis(50));
    }
    let status = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    let stop = Instant::now() + Duration::from_secs(10);
    let exit = loop {
        if let Some(exit) = child.try_wait().unwrap() {
            break exit;
        }
        if Instant::now() >= stop {
            reap::kill_all(&reap::descendants(child.id()));
            reap::kill_tree(&mut child);
            panic!("machsim-ctl still running 10 s after SIGINT");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // Zero after a clean stop, non-zero otherwise: both are allowed by criterion 16; a panic is not.
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    assert!(!err.contains("panicked"), "{err}");
    assert!(exit.code() != Some(101), "panic exit: {exit:?}");
    assert!(
        no_events_written(&dir),
        "an event file was written for a stopped run"
    );
}
