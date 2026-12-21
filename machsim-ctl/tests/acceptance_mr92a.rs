//! Tester's black-box acceptance tests of spec mr92 part A through `machsim-ctl`: criteria 2 (placeholder refused, nothing
//! starts), 4 (the names of combinations and their errors), 10 (`machines`), 11 (a `db:` name of another controller runs
//! on the grblHAL stand-in). Written from the spec; the stand-in is `tests/stand-in/grblhal_stand_in.py`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mr92a-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ctl(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(args)
        .current_dir(root())
        .output()
        .unwrap()
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

/// `machsim-ctl run` of the repository's G-code on the stand-in; `events` is the file it writes.
fn run_with(events: &Path, machine: &str) -> Output {
    let events = events.to_str().unwrap();
    let firmware = stand_in();
    let firmware = firmware.to_str().unwrap();
    ctl(&[
        "run",
        "--events",
        events,
        "--firmware",
        firmware,
        "--gcode",
        "tests/fixtures/grblhal-3axis.nc",
        "--machine",
        machine,
    ])
}

fn received(events: &Path) -> Vec<String> {
    let mut name = events.as_os_str().to_owned();
    name.push(".received");
    std::fs::read_to_string(name)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn c10_machines_prints_65_lines_with_the_named_ones_and_the_counts_line() {
    let out = ctl(&["machines"]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 65);
    assert!(lines.contains(&"db:unclephil-volksfraese-vf1 cnc grbl (on grblhal) 560 x 910 mm"));
    assert!(lines.contains(&"db:onefinity-elite-foreman cnc redline (on grblhal) 1245 x 1248 mm"));
    assert!(lines.contains(
        &"db:ortur-laser-master-3--lu3-20a--y-850 laser grbl (on grblhal) work area not known"
    ));
    assert!(lines.contains(&"db:xtool-s1 laser - known, not yet described"));
    assert_eq!(
        lines[64],
        "snapshot 71ac7d9 2026-12-17: 53 entries (34 described, 19 placeholders), 45 machines (42 runnable)"
    );
}

#[test]
fn c10_machines_lines_are_sorted_by_db_name() {
    let text = String::from_utf8(ctl(&["machines"]).stdout).unwrap();
    let names: Vec<&str> = text
        .lines()
        .take(64)
        .map(|l| l.split(' ').next().unwrap())
        .collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);
}

#[test]
fn c2_a_placeholder_on_the_command_line_fails_and_starts_nothing() {
    let dir = scratch("placeholder");
    let events = dir.join("e.txt");
    let out = run_with(&events, "db:xtool-s1");
    assert!(!out.status.success());
    let err =
        String::from_utf8_lossy(&out.stderr).to_string() + &String::from_utf8_lossy(&out.stdout);
    assert!(
        err.contains("db:xtool-s1 is known but not yet described in the machine database:"),
        "{err}"
    );
    assert_eq!(received(&events), Vec::<String>::new());
}

#[test]
fn c4_an_unknown_variant_id_fails_naming_the_axis_and_its_ids() {
    // edge: a combination id with an unknown variant.
    let dir = scratch("unknown-variant");
    let events = dir.join("e.txt");
    let out = run_with(&events, "db:ortur-laser-master-3--lu9--none");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        err.contains("lu9") && err.contains("module") && err.contains("lu2-10a"),
        "{err}"
    );
    assert_eq!(received(&events), Vec::<String>::new());
}

#[test]
fn c4_one_id_of_two_axes_and_ids_on_an_entry_without_variants_fail() {
    // edge: an entry with two variant axes and one id; ids for an entry without variants.
    let dir = scratch("axes-count");
    let events = dir.join("e.txt");
    let two = run_with(&events, "db:ortur-laser-master-3--lu2-10a");
    assert!(!two.status.success());
    assert!(String::from_utf8_lossy(&two.stderr).contains("name one variant of each"));
    let none = run_with(&events, "db:sienci-altmill-4x8--big");
    assert!(!none.status.success());
    assert!(String::from_utf8_lossy(&none.stderr).contains("has 0 variant axes"));
    assert_eq!(received(&events), Vec::<String>::new());
}

#[test]
fn c4_a_combination_without_a_work_area_fails_with_its_text() {
    let dir = scratch("no-work-area");
    let events = dir.join("e.txt");
    let out = run_with(&events, "db:ortur-laser-master-3--lu3-20a--y-850");
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains("the work area of this combination is not known")
    );
}

#[test]
fn c11_onefinity_elite_foreman_runs_on_the_grblhal_stand_in_with_twelve_setup_lines() {
    // Criterion 11 with Frage khc7 A: a non-grbl controller runs on the grblHAL stand-in.
    let dir = scratch("redline-stand-in");
    let events = dir.join("e.txt");
    let out = run_with(&events, "db:onefinity-elite-foreman");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let setup: Vec<String> = received(&events)
        .into_iter()
        .filter(|l| l.starts_with('$'))
        .collect();
    // The twelve, then the homing lines of its assumed home switches (spec anjs part A1).
    assert_eq!(setup.len(), 15, "{setup:?}");
    assert_eq!(setup[12..], ["$22=9", "$23=3", "$27=1.000"]);
}
