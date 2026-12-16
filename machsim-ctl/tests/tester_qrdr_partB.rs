//! Tester's black-box acceptance tests of spec qrdr Part B for `machsim-ctl`: the laser machine file errors (criterion 8,
//! no firmware needed), the setup lines (criteria 9 and 17, the dump's settings), the Z and tool-change warnings (criteria
//! 10 and 11) and the catalog laser entries (criterion 17). The firmware ones are `#[ignore]` and named by criterion. Criteria
//! 7, 12 to 16 need `Hello`, the headless app or the rule file and are not covered here. Written from the specification.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tester-qrdr-b-{name}"));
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

/// A copy of the shipped `config` with one extra machine file `name.toml` holding `text`.
fn config_with_machine(dir: &Path, name: &str, text: &str) -> PathBuf {
    let config = dir.join("config");
    copy_tree(&root().join("config"), &config);
    fs::write(config.join("machines").join(format!("{name}.toml")), text).unwrap();
    config
}

fn text_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `machsim-ctl run --machine <name>` with `config`, a program and setup lines; `timeout` guards the wall clock.
fn ctl_run(
    dir: &Path,
    config: &Path,
    machine: &str,
    program: Option<&Path>,
    setup: &[&str],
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
        .args(["--speed", "0", "--exit-when-idle"]);
    if let Some(program) = program {
        command.arg("--gcode").arg(program);
    }
    for line in setup {
        command.arg("--setup").arg(line);
    }
    if dump {
        command.arg("--dump").arg(dir.join("dump.json"));
    }
    command.output().unwrap()
}

fn dump_of(dir: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(dir.join("dump.json")).unwrap()).unwrap()
}

fn setting(dump: &Value, key: &str) -> String {
    dump["firmware"]["settings"]["values"][key]
        .as_str()
        .unwrap_or_else(|| panic!("setting ${key} is not in the dump: {dump}"))
        .to_owned()
}

fn write_program(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

// ---- criterion 8: one fixture-like file per invalid case, one location line each ------------------------------------------

const AXES: &str = "[axis.x]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 400\n\n[axis.y]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 400\n";

fn machine_text(head: &str, tail: &str) -> String {
    format!("format_version = 1\nname = \"Bad\"\n{head}\n{AXES}\n{tail}\n")
}

/// Runs a machine file that must be refused and returns the stderr; checks it is one `<file>:<line>:<column>: <message>` line.
fn refused(case: &str, text: &str) -> String {
    let dir = scratch(&format!("c08-{case}"));
    let config = config_with_machine(&dir, "bad", text);
    let output = ctl_run(&dir, &config, "bad", None, &[], false);
    let stderr = text_of(&output);
    assert!(!output.status.success(), "{case}: the file must be refused");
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
fn c08_a_laser_without_a_laser_table_is_refused_naming_the_table() {
    let text = machine_text("kind = \"laser\"", "");
    let line = refused("no-table", &text);
    assert!(line.contains("[laser]"), "{line}");
}

#[test]
fn c08_a_laser_table_on_a_mill_is_refused_naming_the_table() {
    let text = machine_text("", "[laser]\npower_w = 10\n");
    let line = refused("on-mill", &text);
    assert!(line.contains("[laser]"), "{line}");
}

#[test]
fn c08_power_w_zero_is_refused_naming_power_w() {
    let text = machine_text("kind = \"laser\"", "[laser]\npower_w = 0\ns_max = 1000\n");
    assert!(refused("power-zero", &text).contains("power_w"));
}

#[test]
fn c08_s_max_zero_is_refused_naming_s_max() {
    let text = machine_text("kind = \"laser\"", "[laser]\npower_w = 10\ns_max = 0\n");
    assert!(refused("smax-zero", &text).contains("s_max"));
}

#[test]
fn c08_a_curve_not_starting_at_zero_is_refused_naming_curve() {
    let text = machine_text(
        "kind = \"laser\"",
        "[laser]\npower_w = 10\ncurve = [[10, 0], [1000, 10]]\n",
    );
    assert!(refused("curve-start", &text).contains("curve"));
}

#[test]
fn c08_a_curve_not_ending_at_s_max_is_refused_naming_curve() {
    let text = machine_text(
        "kind = \"laser\"",
        "[laser]\npower_w = 10\ncurve = [[0, 0], [500, 5]]\n",
    );
    assert!(refused("curve-end", &text).contains("curve"));
}

#[test]
fn c08_a_falling_curve_is_refused_naming_curve() {
    let text = machine_text(
        "kind = \"laser\"",
        "[laser]\npower_w = 10\ncurve = [[0, 0], [500, 6], [1000, 2]]\n",
    );
    assert!(refused("curve-falls", &text).contains("curve"));
}

#[test]
fn c08_a_one_point_curve_is_refused_naming_curve() {
    let text = machine_text(
        "kind = \"laser\"",
        "[laser]\npower_w = 10\ncurve = [[0, 0]]\n",
    );
    assert!(refused("curve-one", &text).contains("curve"));
}

#[test]
fn c08_a_sixty_five_point_curve_is_refused_naming_curve() {
    let pairs: Vec<String> = (0..65)
        .map(|i| format!("[{}, {}]", i * 1000 / 64, i))
        .collect();
    let text = machine_text(
        "kind = \"laser\"",
        &format!("[laser]\npower_w = 10\ncurve = [{}]\n", pairs.join(", ")),
    );
    assert!(refused("curve-65", &text).contains("curve"));
}

#[test]
fn c08_a_laser_with_a_changer_is_refused_naming_the_changer() {
    // The shipped atc-router with kind = "laser" and a laser table: the changer is the only thing wrong.
    let atc = fs::read_to_string(root().join("config/machines/atc-router.toml")).unwrap();
    let name_line = atc.lines().find(|l| l.starts_with("name")).unwrap();
    let text = atc.replacen(
        name_line,
        &format!("{name_line}\nkind = \"laser\"\n[laser]\npower_w = 10\ns_max = 1000"),
        1,
    );
    let line = refused("changer", &text);
    assert!(line.contains("changer"), "{line}");
}

// ---- criteria 9 and 17: the setup lines in the firmware's settings (real firmware) --------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator (criterion 9)"]
fn c09_the_laser_setup_lines_are_in_the_settings_and_a_later_setup_line_wins() {
    let dir = scratch("c09-plain");
    let program = write_program(&dir, "p.nc", "G21 G90 F600\nM4 S500\nG1 X1\nM5\n");
    let config = root().join("config");

    let plain = ctl_run(&dir, &config, "diode-laser-10w", Some(&program), &[], true);
    assert!(plain.status.success(), "{}", text_of(&plain));
    let dump = dump_of(&dir);
    assert_eq!(setting(&dump, "32"), "1", "$32=1 without --setup");
    assert_eq!(
        setting(&dump, "30"),
        "1000.000",
        "$30 is s_max with three decimals"
    );
    assert_eq!(setting(&dump, "31"), "0.000", "$31=0 (three decimals)");

    let dir2 = scratch("c09-setup-32");
    let program2 = write_program(&dir2, "p.nc", "G21 G90 F600\nM4 S500\nG1 X1\nM5\n");
    let overridden = ctl_run(
        &dir2,
        &config,
        "diode-laser-10w",
        Some(&program2),
        &["$32=0"],
        true,
    );
    assert!(overridden.status.success(), "{}", text_of(&overridden));
    assert_eq!(
        setting(&dump_of(&dir2), "32"),
        "0",
        "the later --setup $32=0 must win"
    );

    let dir3 = scratch("c09-setup-30");
    let program3 = write_program(&dir3, "p.nc", "G21 G90 F600\nM4 S500\nG1 X1\nM5\n");
    let s_max = ctl_run(
        &dir3,
        &config,
        "diode-laser-10w",
        Some(&program3),
        &["$30=800"],
        true,
    );
    assert!(s_max.status.success(), "{}", text_of(&s_max));
    assert_eq!(
        setting(&dump_of(&dir3), "30"),
        "800.000",
        "the later --setup $30=800 must win over s_max"
    );
}

#[test]
#[ignore = "needs the built grblHAL Simulator (criterion 17, the catalog laser entries)"]
fn c17_the_catalog_laser_entries_get_the_laser_setup_lines_and_run() {
    for machine in ["db:creality-falcon2-40w", "db:xtool-d1-pro"] {
        let dir = scratch(&format!("c17-{}", machine.replace([':', '-'], "_")));
        let program = write_program(&dir, "p.nc", "G21 G90 F600\nM4 S500\nG1 X1\nM5\n");
        let output = ctl_run(
            &dir,
            &root().join("config"),
            machine,
            Some(&program),
            &[],
            true,
        );
        assert!(output.status.success(), "{machine}: {}", text_of(&output));
        let dump = dump_of(&dir);
        assert_eq!(setting(&dump, "32"), "1", "{machine}: $32=1");
        assert_eq!(
            setting(&dump, "30"),
            "1000.000",
            "{machine}: $30 is s_max 1000 (assumed or vendor)"
        );
        assert_eq!(setting(&dump, "31"), "0.000", "{machine}: $31=0");
    }
}

// ---- criteria 10 and 11: warnings (real firmware) ----------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator (criterion 10)"]
fn c10_a_z_move_on_a_laser_without_z_warns_once_and_moves_only_the_xy_axes() {
    let dir = scratch("c10-with-z");
    let program = write_program(
        &dir,
        "z.nc",
        "G21 G90 F600\nM4 S500\nG1 X1\nG0 Z5\nG1 X2\nM5\n",
    );
    let with_z = ctl_run(
        &dir,
        &root().join("config"),
        "diode-laser-10w",
        Some(&program),
        &[],
        true,
    );
    assert!(with_z.status.success(), "{}", text_of(&with_z));
    let dump = dump_of(&dir);
    let warnings: Vec<&Value> = dump["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["kind"] == "z_without_axis")
        .collect();
    assert_eq!(
        warnings.len(),
        1,
        "exactly one z_without_axis warning: {}",
        dump["warnings"]
    );

    let dir2 = scratch("c10-no-z");
    let program2 = write_program(&dir2, "p.nc", "G21 G90 F600\nM4 S500\nG1 X1\nG1 X2\nM5\n");
    let without = ctl_run(
        &dir2,
        &root().join("config"),
        "diode-laser-10w",
        Some(&program2),
        &[],
        true,
    );
    assert!(without.status.success(), "{}", text_of(&without));
    let dump2 = dump_of(&dir2);
    assert_eq!(dump["position"]["x"], dump2["position"]["x"]);
    assert_eq!(dump["position"]["y"], dump2["position"]["y"]);
}

#[test]
#[ignore = "needs the built grblHAL Simulator (criterion 10, machine with a focus axis)"]
fn c10_a_laser_with_an_axis_z_gets_no_z_warning() {
    let dir = scratch("c10-axis-z");
    let text = fs::read_to_string(root().join("config/machines/diode-laser-10w.toml")).unwrap();
    let with_axis =
        format!("{text}\n[axis.z]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 50\n");
    let config = config_with_machine(&dir, "diode-z", &with_axis);
    let program = write_program(
        &dir,
        "z.nc",
        "G21 G90 F600\nM4 S500\nG1 X1\nG0 Z5\nG1 X2\nM5\n",
    );
    let output = ctl_run(&dir, &config, "diode-z", Some(&program), &[], true);
    assert!(output.status.success(), "{}", text_of(&output));
    let dump = dump_of(&dir);
    assert!(
        dump["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|w| w["kind"] != "z_without_axis"),
        "a laser with [axis.z] must not warn: {}",
        dump["warnings"]
    );
}

#[test]
#[ignore = "needs the built grblHAL Simulator (criterion 11)"]
fn c11_a_tool_change_on_a_laser_warns_once_and_moves_nothing_extra() {
    let dir = scratch("c11");
    let program = write_program(&dir, "t.nc", "G21 G90 F600\nT2 M6\nM4 S500\nG1 X1\nM5\n");
    let output = ctl_run(
        &dir,
        &root().join("config"),
        "diode-laser-10w",
        Some(&program),
        &[],
        true,
    );
    assert!(output.status.success(), "{}", text_of(&output));
    let dump = dump_of(&dir);
    let changes: Vec<&Value> = dump["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["kind"] == "tool_change_on_laser")
        .collect();
    assert_eq!(
        changes.len(),
        1,
        "one tool_change_on_laser warning: {}",
        dump["warnings"]
    );
    assert_eq!(
        dump["position"]["x"].as_f64().unwrap(),
        1.0,
        "the X move after the change is unchanged"
    );
}
