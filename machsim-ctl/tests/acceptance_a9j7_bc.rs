//! Tester's black-box acceptance tests of spec a9j7 parts B and C through `machsim-ctl` (criterion 26): the remembered library
//! is the one `machsim-ctl run` names in `--print-scenario`, the same text `machsim-server` prints for the same arguments, a
//! flag still wins, and a broken memory file never stops the run. Each test works on its own copy of `config/`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn ctl() -> &'static str {
    env!("CARGO_BIN_EXE_machsim-ctl")
}

/// `machsim-server` next to `machsim-ctl` in the same target folder.
fn server() -> PathBuf {
    Path::new(ctl()).with_file_name("machsim-server")
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// A scratch copy of `config/` in the target folder: `(folder, config)`.
fn copy_config(name: &str) -> (PathBuf, PathBuf) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ctl-a9j7bc-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    let config = dir.join("config");
    copy(&root().join("config"), &config);
    (dir, config)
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

fn remember(config: &Path, rel: &str, tools: &str) {
    let path = config.join("machine-tools").join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("format_version = 1\ntools = \"{tools}\"\n")).unwrap();
}

fn printed(binary: &str, args: &[&str]) -> Output {
    Command::new(binary)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap()
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn c26_print_scenario_names_the_remembered_library_of_the_machine() {
    let (_dir, config) = copy_config("print");
    remember(&config, "hobby-router.toml", "hobby-tools");
    let config_arg = config.display().to_string();
    let output = printed(
        ctl(),
        &[
            "run",
            "--config",
            &config_arg,
            "--machine",
            "hobby-router",
            "--print-scenario",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let scenario = text(&output);
    assert!(scenario.contains("tools = \"hobby-tools\""), "{scenario}");
}

#[test]
fn c26_ctl_and_server_print_the_same_scenario_for_the_same_arguments() {
    let (_dir, config) = copy_config("same");
    remember(&config, "hobby-router.toml", "hobby-tools");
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
    let ctl_out = printed(ctl(), &ctl_args);
    assert!(
        ctl_out.status.success(),
        "ctl: {}",
        String::from_utf8_lossy(&ctl_out.stderr)
    );
    let server_out = printed(server().to_str().unwrap(), &args);
    assert!(
        server_out.status.success(),
        "server: {}",
        String::from_utf8_lossy(&server_out.stderr)
    );
    let library = |s: &str| {
        s.lines()
            .filter(|l| l.starts_with("tools ="))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(library(&text(&ctl_out)), library(&text(&server_out)));
    assert!(
        text(&ctl_out).contains("tools = \"hobby-tools\""),
        "{}",
        text(&ctl_out)
    );
}

#[test]
fn c26_the_tools_flag_wins_over_the_memory_in_ctl() {
    let (_dir, config) = copy_config("flag");
    remember(&config, "hobby-router.toml", "hobby-tools");
    let config_arg = config.display().to_string();
    let output = printed(
        ctl(),
        &[
            "run",
            "--config",
            &config_arg,
            "--machine",
            "hobby-router",
            "--tools",
            "probe-tools",
            "--print-scenario",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let scenario = text(&output);
    assert!(scenario.contains("tools = \"probe-tools\""), "{scenario}");
    assert!(!scenario.contains("hobby-tools"), "{scenario}");
}

#[test]
fn c27_a_broken_memory_file_never_stops_ctl() {
    let (_dir, config) = copy_config("broken");
    fs::create_dir_all(config.join("machine-tools")).unwrap();
    fs::write(
        config.join("machine-tools/hobby-router.toml"),
        "format_version = 1\ntools = \"x\n",
    )
    .unwrap();
    let config_arg = config.display().to_string();
    let output = printed(
        ctl(),
        &[
            "run",
            "--config",
            &config_arg,
            "--machine",
            "hobby-router",
            "--print-scenario",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        text(&output).contains("machine = \"hobby-router\""),
        "{}",
        text(&output)
    );
}

#[test]
fn c25_a_laser_has_no_remembered_library_in_the_printed_scenario() {
    let (_dir, config) = copy_config("laser");
    remember(&config, "diode-laser-10w.toml", "hobby-tools");
    let config_arg = config.display().to_string();
    let output = printed(
        ctl(),
        &[
            "run",
            "--config",
            &config_arg,
            "--machine",
            "diode-laser-10w",
            "--print-scenario",
        ],
    );
    // A laser has no tools: the memory is not read for it, so the printed scenario names no library.
    let scenario = text(&output);
    assert!(!scenario.contains("hobby-tools"), "{scenario}");
}
