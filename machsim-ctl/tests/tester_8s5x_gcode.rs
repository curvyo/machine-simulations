//! Black-box acceptance tests of spec 8s5x (`specs/8s5x-gcode-panel/specification.md`) criterion 3 and the sender's edges,
//! through `machsim-ctl run --gcode` and the stand-in (which logs the lines it receives to `<event file>.received`).
//! The sender is reached only through the command, as a user reaches it. Written by the tester from the criteria
//! before the implementation was read.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tester-8s5x-sender-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Run {
    status: ExitStatus,
    stderr: String,
    received: Vec<String>,
}

/// Runs `machsim-ctl run --gcode <program>` with the stand-in, with the setup `$341=0`, and returns what it sent.
fn run_gcode(name: &str, program: &str) -> Run {
    let dir = scratch(name);
    let gcode = dir.join("program.nc");
    std::fs::write(&gcode, program).unwrap();
    let events = dir.join("out.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .args(["--events", events.to_str().unwrap()])
        .args([
            "--firmware",
            root()
                .join("tests/stand-in/grblhal_stand_in.py")
                .to_str()
                .unwrap(),
        ])
        .args(["--gcode", gcode.to_str().unwrap()])
        .args([
            "--setup",
            "$341=0",
            "--speed",
            "0",
            "--tcp",
            "0",
            "--exit-when-idle",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(300);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > end {
            child.kill().ok();
            child.wait().ok();
            panic!("machsim-ctl did not finish");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut stderr = String::new();
    std::io::Read::read_to_string(child.stderr.as_mut().unwrap(), &mut stderr).unwrap();
    let received = std::fs::read_to_string(dir.join("out.txt.received"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    Run {
        status,
        stderr,
        received,
    }
}

fn numbered(received: &[String]) -> Vec<String> {
    received
        .iter()
        .filter(|l| l.starts_with('N'))
        .cloned()
        .collect()
}

/// Criterion 3: the fixture arrives as 37 numbered lines, none blank, in order; the setup line arrives without `N`.
#[test]
fn criterion_3_fixture_program_arrives_numbered_by_physical_line() {
    let program = std::fs::read_to_string(root().join("tests/fixtures/grblhal-3axis.nc")).unwrap();
    let run = run_gcode("fixture", &program);
    assert!(run.status.success(), "{}", run.stderr);
    assert!(
        run.received.contains(&"$341=0".to_owned()),
        "{:?}",
        run.received
    );
    let want: Vec<String> = program
        .lines()
        .enumerate()
        .map(|(i, text)| format!("N{} {text}", i + 1))
        .collect();
    assert_eq!(numbered(&run.received), want);
    assert!(run.received.contains(&"N1 (grblHAL 3-axis spike program: tool change, spindle, coolant, pocket, drill cycle, arc)".to_owned()));
    assert!(run.received.contains(&"N7 G0 Z5".to_owned()));
    assert!(run.received.contains(&"N37 M30".to_owned()));
}

/// Criterion 3: `G1 X10`, an empty line, `N500 G1 X0` arrive as `N1 G1 X10` and `N3 G1 X0` (no N2, no N500).
#[test]
fn criterion_3_blank_lines_count_and_a_leading_n_word_is_replaced() {
    let run = run_gcode("blank", "G1 X10\n\nN500 G1 X0\n");
    assert!(run.status.success(), "{}", run.stderr);
    assert_eq!(numbered(&run.received), vec!["N1 G1 X10", "N3 G1 X0"]);
}

/// Criterion 3: a line of 241 bytes sends nothing and the error names the line; a line of 240 bytes is accepted.
#[test]
fn criterion_3_line_of_241_bytes_is_refused_before_anything_is_numbered() {
    // A comment keeps the line's meaning harmless (a long coordinate would make the stand-in draw forever).
    let long = format!("({})", "x".repeat(241 - 2));
    assert_eq!(long.len(), 241);
    let run = run_gcode("long-241", &format!("G1 X1\n{long}\nG1 X0\n"));
    assert!(!run.status.success(), "a 241-byte line must be refused");
    assert!(
        run.stderr.contains("line 2"),
        "the error does not name line 2: {}",
        run.stderr
    );
    assert!(
        numbered(&run.received).is_empty(),
        "lines were sent: {:?}",
        run.received
    );
}

#[test]
fn criterion_3_line_of_240_bytes_is_accepted() {
    let long = format!("({})", "x".repeat(240 - 2));
    assert_eq!(long.len(), 240);
    let run = run_gcode("long-240", &format!("{long}\n"));
    assert!(run.status.success(), "{}", run.stderr);
    assert_eq!(numbered(&run.received), vec![format!("N1 {long}")]);
}

/// Criterion 3: a program of 100 001 lines is refused before anything is sent; the error names the count.
#[test]
fn criterion_3_program_of_100_001_lines_is_refused_naming_the_count() {
    let run = run_gcode("too-many", &"G1 X1\n".repeat(100_001));
    assert!(!run.status.success(), "100 001 lines must be refused");
    assert!(
        run.stderr.contains("100001") || run.stderr.contains("100 001"),
        "the error does not name the count: {}",
        run.stderr
    );
    assert!(numbered(&run.received).is_empty(), "lines were sent");
}

/// Edge: existing N words (free-form, repeated, out of order), comments and blank lines, numbered by physical line; an
/// N word that is not at the start of a line is kept as text.
#[test]
fn edge_existing_n_words_comments_and_blank_lines_are_numbered_by_physical_line() {
    let program = "N10 G1 X1\n(comment N5 G0)\n\nN10 G1 X2\nG1 X3 N7\n";
    let run = run_gcode("edges", program);
    assert!(run.status.success(), "{}", run.stderr);
    assert_eq!(
        numbered(&run.received),
        vec!["N1 G1 X1", "N2 (comment N5 G0)", "N4 G1 X2", "N5 G1 X3 N7",]
    );
}

/// Criterion 3 (limit, slow): 100 000 lines are accepted and all of them arrive numbered. Nightly (`--run-ignored only`).
#[test]
#[ignore = "slow: 100 000 lines through the stand-in"]
fn criterion_3_program_of_100_000_lines_is_accepted() {
    let run = run_gcode("exactly-100k", &"G1 X1\n".repeat(100_000));
    assert!(run.status.success(), "{}", run.stderr);
    assert_eq!(numbered(&run.received).len(), 100_000);
}
