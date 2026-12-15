//! Acceptance tests of spec 2vw2 part A for `machsim-ctl run`: criterion 3 (the loopback rule for `--tcp` with `<addr:port>`
//! and `--open-to-network`), written from the spec, black box.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ctl-2vw2a-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn c03_ctl_refuses_a_non_loopback_tcp_without_the_switch() {
    let dir = scratch("refuse");
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .arg("--config")
        .arg(root().join("config"))
        .args(["--machine", "hobby-router", "--tools", "hobby-tools"])
        .args(["--tcp", "0.0.0.0:0"])
        .arg("--firmware")
        .arg(stand_in())
        .arg("--events")
        .arg(dir.join("out.txt"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(2),
        "stderr {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(
            "--tcp 0.0.0.0:0 is not a loopback address; add --open-to-network to let other computers connect"
        ),
        "stderr {stderr:?}"
    );
}

#[test]
fn c03_ctl_with_the_switch_announces_the_address_and_warns_once() {
    let dir = scratch("open");
    let stdout_path = dir.join("stdout.txt");
    let stderr_path = dir.join("stderr.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .arg("--config")
        .arg(root().join("config"))
        .args(["--machine", "hobby-router", "--tools", "hobby-tools"])
        .args(["--tcp", "0.0.0.0:0", "--open-to-network"])
        .arg("--firmware")
        .arg(stand_in())
        .arg("--events")
        .arg(dir.join("out.txt"))
        .stdin(Stdio::null())
        .stdout(fs::File::create(&stdout_path).unwrap())
        .stderr(fs::File::create(&stderr_path).unwrap())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(60);
    let announced = loop {
        let text = fs::read_to_string(&stdout_path).unwrap_or_default();
        if text.contains("tcp 0.0.0.0:") && text.contains('\n') {
            break text;
        }
        assert!(Instant::now() < end, "no tcp line; stdout {text:?}");
        std::thread::sleep(Duration::from_millis(20));
    };
    let line = announced.lines().find(|l| l.starts_with("tcp ")).unwrap();
    assert!(!line.ends_with(":0"), "port not picked: {line}");
    let stderr_now = fs::read_to_string(&stderr_path).unwrap_or_default();
    let warning = "is open to the network: anyone who can reach this computer can move the simulated machine. GRBL's protocol has no password.";
    assert_eq!(
        stderr_now.matches(warning).count(),
        1,
        "stderr {stderr_now:?}"
    );
    Command::new("kill")
        .arg("-TERM")
        .arg(child.id().to_string())
        .status()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(15);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > end {
            child.kill().unwrap();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(child.wait());
}

/// Review finding: `--controller linuxcnc` takes the port of `--tcp` only (linuxcncrsh is patched to listen on 127.0.0.1), so
/// an address it cannot honour and `--open-to-network` are refused instead of silently dropped.
#[test]
fn c03_ctl_with_linuxcnc_refuses_an_address_and_the_network_switch_it_cannot_honour() {
    let dir = scratch("linuxcnc");
    for (extra, named) in [
        (
            vec!["--tcp", "0.0.0.0:5000", "--open-to-network"],
            "--open-to-network",
        ),
        (vec!["--tcp", "[::1]:5000"], "--tcp [::1]:5000"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
            .arg("run")
            .args(["--controller", "linuxcnc"])
            .args(&extra)
            .arg("--events")
            .arg(dir.join("out.txt"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{extra:?}: {stderr}");
        assert!(stderr.contains(named), "{extra:?}: {stderr}");
        assert!(stderr.contains("127.0.0.1 only"), "{extra:?}: {stderr}");
    }
}
