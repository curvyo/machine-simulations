//! Acceptance tests of spec 2vw2 part C for `machsim-ctl run` (criterion 37), written from the specification before the
//! implementation was read. Black box: the binary, its standard output, the TCP port it announces, and the text of
//! `--print-scenario` compared with the server's.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::{self, File};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures").join(name)
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

fn sender_file() -> PathBuf {
    fixture("scenarios/sender.toml")
}

fn ctl() -> &'static str {
    env!("CARGO_BIN_EXE_machsim-ctl")
}

/// `machsim-server` next to `machsim-ctl` in the same target folder.
fn server() -> PathBuf {
    Path::new(ctl()).with_file_name("machsim-server")
}

fn space(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ctl-2vw2c-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// SIGTERM, then SIGKILL after 15 s; always reaped.
fn end(child: &mut Child) {
    drop(
        Command::new("kill")
            .arg("-TERM")
            .arg(child.id().to_string())
            .status(),
    );
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        if child.try_wait().unwrap().is_some() {
            return;
        }
        if Instant::now() >= until {
            child.kill().unwrap();
            child.wait().unwrap();
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The port of the `tcp <addr:port>` line on standard output, once it is printed.
fn announced_port(stdout: &Path, wait: Duration) -> Option<u16> {
    let until = Instant::now() + wait;
    loop {
        if let Ok(text) = fs::read_to_string(stdout) {
            for line in text.lines() {
                if let Some(addr) = line.strip_prefix("tcp ") {
                    return addr.rsplit(':').next()?.parse().ok();
                }
            }
        }
        if Instant::now() >= until {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn c37_run_with_the_file_announces_and_serves_the_files_port() {
    let dir = space("run");
    let stdout = dir.join("stdout.txt");
    let mut child = Command::new(ctl())
        .arg("run")
        .arg("--scenario")
        .arg(sender_file())
        .arg("--events")
        .arg(dir.join("out.txt"))
        .arg("--firmware")
        .arg(stand_in())
        .stdin(Stdio::null())
        .stdout(File::create(&stdout).unwrap())
        .stderr(File::create(dir.join("stderr.txt")).unwrap())
        .spawn()
        .unwrap();
    let port = announced_port(&stdout, Duration::from_secs(60));
    let connected = port.is_some_and(|p| p != 0 && TcpStream::connect(("127.0.0.1", p)).is_ok());
    end(&mut child);
    assert!(
        connected,
        "no connectable tcp port announced; stdout {:?}",
        fs::read_to_string(&stdout).unwrap_or_default()
    );
}

#[test]
fn c37_a_recording_in_the_file_is_refused_by_machsim_ctl() {
    let dir = space("recording");
    let file = dir.join("rec.toml");
    fs::write(
        &file,
        format!(
            "format_version = 1\nrecording = \"{}\"\n",
            fixture("3axis-lines.events.txt.gz").display()
        ),
    )
    .unwrap();
    let out = Command::new("timeout")
        .arg("30")
        .arg(ctl())
        .arg("run")
        .arg("--scenario")
        .arg(&file)
        .arg("--events")
        .arg(dir.join("out.txt"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "a recording was accepted: {stderr}");
    assert!(
        stderr.contains("machsim-ctl runs a firmware; a recording is for machsim-server"),
        "stderr {stderr:?}"
    );
}

#[test]
fn c37_print_scenario_of_ctl_is_the_same_text_as_the_servers() {
    let ctl_out = Command::new(ctl())
        .args(["run", "--scenario"])
        .arg(sender_file())
        .arg("--print-scenario")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        ctl_out.status.success(),
        "ctl: {}",
        String::from_utf8_lossy(&ctl_out.stderr)
    );
    let server_out = Command::new(server())
        .arg("--scenario")
        .arg(sender_file())
        .arg("--print-scenario")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        server_out.status.success(),
        "server: {}",
        String::from_utf8_lossy(&server_out.stderr)
    );
    let text = String::from_utf8_lossy(&ctl_out.stdout).into_owned();
    assert_eq!(text, String::from_utf8_lossy(&server_out.stdout));
    assert!(text.contains("machine = \"probe-router\""), "{text}");
    assert!(text.contains("[sender]"), "{text}");
}
