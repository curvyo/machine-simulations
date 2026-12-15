//! Spec 2vw2 part A criteria 3 and 4 for `machsim-ctl`: `--tcp` takes `<addr:port>` and the loopback rule, and neither
//! binary binds a sender socket or opens a pty itself.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[path = "../../tests/support/reap.rs"]
mod reap;

fn stand_in() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/stand-in/grblhal_stand_in.py")
}

fn events(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ctl-2vw2-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("e.txt")
}

fn run(name: &str, extra: &[&str]) -> std::process::Child {
    Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--events"])
        .arg(events(name))
        .arg("--firmware")
        .arg(stand_in())
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn stderr_of(mut child: std::process::Child) -> (Option<i32>, String) {
    let status = child.wait().unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut text).unwrap();
    (status.code(), text)
}

#[test]
fn c3_a_non_loopback_tcp_address_exits_2_without_the_switch() {
    let (code, stderr) = stderr_of(run("refuse", &["--tcp", "0.0.0.0:0"]));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains(
            "--tcp 0.0.0.0:0 is not a loopback address; add --open-to-network to let other computers connect"
        ),
        "{stderr}"
    );
    let (code, stderr) = stderr_of(run("nonsense", &["--tcp", "nonsense"]));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("--tcp `nonsense`"), "{stderr}");
}

#[test]
fn c3_with_the_switch_the_port_is_bound_and_the_warning_is_printed_and_loopback_forms_need_none() {
    for (name, address, network) in [
        ("net", "0.0.0.0:0", true),
        ("v6", "[::1]:0", false),
        ("local", "localhost:0", false),
        ("plain", "127.0.0.1:0", false),
    ] {
        let mut extra = vec!["--tcp", address];
        if network {
            extra.push("--open-to-network");
        }
        let mut child = run(name, &extra);
        let mut line = String::new();
        BufReader::new(child.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert!(line.starts_with("tcp "), "{address}: {line:?}");
        reap::kill_tree(&mut child);
        let mut stderr = String::new();
        std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut stderr).unwrap();
        assert_eq!(
            stderr.contains("open to the network"),
            network,
            "{address}: {stderr}"
        );
    }
}

#[test]
fn c4_neither_binary_binds_a_sender_socket_or_opens_a_pty_itself() {
    for crate_name in ["machsim-ctl", "machsim-server"] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(crate_name)
            .join("src");
        for entry in std::fs::read_dir(source).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for word in ["TcpListener::bind", "openpt", "pty::open", "listen_pty"] {
                assert!(!text.contains(word), "{}: {word}", path.display());
            }
        }
    }
}
