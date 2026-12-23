//! Review findings of spec a9j7 parts B and C through `machsim-ctl` (criteria 25, 26 and 27): a job without a library prints the
//! remembered one as the server does, a laser's memory file is ignored also for a catalog combination, and a broken remembered
//! library does not stop the run.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn ctl() -> &'static str {
    env!("CARGO_BIN_EXE_machsim-ctl")
}

fn server() -> PathBuf {
    Path::new(ctl()).with_file_name("machsim-server")
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy(&path, &target);
        } else {
            fs::copy(&path, &target).unwrap();
        }
    }
}

fn copy_config(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ctl-a9j7bc-review-{name}"));
    drop(fs::remove_dir_all(&dir));
    let config = dir.join("config");
    copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../config"),
        &config,
    );
    config
}

fn remember(config: &Path, rel: &str, tools: &str) {
    let path = config.join("machine-tools").join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("format_version = 1\ntools = \"{tools}\"\n")).unwrap();
}

fn run(binary: &str, args: &[&str]) -> Output {
    Command::new(binary)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap()
}

fn tools_line(output: &Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| line.starts_with("tools ="))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_job_without_a_library_prints_the_remembered_one_in_both_programs() {
    let config = copy_config("plain-job");
    remember(&config, "hobby-router.toml", "hobby-tools");
    fs::write(
        config.join("jobs/plain.toml"),
        "format_version = 1\nmachine = \"hobby-router\"\n",
    )
    .unwrap();
    let scenario = config.join("plain.toml");
    fs::write(&scenario, "format_version = 1\njob = \"plain\"\n").unwrap();
    let config_arg = config.display().to_string();
    let scenario_arg = scenario.display().to_string();
    let args = [
        "--config",
        config_arg.as_str(),
        "--scenario",
        scenario_arg.as_str(),
        "--print-scenario",
    ];
    let mut ctl_args = vec!["run"];
    ctl_args.extend_from_slice(&args);
    let from_ctl = tools_line(&run(ctl(), &ctl_args));
    let from_server = tools_line(&run(server().to_str().unwrap(), &args));
    assert_eq!(from_ctl, from_server);
    assert_eq!(from_ctl, "tools = \"hobby-tools\"");
}

#[test]
fn a_laser_ignores_a_hand_placed_memory_file_in_both_programs() {
    let config = copy_config("laser-db");
    // A laser has no memory, whatever file lies there.
    remember(&config, "diode-laser-10w.toml", "hobby-tools");
    let config_arg = config.display().to_string();
    let args = [
        "--config",
        config_arg.as_str(),
        "--machine",
        "diode-laser-10w",
        "--print-scenario",
    ];
    let mut ctl_args = vec!["run"];
    ctl_args.extend_from_slice(&args);
    assert_eq!(tools_line(&run(ctl(), &ctl_args)), "");
    assert_eq!(tools_line(&run(server().to_str().unwrap(), &args)), "");
}

#[test]
fn a_broken_remembered_library_is_no_memory_in_ctl() {
    let config = copy_config("broken");
    fs::write(
        config.join("tools/broken-lib.toml"),
        "format_version = 1\nname = \"x\n",
    )
    .unwrap();
    remember(&config, "hobby-router.toml", "broken-lib");
    let config_arg = config.display().to_string();
    let args = [
        "--config",
        config_arg.as_str(),
        "--machine",
        "hobby-router",
        "--print-scenario",
    ];
    let mut ctl_args = vec!["run"];
    ctl_args.extend_from_slice(&args);
    assert_eq!(tools_line(&run(ctl(), &ctl_args)), "");
    assert_eq!(tools_line(&run(server().to_str().unwrap(), &args)), "");
}
