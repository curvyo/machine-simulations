//! Black-box test of kthx part B criterion 35 of spec 2vw2 as kthx reads it: `machsim-server --scenario` refuses a scenario
//! with a `[[fault]]` table, with one line that says the faults are for `machsim-ctl run`. Written from the specification.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("tester-kbc-server-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn server_scenario_with_a_fault_table_is_refused_with_one_line_naming_machsim_ctl() {
    let dir = scratch("fault-table");
    let scenario = dir.join("s.toml");
    fs::write(
        &scenario,
        "format_version = 1\n\n[[fault]]\nkind = \"error\"\ncode = 3\nline = 3\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .arg("--scenario")
        .arg(&scenario)
        .output()
        .unwrap();
    assert!(!out.status.success(), "exit 0");
    assert!(out.stdout.is_empty(), "stdout {:?}", out.stdout);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
    assert!(
        stderr.contains("faults are for machsim-ctl run"),
        "{stderr:?}"
    );
}
