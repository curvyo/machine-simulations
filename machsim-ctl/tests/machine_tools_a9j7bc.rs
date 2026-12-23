//! Spec a9j7 part B criterion 26 for `machsim-ctl run`: a library that no flag and no job names is the one the machine remembers,
//! decided by the same function as `machsim-server`'s, and the printed scenario names it. The ctl writes no file.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn ctl() -> &'static str {
    env!("CARGO_BIN_EXE_machsim-ctl")
}

fn server() -> PathBuf {
    Path::new(ctl()).with_file_name("machsim-server")
}

/// A copy of `config/` below the target folder with the memory file of `hobby-router`.
fn config(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ctl-m26-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    let status = Command::new("cp")
        .arg("-r")
        .arg(root().join("config"))
        .arg(&dir)
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::create_dir_all(dir.join("machine-tools")).unwrap();
    std::fs::write(
        dir.join("machine-tools/hobby-router.toml"),
        "format_version = 1\ntools = \"hobby-tools\"\n",
    )
    .unwrap();
    dir
}

fn printed(program: &Path, ctl_run: bool, config: &Path, extra: &[&str]) -> String {
    let mut command = Command::new(program);
    if ctl_run {
        command.arg("run");
    }
    let out = command
        .arg("--config")
        .arg(config)
        .args(extra)
        .arg("--print-scenario")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn c26_ctl_and_server_choose_the_machines_library_and_print_it() {
    let config = config("both");
    for (program, ctl_run) in [(PathBuf::from(ctl()), true), (server(), false)] {
        let alone = printed(&program, ctl_run, &config, &["--machine", "hobby-router"]);
        assert!(alone.contains("tools = \"hobby-tools\""), "{alone}");
        // The flag wins; a machine that remembers nothing leaves the library out.
        let flag = printed(
            &program,
            ctl_run,
            &config,
            &["--machine", "hobby-router", "--tools", "probe-tools"],
        );
        assert!(flag.contains("tools = \"probe-tools\""), "{flag}");
        let none = printed(&program, ctl_run, &config, &["--machine", "limits-router"]);
        assert!(!none.contains("tools ="), "{none}");
    }
}

#[test]
fn c26_the_ctl_writes_no_memory_file() {
    let config = config("nowrite");
    let before = std::fs::read_to_string(config.join("machine-tools/hobby-router.toml")).unwrap();
    printed(
        &PathBuf::from(ctl()),
        true,
        &config,
        &["--machine", "hobby-router"],
    );
    assert_eq!(
        std::fs::read_to_string(config.join("machine-tools/hobby-router.toml")).unwrap(),
        before
    );
    assert_eq!(
        std::fs::read_dir(config.join("machine-tools"))
            .unwrap()
            .count(),
        1
    );
}
