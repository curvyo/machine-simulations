//! Spec qrdr part C for `machsim-ctl` on the stand-in (no firmware needed): the dump's `laser` key (criterion 26, S values and
//! watts; the times come from the stand-in's clock here) and the error for a material without `[laser]` (criterion 18).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn ctl(name: &str, args: &[&str]) -> (Output, PathBuf) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("dose-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    let dump = dir.join("d.json");
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--events"])
        .arg(dir.join("e.txt"))
        .arg("--firmware")
        .arg(root().join("tests/stand-in/grblhal_stand_in.py"))
        .args(["--speed", "0", "--exit-when-idle", "--dump"])
        .arg(&dump)
        .args(args)
        .output()
        .unwrap();
    (output, dump)
}

#[test]
fn c26_the_end_dump_has_the_meter_of_the_power_grid() {
    let scenario = root().join("tests/fixtures/scenarios/laser-curve.toml");
    let gcode = root().join("tests/fixtures/laser-power-grid.nc");
    let (output, dump) = ctl(
        "grid",
        &[
            "--scenario",
            scenario.to_str().unwrap(),
            "--gcode",
            gcode.to_str().unwrap(),
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let dump: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dump).unwrap()).unwrap();
    let rows = dump["laser"]["by_s"].as_array().unwrap();
    let s: Vec<f64> = rows.iter().map(|r| r["s"].as_f64().unwrap()).collect();
    assert_eq!(s, [100.0, 250.0, 500.0, 750.0, 1000.0], "{}", dump["laser"]);
    let watts: Vec<f64> = rows.iter().map(|r| r["watts"].as_f64().unwrap()).collect();
    assert_eq!(watts, [0.5, 2.563, 6.0, 8.0, 10.0]);
    assert!(dump["laser"]["energy_j"].as_f64().unwrap() > 0.0);
}

#[test]
fn a_mill_run_has_a_null_laser_key() {
    let gcode = root().join("tests/fixtures/grblhal-3axis.nc");
    let (output, dump) = ctl("mill", &["--gcode", gcode.to_str().unwrap()]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let dump: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dump).unwrap()).unwrap();
    assert!(dump["laser"].is_null());
}

#[test]
fn c18_a_laser_with_a_material_without_laser_is_an_error_naming_the_material() {
    let gcode = root().join("tests/fixtures/laser-line.nc");
    let config = root().join("config");
    let (output, _) = ctl(
        "no-laser-material",
        &[
            "--gcode",
            gcode.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--machine",
            "diode-laser-10w",
            "--material",
            "pine",
        ],
    );
    assert!(!output.status.success());
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(
        text.contains("material `pine`") && text.contains("[laser]"),
        "{text}"
    );
}
