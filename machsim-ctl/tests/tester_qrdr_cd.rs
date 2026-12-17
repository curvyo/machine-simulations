//! Tester's black-box acceptance tests of spec qrdr Parts C and D for `machsim-ctl`: the material file errors (criterion 18,
//! no firmware), a CNC material on a laser (edge), and the dump of the recorded runs on the real grblHAL simulator
//! (criteria 19, 20, 26, 29, 31, 32, 33 and the laser job on a mill). The firmware ones are `#[ignore]` and name their
//! criterion. Not covered here, and named as such in the report: criterion 25 seek, 27 and 30 (app), the sender mode edge,
//! the recording of format 11 refusal text, and the per-cell dose checks of criteria 21 and 22 on the real simulator
//! (those are in `machsim-core/tests/all/tester_qrdr_cd.rs` on the recorded events).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value,
    clippy::float_cmp
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tester-qrdr-cd-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A copy of the shipped `config` with one extra material file `bad.toml` holding `text`.
fn config_with_material(dir: &Path, text: &str) -> PathBuf {
    let config = dir.join("config");
    copy_tree(&root().join("config"), &config);
    fs::write(config.join("materials").join("bad.toml"), text).unwrap();
    config
}

fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures").join(name)
}

fn write_program(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

/// `machsim-ctl run` on the laser (or any) machine; `dump` writes the end dump into `dir`.
fn ctl_run(
    dir: &Path,
    config: &Path,
    machine: &str,
    material: &str,
    program: Option<&Path>,
    dump: bool,
) -> Output {
    let mut command = Command::new("timeout");
    command
        .arg("900")
        .arg(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .arg("--events")
        .arg(dir.join("events.txt"))
        .arg("--config")
        .arg(config)
        .arg("--machine")
        .arg(machine)
        .arg("--material")
        .arg(material)
        .args(["--speed", "0", "--exit-when-idle"]);
    if let Some(program) = program {
        command.arg("--gcode").arg(program);
    }
    if dump {
        command.arg("--dump").arg(dir.join("dump.json"));
    }
    command.output().unwrap()
}

fn dump_of(dir: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(dir.join("dump.json")).unwrap()).unwrap()
}

/// The dump of one simulated run, which must succeed.
fn simulated(name: &str, machine: &str, material: &str, program: &Path) -> Value {
    let dir = scratch(name);
    let config = root().join("config");
    let output = ctl_run(&dir, &config, machine, material, Some(program), true);
    assert!(
        output.status.success(),
        "{name}: machsim-ctl failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    dump_of(&dir)
}

/// How many warnings of `kind` the dump lists, counting the kind's word wherever the dump writes it.
fn count_kind(dump: &Value, kind: &str) -> usize {
    dump["warnings"]
        .to_string()
        .matches(&format!("\"{kind}\""))
        .count()
}

// ---- criterion 18: material files that cannot work are refused, one line each ------------------------------------------

const BASE_MATERIAL: &str = "format_version = 1\nname = \"Bad\"\ncolor = \"#d9b98c\"\n\n[stock]\nx0 = 0\ny0 = 0\nx1 = 300\ny1 = 200\nthickness = 3\ncell = 0.1\n\n[laser]\nkerf = 0.15\nmark = 0.1\ndark = 1.0\nmark_color = \"#3b2a1a\"\nablate = 1.0\ndepth_per_dose = 0.15\n";

/// Runs a laser machine with the material `text` as `bad.toml`; checks the refusal is one `<file>:<line>:<column>: <message>` line.
fn refused_material(case: &str, text: &str) -> String {
    let dir = scratch(&format!("c18-{case}"));
    let config = config_with_material(&dir, text);
    let output = ctl_run(&dir, &config, "diode-laser-10w", "bad", None, false);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        !output.status.success(),
        "{case}: the material must be refused"
    );
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 1, "{case}: one line of stderr, got {stderr:?}");
    let location = lines[0].trim_start_matches("machsim-ctl: ");
    let pieces: Vec<&str> = location.splitn(4, ':').collect();
    assert!(
        pieces.len() == 4
            && pieces[0].ends_with("bad.toml")
            && pieces[1].parse::<u32>().is_ok()
            && pieces[2].parse::<u32>().is_ok(),
        "{case}: the line must read <file>:<line>:<column>: <message>, got {location:?}"
    );
    location.to_owned()
}

#[test]
fn c18_a_laser_material_without_kerf_is_refused_naming_kerf() {
    let line = refused_material("no-kerf", &BASE_MATERIAL.replace("kerf = 0.15\n", ""));
    assert!(line.contains("kerf"), "{line}");
}

#[test]
fn c18_dark_at_or_below_mark_is_refused_naming_dark() {
    let line = refused_material(
        "dark-low",
        &BASE_MATERIAL.replace("dark = 1.0", "dark = 0.1"),
    );
    assert!(line.contains("dark"), "{line}");
}

#[test]
fn c18_ablate_without_depth_per_dose_is_refused_naming_depth_per_dose() {
    let line = refused_material(
        "no-dpd",
        &BASE_MATERIAL.replace("depth_per_dose = 0.15\n", ""),
    );
    assert!(line.contains("depth_per_dose"), "{line}");
}

#[test]
fn c18_kerf_of_zero_is_refused_naming_kerf() {
    let line = refused_material("kerf-0", &BASE_MATERIAL.replace("kerf = 0.15", "kerf = 0"));
    assert!(line.contains("kerf"), "{line}");
}

#[test]
fn c18_kerf_of_three_is_refused_naming_kerf() {
    let line = refused_material("kerf-3", &BASE_MATERIAL.replace("kerf = 0.15", "kerf = 3"));
    assert!(line.contains("kerf"), "{line}");
}

#[test]
fn c18_a_material_without_a_laser_table_is_refused_on_a_laser_run() {
    let text = BASE_MATERIAL.split("\n[laser]").next().unwrap().to_owned() + "\n";
    let line = refused_material("no-laser-table", &text);
    assert!(line.contains("laser"), "{line}");
}

// ---- edge: a CNC material on a laser is refused (the shipped pine material has no [laser]) ------------------------------

#[test]
fn edge_a_cnc_material_on_a_laser_is_refused_naming_the_material_file() {
    let dir = scratch("edge-cnc-material-on-laser");
    let output = ctl_run(
        &dir,
        &root().join("config"),
        "diode-laser-10w",
        "pine",
        None,
        false,
    );
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        !output.status.success(),
        "pine has no [laser] and must be refused on a laser"
    );
    assert!(
        stderr.contains("pine"),
        "the refusal names the material: {stderr:?}"
    );
}

// ---- simulated runs (the real grblHAL simulator; `#[ignore]`, run in the ignored suite) ----------------------------------

#[test]
#[ignore = "criterion 19: needs the grblHAL simulator; run with --run-ignored"]
fn c19_the_dump_of_two_passes_has_a_cut_area_of_one_row_of_cells() {
    let dump = simulated(
        "c19-two-pass",
        "diode-laser-10w",
        "plywood-3mm",
        &fixture("laser-line-2pass.nc"),
    );
    let area = dump["laser"]["cut_area_mm2"].as_f64().unwrap();
    // Two passes cut the whole 50 mm line, X 5..55 by the 0.1 mm row: 500 cells of 0.01 mm² (5.0 mm²), not just X 10..50.
    assert!(
        (4.9..=5.2).contains(&area),
        "cut_area_mm2 {area}, expected about 5.0 for the 50 mm row cut through"
    );
}

#[test]
#[ignore = "criterion 20: needs the grblHAL simulator; run with --run-ignored"]
fn c20_the_dump_energy_is_watts_times_the_counted_time() {
    let dump = simulated(
        "c20-energy",
        "diode-laser-10w",
        "plywood-3mm",
        &fixture("laser-line-2pass.nc"),
    );
    let energy = dump["laser"]["energy_j"].as_f64().unwrap();
    let beam_ns = dump["laser"]["beam_ns"].as_f64().unwrap();
    let expected = 10.0 * beam_ns * 1e-9;
    assert!(
        (energy - expected).abs() <= 0.005 * expected,
        "energy_j {energy}, 10 W x beam_ns {expected}"
    );
    let rows = dump["laser"]["by_s"].as_array().unwrap();
    let summed: f64 = rows.iter().map(|r| r["energy_j"].as_f64().unwrap()).sum();
    assert!(
        (summed - energy).abs() <= 0.001 * energy,
        "by_s sums to {summed}, energy_j {energy}"
    );
}

#[test]
#[ignore = "criterion 26: needs the grblHAL simulator; run with --run-ignored"]
fn c26_the_dump_power_table_lists_the_five_s_values_and_a_mill_has_null() {
    let dir = scratch("c26-grid");
    let output = ctl_run(
        &dir,
        &root().join("config"),
        "diode-laser-curve",
        "plywood-3mm",
        Some(&fixture("laser-power-grid.nc")),
        true,
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let dump = dump_of(&dir);
    let rows = dump["laser"]["by_s"].as_array().unwrap();
    let s: Vec<f64> = rows.iter().map(|r| r["s"].as_f64().unwrap()).collect();
    assert_eq!(s, vec![100.0, 250.0, 500.0, 750.0, 1000.0]);
    let watts: Vec<f64> = rows.iter().map(|r| r["watts"].as_f64().unwrap()).collect();
    for (got, want) in watts.iter().zip([0.5, 2.5625, 6.0, 8.0, 10.0]) {
        assert!((got - want).abs() <= 0.001, "watts {got}, expected {want}");
    }
    assert!(!dump["laser"]["curve"].is_null(), "the curve is listed");

    let mill = simulated(
        "c26-mill",
        "hobby-router",
        "plywood-3mm",
        &fixture("laser-power-grid.nc"),
    );
    assert!(mill["laser"].is_null(), "a mill has laser: null");
}

#[test]
#[ignore = "criterion 29: needs the grblHAL simulator; run with --run-ignored"]
fn c29_the_dump_travel_is_the_frame_and_marked_is_the_raster() {
    let dump = simulated(
        "c29-frame",
        "diode-laser-10w",
        "plywood-3mm",
        &fixture("laser-frame.nc"),
    );
    let travel = &dump["laser"]["travel"];
    for (key, want) in [("x0", 0.0), ("y0", 0.0), ("x1", 260.0), ("y1", 180.0)] {
        let got = travel[key].as_f64().unwrap();
        assert!(
            (got - want).abs() <= 0.001,
            "travel {key} {got}, expected {want}"
        );
    }
    let marked = &dump["laser"]["marked"];
    // "Within one cell" (0.1 mm), plus float slack.
    let one_cell = 0.1 + 1e-6;
    assert!((marked["x0"].as_f64().unwrap() - 20.0).abs() <= one_cell);
    assert!((marked["x1"].as_f64().unwrap() - 40.0).abs() <= one_cell);
    assert!((marked["y0"].as_f64().unwrap() - 20.0).abs() <= one_cell);
    assert!((marked["y1"].as_f64().unwrap() - 30.1).abs() <= one_cell);
    assert!(travel["x0"].as_f64().unwrap() <= marked["x0"].as_f64().unwrap());
    assert!(travel["x1"].as_f64().unwrap() >= marked["x1"].as_f64().unwrap());
}

#[test]
#[ignore = "criterion 31: needs the grblHAL simulator; run with --run-ignored"]
fn c31_the_dump_has_one_beam_on_still_for_s300_and_none_for_the_raster() {
    let still = simulated(
        "c31-still",
        "diode-laser-10w",
        "plywood-3mm",
        &fixture("laser-still.nc"),
    );
    assert_eq!(
        count_kind(&still, "beam_on_still"),
        1,
        "warnings: {}",
        still["warnings"]
    );
    let dwell = simulated(
        "c31-dwell",
        "diode-laser-10w",
        "plywood-3mm",
        &fixture("laser-dwell.nc"),
    );
    assert_eq!(
        count_kind(&dwell, "beam_on_still"),
        1,
        "warnings: {}",
        dwell["warnings"]
    );
    let raster = simulated(
        "c31-raster",
        "diode-laser-10w",
        "plywood-3mm",
        &fixture("laser-raster.nc"),
    );
    assert_eq!(
        count_kind(&raster, "beam_on_still"),
        0,
        "warnings: {}",
        raster["warnings"]
    );
}

#[test]
#[ignore = "criterion 32: needs the grblHAL simulator; run with --run-ignored"]
fn c32_outside_gives_one_warning_and_two_passes_without_m8_one_cut_without_air() {
    let outside = simulated(
        "c32-outside",
        "diode-laser-10w",
        "plywood-3mm",
        &fixture("laser-outside.nc"),
    );
    assert_eq!(
        count_kind(&outside, "beam_outside_sheet"),
        1,
        "warnings: {}",
        outside["warnings"]
    );

    let passes = simulated(
        "c32-passes",
        "diode-laser-10w",
        "plywood-3mm",
        &fixture("laser-line-2pass.nc"),
    );
    assert_eq!(
        count_kind(&passes, "cut_without_air"),
        1,
        "warnings: {}",
        passes["warnings"]
    );

    let dir = scratch("c32-m8-first");
    let program = write_program(
        &dir,
        "m8.nc",
        &format!(
            "M8\n{}",
            fs::read_to_string(fixture("laser-line-2pass.nc")).unwrap()
        ),
    );
    let with_air = simulated(
        "c32-m8-first-run",
        "diode-laser-10w",
        "plywood-3mm",
        &program,
    );
    assert_eq!(
        count_kind(&with_air, "cut_without_air"),
        0,
        "M8 first: no warning: {}",
        with_air["warnings"]
    );
}

#[test]
#[ignore = "criterion 33: needs the grblHAL simulator; run with --run-ignored"]
fn c33_two_simulated_runs_of_each_part_d_program_have_identical_warnings_and_boxes() {
    for name in ["laser-still.nc", "laser-outside.nc", "laser-frame.nc"] {
        let a = simulated(
            &format!("c33-a-{name}"),
            "diode-laser-10w",
            "plywood-3mm",
            &fixture(name),
        );
        let b = simulated(
            &format!("c33-b-{name}"),
            "diode-laser-10w",
            "plywood-3mm",
            &fixture(name),
        );
        assert_eq!(a["warnings"], b["warnings"], "{name}: warnings differ");
        assert_eq!(
            a["laser"]["travel"], b["laser"]["travel"],
            "{name}: travel differs"
        );
        assert_eq!(
            a["laser"]["marked"], b["laser"]["marked"],
            "{name}: marked differs"
        );
    }
}

#[test]
#[ignore = "edge: a laser program on a CNC machine: no dose, laser null; needs the grblHAL simulator"]
fn edge_a_laser_program_on_a_mill_gives_a_null_laser_key_and_no_refusal() {
    let dump = simulated(
        "edge-laser-on-mill",
        "hobby-router",
        "plywood-3mm",
        &fixture("laser-line-2pass.nc"),
    );
    assert!(dump["laser"].is_null(), "a mill has no laser key");
}
