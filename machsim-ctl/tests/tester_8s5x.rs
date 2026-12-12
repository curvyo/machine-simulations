//! Black-box acceptance test of spec 8s5x (`specs/8s5x-gcode-panel/specification.md`) criterion 14, the stand-in part:
//! `machsim-ctl run --gcode grblhal-3axis.nc --events <file>` writes the 37 `G` lines first, and the file parses with
//! criterion 1's rules. Written by the tester from the criterion before the implementation was read.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use machsim_core::{ClockRate, FirmwareEvent, parse_events};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tester-8s5x-ctl-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn criterion_14_run_with_gcode_writes_the_program_block_first_and_parses() {
    let dir = scratch("gcode-block");
    let events = dir.join("out.txt");
    let program = root().join("tests/fixtures/grblhal-3axis.nc");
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
        .args(["--gcode", program.to_str().unwrap()])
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
    assert!(status.success(), "machsim-ctl exited with {status}");

    let text = std::fs::read_to_string(&events).unwrap();
    let file = std::fs::read_to_string(&program).unwrap();
    let raw: Vec<&str> = text.lines().collect();
    for (i, line) in file.lines().enumerate() {
        let want = format!("0 G {} {}", i + 1, line);
        assert_eq!(
            raw.get(i).copied(),
            Some(want.trim_end()),
            "event line {}",
            i + 1
        );
    }
    // The file must parse with criterion 1's rules (the program block and the stand-in's L lines).
    let parsed = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap();
    let marks = parsed
        .iter()
        .filter(|e| matches!(e, FirmwareEvent::Line { .. }))
        .count();
    assert!(
        marks > 0,
        "the stand-in writes L lines for the numbered program"
    );
}
