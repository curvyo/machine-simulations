//! The stand-in follows real grblHAL's S handling in laser mode (spec qrdr, qrdr review of the stand-in): an S on a motion
//! line applies to that line, a bare S is 0 under M4 or with G0 modal, M3 power stays after a move, S above 0 is raised to `$31`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The `M` and `Q` lines (without ticks) of a run of `program` on the stand-in with `setup` lines.
fn power_lines(name: &str, program: &str, setup: &[&str]) -> Vec<String> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stand-in-laser-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    let gcode = dir.join("p.nc");
    std::fs::write(&gcode, program).unwrap();
    let events = dir.join("events.txt");
    let mut command = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"));
    command
        .args(["run", "--gcode"])
        .arg(&gcode)
        .arg("--events")
        .arg(&events)
        .arg("--firmware")
        .arg(root().join("tests/stand-in/grblhal_stand_in.py"))
        .args(["--speed", "0", "--config"])
        .arg(root().join("config"));
    for line in setup {
        command.args(["--setup", line]);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read_to_string(&events)
        .unwrap()
        .lines()
        .filter_map(|line| line.split_once(' ').map(|(_, rest)| rest.to_string()))
        .filter(|rest| rest.starts_with("M ") || rest.starts_with("Q "))
        .map(|rest| {
            let keep = if rest.starts_with("M ") { 4 } else { 2 };
            rest.split(' ').take(keep).collect::<Vec<_>>().join(" ")
        })
        .collect()
}

const LASER: [&str; 2] = ["$32=1", "$30=1000"];

#[test]
fn an_s_on_a_motion_line_applies_to_that_line_in_m3() {
    let lines = power_lines(
        "m3-same-line",
        "G21 G90 F600\nM3 S0\nG1 X1 S500\nG1 X2 S0\nM5\n",
        &LASER,
    );
    assert_eq!(
        lines,
        ["M 1 0 0.000", "Q 500.000", "Q 0.000", "M 0 0 0.000"],
        "{lines:?}"
    );
}

#[test]
fn an_s_on_a_motion_line_applies_to_that_line_in_m4() {
    let lines = power_lines(
        "m4-same-line",
        "G21 G90 F600\nM4 S800\nG1 X4\nG1 X5 S400\nM5\n",
        &LASER,
    );
    let expected = [
        "M 1 1 0.000",
        "Q 200.000",
        "Q 400.000",
        "Q 0.000",
        "Q 100.000",
        "Q 200.000",
        "Q 0.000",
        "M 0 0 0.000",
    ];
    assert_eq!(lines, expected, "{lines:?}");
}

#[test]
fn a_bare_s_under_m4_or_with_g0_modal_writes_zero() {
    let m4 = power_lines(
        "bare-m4",
        "G21 G90 F600\nM4 S800\nG1 X4\nS300\nM5\n",
        &LASER,
    );
    assert!(m4.contains(&"M 1 1 0.000".to_string()), "{m4:?}");
    assert!(!m4.iter().any(|l| l.starts_with("M 1 1 300")), "{m4:?}");
    let g0 = power_lines(
        "bare-g0",
        "G21 G90 F600\nM3 S500\nG0 X3\nS300\nM5\n",
        &LASER,
    );
    assert!(g0.contains(&"M 1 0 0.000".to_string()), "{g0:?}");
    assert!(!g0.iter().any(|l| l.starts_with("M 1 0 300")), "{g0:?}");
}

#[test]
fn m3_power_stays_after_a_move_until_m5() {
    let lines = power_lines(
        "m3-stays",
        "G21 G90 F600\nM3 S500\nG1 X10\nG4 P0.1\nM5\n",
        &LASER,
    );
    assert!(lines.contains(&"Q 500.000".to_string()), "{lines:?}");
    assert!(!lines.contains(&"Q 0.000".to_string()), "{lines:?}");
}

#[test]
fn s_above_zero_is_raised_to_the_minimum() {
    let mill = power_lines("min-mill", "G21 G90 F600\nM3 S50\nM5\n", &["$31=100"]);
    assert!(mill.contains(&"M 1 0 100.000".to_string()), "{mill:?}");
    let laser = power_lines(
        "min-laser",
        "G21 G90 F600\nM4 S200\nG1 X10\nM5\n",
        &["$32=1", "$30=1000", "$31=100"],
    );
    let values: Vec<f64> = laser
        .iter()
        .filter_map(|l| l.strip_prefix("Q ")?.parse().ok())
        .filter(|v| *v > 0.0)
        .collect();
    assert!(
        !values.is_empty() && values.iter().all(|v| *v >= 100.0),
        "{laser:?}"
    );
}
