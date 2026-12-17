//! Spec qrdr parts C and D against the built grblHAL Simulator (`#[ignore]`d, nightly; skipped without the build): the dump of
//! the real runs of the recorded programs (criteria 20, 26, 29, 31, 32). The dose values themselves are checked in
//! `machsim-core` on the recordings of these same runs.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The dump of a real run of `program` under `scenario`, or `None` when no firmware is built.
fn real_dump(name: &str, scenario: &str, program: &str) -> Option<Value> {
    let firmware = root().join("firmware/grblhal-sim/build/grblHAL_sim");
    if !firmware.exists() {
        eprintln!("skipped: {} is not built", firmware.display());
        return None;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("dq-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    let dump = dir.join("d.json");
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--events"])
        .arg(dir.join("e.txt"))
        .arg("--scenario")
        .arg(
            root()
                .join("tests/fixtures/scenarios")
                .join(format!("{scenario}.toml")),
        )
        .arg("--gcode")
        .arg(root().join("tests/fixtures").join(format!("{program}.nc")))
        .args(["--exit-when-idle", "--dump"])
        .arg(&dump)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Some(serde_json::from_str(&std::fs::read_to_string(dump).unwrap()).unwrap())
}

fn kinds(dump: &Value) -> Vec<String> {
    dump["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["kind"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
#[ignore = "needs the built grblHAL Simulator (nightly)"]
fn c26_the_real_power_grid_run_lists_the_five_s_values() {
    let Some(dump) = real_dump("grid", "laser-curve", "laser-power-grid") else {
        return;
    };
    let rows = dump["laser"]["by_s"].as_array().unwrap();
    let s: Vec<f64> = rows.iter().map(|r| r["s"].as_f64().unwrap()).collect();
    assert_eq!(s, [100.0, 250.0, 500.0, 750.0, 1000.0]);
    let watts: Vec<f64> = rows.iter().map(|r| r["watts"].as_f64().unwrap()).collect();
    assert_eq!(watts, [0.5, 2.563, 6.0, 8.0, 10.0]);
    for row in rows {
        let ns = row["time_ns"].as_f64().unwrap();
        assert!((1.9e9..2.3e9).contains(&ns), "about 2 s: {ns}");
    }
}

#[test]
#[ignore = "needs the built grblHAL Simulator (nightly)"]
fn c29_the_real_frame_run_has_nested_travel_and_marked_boxes() {
    let Some(dump) = real_dump("frame", "laser-fast", "laser-frame") else {
        return;
    };
    let get = |key: &str, edge: &str| dump["laser"][key][edge].as_f64().unwrap();
    assert_eq!(
        (
            get("travel", "x0"),
            get("travel", "y0"),
            get("travel", "x1"),
            get("travel", "y1")
        ),
        (0.0, 0.0, 260.0, 180.0)
    );
    assert!((get("marked", "x0") - 20.0).abs() <= 0.3 && (get("marked", "x1") - 40.0).abs() <= 0.3);
    assert!(!kinds(&dump).contains(&"beam_on_still".to_owned()));
}

#[test]
#[ignore = "needs the built grblHAL Simulator (nightly)"]
fn c31_c32_the_real_runs_give_the_warnings_of_the_spec() {
    let Some(still) = real_dump("still", "laser-dose", "laser-still") else {
        return;
    };
    let found: Vec<Value> = still["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["kind"] == "beam_on_still")
        .cloned()
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["s"], 300);
    let Some(dwell) = real_dump("dwell", "laser-dose", "laser-dwell") else {
        return;
    };
    assert_eq!(
        kinds(&dwell)
            .iter()
            .filter(|k| *k == "beam_on_still")
            .count(),
        1
    );
    let Some(outside) = real_dump("outside", "laser-dose", "laser-outside") else {
        return;
    };
    assert_eq!(
        kinds(&outside)
            .iter()
            .filter(|k| *k == "beam_outside_sheet")
            .count(),
        1
    );
    let Some(two) = real_dump("two", "laser-dose", "laser-line-2pass") else {
        return;
    };
    assert_eq!(
        kinds(&two)
            .iter()
            .filter(|k| *k == "cut_without_air")
            .count(),
        1
    );
    for (name, scenario, program) in [
        ("l", "laser-dose", "laser-line"),
        ("r", "laser-fast", "laser-raster"),
        ("g", "laser-curve", "laser-power-grid"),
    ] {
        let Some(dump) = real_dump(name, scenario, program) else {
            return;
        };
        assert!(
            !kinds(&dump).contains(&"beam_on_still".to_owned()),
            "{program}"
        );
    }
}

#[test]
#[ignore = "needs the built grblHAL Simulator (nightly)"]
fn c20_the_real_line_run_burns_the_energy_the_dose_map_holds() {
    let Some(dump) = real_dump("energy", "laser-dose", "laser-line") else {
        return;
    };
    let joules = dump["laser"]["energy_j"].as_f64().unwrap();
    // 10 W for the 10 s of the line at 5 mm/s, its ramp and the first milliseconds.
    assert!((joules - 100.0).abs() < 20.0, "{joules} J");
    assert!(dump["laser"]["marked"].is_object());
}
