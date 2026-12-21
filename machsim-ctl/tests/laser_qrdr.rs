//! Spec qrdr part B for `machsim-ctl`: the setup lines of a laser (criterion 9) and a database laser (criterion 17). The
//! gate runs against `tests/stand-in/grblhal_stand_in.py`; the test that needs the built simulator is `#[ignore]`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("qrdr-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(events: &Path, firmware: Option<&Path>, extra: &[&str]) -> Output {
    let mut args = vec!["run", "--events", events.to_str().unwrap()];
    let firmware = firmware.map(|p| p.to_str().unwrap().to_owned());
    if let Some(path) = &firmware {
        args.extend(["--firmware", path]);
    }
    args.extend(extra);
    Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(&args)
        .current_dir(root())
        .output()
        .unwrap()
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

fn received(events: &Path) -> Vec<String> {
    let mut name = events.as_os_str().to_owned();
    name.push(".received");
    std::fs::read_to_string(name)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

fn position(lines: &[String], line: &str) -> usize {
    lines
        .iter()
        .position(|l| l == line)
        .unwrap_or_else(|| panic!("`{line}` not in {lines:?}"))
}

const LASER_SCENARIO: &str = "tests/fixtures/scenarios/laser.toml";
const PROGRAM: &str = "config/programs/laser-square.nc";

#[test]
fn c09_the_firmware_gets_the_laser_lines_before_the_scenarios_settings_and_setup() {
    let dir = scratch("c9a");
    let events = dir.join("e.txt");
    let out = run(
        &events,
        Some(&stand_in()),
        &[
            "--scenario",
            LASER_SCENARIO,
            "--gcode",
            PROGRAM,
            "--setup",
            "$32=0",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = received(&events);
    let (mode, full, off) = (
        position(&lines, "$32=1"),
        position(&lines, "$30=1000"),
        position(&lines, "$31=0"),
    );
    assert_eq!((full, off), (mode + 1, mode + 2), "{lines:?}");
    assert!(
        off < position(&lines, "$110=5000"),
        "before the scenario's settings: {lines:?}"
    );
    assert!(
        position(&lines, "$110=5000") < position(&lines, "$32=0"),
        "--setup comes last, so it wins: {lines:?}"
    );
    // The stand-in keeps the last value of each setting, as the firmware does.
    assert!(
        lines.iter().filter(|l| l.starts_with("$32=")).count() == 2,
        "{lines:?}"
    );
}

#[test]
fn c09_without_setup_the_laser_lines_stand() {
    let dir = scratch("c9b");
    let events = dir.join("e.txt");
    let out = run(
        &events,
        Some(&stand_in()),
        &["--scenario", LASER_SCENARIO, "--gcode", PROGRAM],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = received(&events);
    assert!(
        position(&lines, "$32=1") < position(&lines, "$110=5000"),
        "{lines:?}"
    );
    assert!(!lines.iter().any(|l| l == "$32=0"), "{lines:?}");
    // Criterion 16: a laser has no pads, so no probe rule file goes to the firmware (the stand-in copies `-P` next to it).
    let mut rules = events.as_os_str().to_owned();
    rules.push(".rules");
    assert!(!Path::new(&rules).exists(), "a probe rule file was written");
}

#[test]
fn c09_a_mill_gets_no_laser_lines() {
    let dir = scratch("c9c");
    let events = dir.join("e.txt");
    let out = run(
        &events,
        Some(&stand_in()),
        &[
            "--gcode",
            "tests/fixtures/grblhal-3axis.nc",
            "--setup",
            "$110=5000",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = received(&events);
    assert!(
        !lines
            .iter()
            .any(|l| l.starts_with("$32=") || l.starts_with("$30=")),
        "{lines:?}"
    );
}

#[test]
fn c17_a_database_laser_gets_the_catalogs_lines_then_the_laser_lines() {
    let dir = scratch("c17");
    let events = dir.join("e.txt");
    let out = run(
        &events,
        Some(&stand_in()),
        &["--machine", "db:creality-falcon2-40w", "--gcode", PROGRAM],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = received(&events);
    assert_eq!(lines[0], "$100=250.000", "{lines:?}");
    // A laser has no home switches in part A1 of spec anjs: `$22=0`, then the laser's lines.
    assert_eq!(
        lines[12..16],
        ["$22=0", "$32=1", "$30=1000", "$31=0"],
        "{lines:?}"
    );
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c09_the_real_firmware_lists_the_laser_settings() {
    let dir = scratch("c9real");
    let events = dir.join("e.txt");
    let dump = dir.join("dump.json");
    let out = run(
        &events,
        None,
        &[
            "--scenario",
            LASER_SCENARIO,
            "--gcode",
            PROGRAM,
            "--dump",
            dump.to_str().unwrap(),
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = std::fs::read_to_string(&dump).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let values = &json["firmware"]["settings"]["values"];
    assert_eq!(values["32"], "1", "{values}");
    assert_eq!(values["30"], "1000.000", "{values}");
    assert_eq!(values["31"], "0.000", "{values}");
}
