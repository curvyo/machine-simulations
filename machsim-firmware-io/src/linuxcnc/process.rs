//! The processes of LinuxCNC, from shell commands to the stop sequence.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process, kill_process_group};

use super::{READY_TIMEOUT, SAMPLER_SHM_KEY, STOP_TIMEOUT};
use crate::Error;

pub(super) fn shell(env_script: &Path, command: &str) -> Command {
    let mut shell = Command::new("bash");
    shell
        .arg("-c")
        .arg(format!(". '{}'; {command}", env_script.display()));
    shell
}

pub(super) fn run_halcmd(env_script: &Path, args: &str) -> Result<String, Error> {
    let output = shell(env_script, &format!("halcmd {args}"))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(Error::io("run halcmd"))?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Whether `linuxcncrsh` on `port` answers a `hello`: it accepts connections (the kernel does that for a listening
/// socket) before it serves them, and a client that connects in between waits for its first reply for a long time.
fn answers_hello(port: u16) -> bool {
    let Ok(stream) = TcpStream::connect((Ipv4Addr::LOCALHOST, port)) else {
        return false;
    };
    drop(stream.set_read_timeout(Some(Duration::from_secs(2))));
    let Ok(mut writer) = stream.try_clone() else {
        return false;
    };
    if writer
        .write_all(b"hello EMC machsim-probe 1.0\r\n")
        .is_err()
    {
        return false;
    }
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).is_ok() && reply.starts_with("HELLO ACK")
}

/// Waits until `linuxcncrsh` has answered a `hello` (so the announced port is served), or LinuxCNC exits or the
/// deadline passes.
pub(super) fn wait_for_port(linuxcnc: &mut Child, port: u16, workdir: &Path) -> Result<(), Error> {
    let end = Instant::now() + READY_TIMEOUT;
    while Instant::now() < end {
        if let Some(status) = linuxcnc
            .try_wait()
            .map_err(Error::io("wait for LinuxCNC"))?
        {
            return Err(Error::LinuxCnc(format!(
                "exited early ({status}): {}",
                log_tail(workdir)
            )));
        }
        if answers_hello(port) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(Error::LinuxCnc(format!(
        "`linuxcncrsh` did not answer a hello within 30 s: {}",
        log_tail(workdir)
    )))
}

/// The last lines LinuxCNC printed, on one line.
pub(super) fn log_tail(workdir: &Path) -> String {
    let mut text = String::new();
    if let Ok(mut file) = File::open(workdir.join("linuxcnc.log")) {
        drop(file.read_to_string(&mut text));
    }
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(3)..].join(" | ")
}

pub(super) fn signal(child: &Child, signal: Signal) {
    if let Some(pid) = i32::try_from(child.id()).ok().and_then(Pid::from_raw) {
        let _ = kill_process(pid, signal);
    }
}

/// Asks the `linuxcnc` script to shut down (it stops its helpers), kills the whole group if it takes too long.
pub(super) fn stop_group(linuxcnc: &mut Child, env_script: &Path, workdir: &Path) {
    signal(linuxcnc, Signal::TERM);
    let end = Instant::now() + STOP_TIMEOUT;
    while Instant::now() < end {
        if matches!(linuxcnc.try_wait(), Ok(Some(_))) {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    if let Some(pid) = i32::try_from(linuxcnc.id()).ok().and_then(Pid::from_raw) {
        let _ = kill_process_group(pid, Signal::KILL);
    }
    drop(linuxcnc.kill());
    drop(linuxcnc.wait());
    // The real-time helper daemonises out of the group; `realtime stop` ends it the same way.
    drop(
        shell(env_script, "rtapi_app exit")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status(),
    );
    // `linuxcncsvr` runs in a session of its own and survives the script's TERM; every helper of the run has this
    // run's directory in its command line (`-ini <workdir>/machsim-3axis.ini`).
    for signal in ["-TERM", "-KILL"] {
        drop(
            Command::new("pkill")
                .args([signal, "-f"])
                .arg(workdir)
                .status(),
        );
        thread::sleep(Duration::from_millis(300));
    }
    let end = Instant::now() + STOP_TIMEOUT;
    while Instant::now() < end && helper_running() {
        thread::sleep(Duration::from_millis(100));
    }
    drop(
        Command::new("ipcrm")
            .args(["-M", SAMPLER_SHM_KEY])
            .stderr(Stdio::null())
            .status(),
    );
}

/// Whether a `rtapi_app` of this user is still alive (`pgrep -x`).
fn helper_running() -> bool {
    Command::new("pgrep")
        .args([
            "-u",
            &std::env::var("USER").unwrap_or_default(),
            "-x",
            "rtapi_app",
        ])
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
