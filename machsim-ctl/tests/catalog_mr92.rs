//! Spec mr92 part A criteria 2, 4 and 10 for `machsim-ctl`: the names of combinations, the placeholder text and the
//! listing (no firmware needed: the refusals happen before any firmware starts).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::process::Command;

fn ctl(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(args)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
        .output()
        .unwrap()
}

fn refused(machine: &str, text: &str) {
    let events = Path::new(env!("CARGO_TARGET_TMPDIR")).join("mr92-refused.events.txt");
    drop(std::fs::remove_file(&events));
    let out = ctl(&[
        "run",
        "--events",
        events.to_str().unwrap(),
        "--machine",
        machine,
        "--gcode",
        "tests/fixtures/grblhal-3axis.nc",
    ]);
    assert!(!out.status.success(), "{machine}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains(text), "{machine}: {stderr}");
    assert!(!events.exists(), "{machine} started something");
}

#[test]
fn c2_a_placeholder_and_c4_wrong_combinations_start_nothing() {
    refused(
        "db:xtool-s1",
        "db:xtool-s1 is known but not yet described in the machine database: ",
    );
    refused(
        "db:ortur-laser-master-3--lu9--none",
        "ortur-laser-master-3 has no variant `lu9` on axis `module`",
    );
    refused(
        "db:ortur-laser-master-3--lu2-10a",
        "has 2 variant axes (module, extension); name one variant of each",
    );
    refused("db:sienci-altmill-4x8--big", "has 0 variant axes");
    refused(
        "db:ortur-laser-master-3--lu3-20a--y-850",
        "the work area of this combination is not known",
    );
}

#[test]
fn c10_machines_lists_the_vf1_the_redline_machine_and_the_unknown_work_area() {
    let out = ctl(&["machines"]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 65);
    for wanted in [
        "db:unclephil-volksfraese-vf1 cnc grbl (on grblhal) 560 x 910 mm",
        "db:onefinity-elite-foreman cnc redline (on grblhal) 1245 x 1248 mm",
        "db:ortur-laser-master-3--lu3-20a--y-850 laser grbl (on grblhal) work area not known",
        "db:xtool-s1 laser - known, not yet described",
    ] {
        assert!(lines.contains(&wanted), "{wanted}");
    }
}
