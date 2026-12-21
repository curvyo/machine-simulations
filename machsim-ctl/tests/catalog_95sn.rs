//! Spec 95sn part B for `machsim-ctl`: `machines`, `--machine db:<id>`, the lines the firmware gets first, the
//! rejected line and the refusals (criteria 15 to 19). The gate runs against `tests/stand-in/grblhal_stand_in.py`; the
//! test that needs the built simulator is `#[ignore]`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("95sn-{name}"));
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

/// `machsim-ctl run` with the stand-in (or the built simulator when `firmware` is `None`) and `extra` arguments.
fn run(events: &Path, firmware: Option<&Path>, extra: &[&str]) -> Output {
    let events = events.to_str().unwrap();
    let mut args = vec!["run", "--events", events];
    let firmware = firmware.map(|p| p.to_str().unwrap().to_owned());
    if let Some(path) = &firmware {
        args.extend(["--firmware", path]);
    }
    args.extend(extra);
    ctl(&args)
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

#[test]
fn c19_machines_lists_the_snapshot() {
    let out = ctl(&["machines"]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    // Spec mr92 criterion 10: 45 machines and 19 placeholders, then the counts line.
    assert_eq!(lines.len(), 65);
    assert!(lines.contains(&"db:sienci-altmill-4x8 cnc grblhal 1265 x 2460 mm"));
    assert!(lines.contains(&"db:xtool-d1-pro laser grbl (on grblhal) 430 x 400 mm"));
    assert!(lines.contains(&"db:unclephil-volksfraese-vf1 cnc grbl (on grblhal) 560 x 910 mm"));
    assert!(lines.contains(&"db:xtool-s1 laser - known, not yet described"));
    assert_eq!(
        lines[64],
        "snapshot 71ac7d9 2026-12-17: 53 entries (34 described, 19 placeholders), 45 machines (42 runnable)"
    );
}

#[test]
fn c15_the_firmware_gets_the_entrys_lines_before_the_scenarios_settings() {
    let dir = scratch("c15");
    let scenario = dir.join("only-settings.toml");
    std::fs::write(
        &scenario,
        "format_version = 1\nsettings = [\"$110=5000\"]\n",
    )
    .unwrap();
    let events = dir.join("e.txt");
    let out = run(
        &events,
        Some(&stand_in()),
        &[
            "--machine",
            "db:foxalien-masuter-pro",
            "--gcode",
            "tests/fixtures/grblhal-3axis.nc",
            "--scenario",
            scenario.to_str().unwrap(),
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = received(&events);
    assert_eq!(
        lines[..16],
        [
            "$100=250.000",
            "$101=250.000",
            "$102=250.000",
            "$110=2000.000",
            "$111=2000.000",
            "$112=500.000",
            "$120=500.000",
            "$121=500.000",
            "$122=200.000",
            "$130=380.000",
            "$131=380.000",
            "$132=50.000",
            // The homing lines of its home switches (spec anjs part A1), then the scenario's setting.
            "$22=9",
            "$23=3",
            "$27=1.000",
            "$110=5000"
        ]
    );
}

#[test]
fn c17_a_rejected_line_stops_the_run_and_leaves_nothing_running() {
    let dir = scratch("c17");
    let source = std::fs::read_to_string(stand_in()).unwrap();
    let broken = source.replace(r#" 122: "10.000","#, "");
    assert_ne!(source, broken);
    let firmware = dir.join("stand_in_without_122.py");
    std::fs::write(&firmware, broken).unwrap();
    std::fs::set_permissions(
        &firmware,
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    let events = dir.join("e.txt");
    let out = run(
        &events,
        Some(&firmware),
        &[
            "--machine",
            "db:sienci-altmill-4x8",
            "--gcode",
            "tests/fixtures/grblhal-3axis.nc",
        ],
    );
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("db:sienci-altmill-4x8: the firmware rejected `$122=200.000`: error:3"),
        "{stderr}"
    );
    let left = Command::new("pgrep")
        .arg("-f")
        .arg(&events)
        .output()
        .unwrap();
    assert!(
        !left.status.success(),
        "a firmware process is still running"
    );
}

#[test]
fn c18_an_unknown_id_and_another_controller_start_nothing() {
    let dir = scratch("c18");
    for (args, text) in [
        (
            vec!["--machine", "db:nothing-here"],
            "db:nothing-here is not in the machine database snapshot (71ac7d9, 2026-12-17); machsim-ctl machines lists the 64 machines",
        ),
        (
            vec![
                "--machine",
                "db:sienci-altmill-4x8",
                "--controller",
                "linuxcnc",
            ],
            "db:sienci-altmill-4x8 runs on grblhal (controller grblhal), not linuxcnc",
        ),
    ] {
        let events = dir.join("e.txt");
        let out = run(&events, Some(&stand_in()), &args);
        assert!(!out.status.success(), "{args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(text), "{stderr}");
        assert!(!events.exists(), "{args:?} started something");
    }
}

/// The built grblHAL stores the values and prints them back (`$$`), so the dump shows them.
#[test]
#[ignore = "95sn criterion 16: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_the_built_simulator_holds_the_altmills_settings() {
    let dir = scratch("c16");
    let dump = dir.join("dump.json");
    let out = run(
        &dir.join("e.txt"),
        None,
        &[
            "--machine",
            "db:sienci-altmill-4x8",
            "--gcode",
            "tests/fixtures/grblhal-3axis.nc",
            "--dump",
            dump.to_str().unwrap(),
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dump).unwrap()).unwrap();
    let values = &json["firmware"]["settings"]["values"];
    assert_eq!(values["110"], "25000.000");
    assert_eq!(values["120"], "500.000");
    assert_eq!(values["130"], "1265.000");
    assert_eq!(values["131"], "2460.000");
    assert_eq!(values["132"], "210.000");
}
