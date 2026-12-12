//! Criteria 1 to 4, 7, 8 and 11 against the stand-in; 13 to 17 with the pty in `pty.rs`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use machsim_firmware_io::{Error, Simulator, StopOutcome, locate};

use crate::support::{
    Sender, config, final_position, near, root, scratch, stand_in, start_stand_in, steps,
};

const STOP: Duration = Duration::from_secs(5);

#[test]
fn c01_a_client_gets_the_version_reply_and_ok() {
    let (simulator, _) = start_stand_in("c01");
    let address = simulator.listen_tcp(0).unwrap();
    assert!(address.ip().is_loopback());
    let mut sender = Sender::connect(address);
    let reply = sender.line("$I");
    assert!(reply[0].starts_with("[VER:"), "{reply:?}");
    assert_eq!(reply.last().unwrap(), "ok\r\n");
}

#[test]
fn c02_the_status_line_comes_through_unchanged() {
    let (simulator, _) = start_stand_in("c02");
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    sender.raw(b"?");
    // Byte for byte what the stand-in prints; no rewriting, no added line.
    assert_eq!(
        sender.read_line(),
        "<Idle|MPos:0.000,0.000,0.000|Bf:100,1023|FS:0,0>\r\n"
    );
    assert_eq!(sender.line("G0 X1").len(), 1, "only `ok`");
}

#[test]
fn c03_c04_the_spike_program_runs_to_the_recorded_position_and_the_file_adds_up() {
    let (mut simulator, events) = start_stand_in("c03");
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    let program = std::fs::read_to_string(root().join("tests/fixtures/grblhal-3axis.nc")).unwrap();
    sender.program(&program);
    let status = sender.status();
    assert!(
        status.starts_with("<Idle|MPos:0.000,0.000,5.000|"),
        "{status}"
    );

    sender.raw(&[0x06]);
    let end = std::time::Instant::now() + STOP;
    while simulator.exited().unwrap().is_none() {
        assert!(std::time::Instant::now() < end, "did not stop on Ctrl-F");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(simulator.shutdown_requested());
    let text = std::fs::read_to_string(events).unwrap();
    assert!(text.ends_with('\n'), "ends with a full line");
    near(&final_position(&text), [0.0, 0.0, 5.0]);
    assert!(steps(&text) > 1000);
}

#[test]
fn c04_stop_sends_ctrl_f_and_the_file_is_complete() {
    let (mut simulator, events) = start_stand_in("c04");
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    sender.program("G0 X2\nG0 Y1");
    assert_eq!(simulator.stop(STOP).unwrap(), StopOutcome::Clean);
    let text = std::fs::read_to_string(events).unwrap();
    assert!(text.ends_with('\n'));
    near(&final_position(&text), [2.0, 1.0, 0.0]);
}

#[test]
fn c07_a_missing_binary_names_the_build_script() {
    let missing = scratch("c07a").join("nope");
    let error = locate(Some(&missing)).unwrap_err();
    assert!(matches!(error, Error::FirmwareMissing(_)));
    let message = error.to_string();
    assert!(message.contains("scripts/build_grblhal.sh"), "{message}");
    assert!(!message.contains('\n'));
    assert!(matches!(
        Simulator::start(&config(missing, &scratch("c07a").join("e.txt"))),
        Err(Error::FirmwareMissing(_))
    ));
}

#[test]
fn c07_a_process_that_exits_early_is_reported_with_its_status() {
    let error = Simulator::start(&config(
        PathBuf::from("/bin/false"),
        &scratch("c07b").join("e.txt"),
    ))
    .err()
    .unwrap();
    assert!(matches!(error, Error::ExitedEarly(_)), "{error}");
    assert!(error.to_string().contains("exited early"));
}

#[test]
fn c07_a_taken_port_is_reported_and_names_the_port() {
    let (simulator, _) = start_stand_in("c07c");
    let taken = simulator.listen_tcp(0).unwrap().port();
    let error = simulator.listen_tcp(taken).unwrap_err();
    assert!(matches!(error, Error::PortTaken(p) if p == taken));
    assert!(error.to_string().contains(&taken.to_string()));
}

#[test]
fn c07_a_rejected_setup_line_is_reported() {
    // The stand-in answers every `$` line with ok; a script that answers `error:3` stands in for a bad setting.
    let dir = scratch("c07d");
    let script = dir.join("rejects.py");
    std::fs::write(
        &script,
        "#!/usr/bin/env python3\nimport socket,sys\nport=int(sys.argv[sys.argv.index('-p')+1])\n\
s=socket.socket();s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1);s.bind(('127.0.0.1',port));s.listen(1)\n\
c,_=s.accept();c.recv(100);c.sendall(b'ok\\r\\n');c.recv(100);c.sendall(b'error:3\\r\\n');c.recv(100)\n",
    )
    .unwrap();
    std::process::Command::new("chmod")
        .arg("+x")
        .arg(&script)
        .status()
        .unwrap();
    let error = Simulator::start(&config(script, &dir.join("e.txt")))
        .err()
        .unwrap();
    assert!(matches!(error, Error::SetupRejected { .. }), "{error}");
}

#[test]
fn c08_a_client_that_leaves_without_ctrl_f_does_not_stop_the_simulator() {
    let (mut simulator, _) = start_stand_in("c08");
    let address = simulator.listen_tcp(0).unwrap();
    let mut first = Sender::connect(address);
    first.program("G0 X1");
    drop(first);
    std::thread::sleep(Duration::from_millis(300));
    assert!(simulator.exited().unwrap().is_none());
    let mut second = Sender::connect(address);
    assert!(second.status().starts_with("<Idle|MPos:1.000,"));
    assert!(simulator.senders_done() >= 1);
}

#[test]
fn c11_the_gate_needs_no_firmware() {
    // The stand-in is a script in the repository; nothing under firmware/ is read.
    assert!(stand_in().is_file());
}

/// Walks the error chain the way a binary prints it (`{error:#}`).
fn printed(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut next = error.source();
    while let Some(cause) = next {
        text = format!("{text}: {cause}");
        next = cause.source();
    }
    text
}

#[test]
fn issue22_locate_returns_an_absolute_path_whatever_the_working_directory() {
    let dir = scratch("i22a");
    std::fs::write(dir.join("fw"), "").unwrap();
    std::env::set_current_dir(&dir).unwrap();
    let relative = locate(Some(Path::new("fw"))).unwrap();
    assert!(relative.is_absolute(), "{}", relative.display());
    assert!(relative.is_file());
    // The built simulator (only where scripts/build_grblhal.sh ran; not in CI) is found from a
    // directory that is not the repository root.
    if let Ok(built) = locate(None) {
        assert!(built.is_absolute(), "{}", built.display());
        assert!(built.is_file());
    }
}

#[test]
fn issue22_a_failed_start_names_its_cause_once() {
    let dir = scratch("i22b");
    let not_executable = dir.join("fw");
    std::fs::write(&not_executable, "").unwrap();
    let error = Simulator::start(&config(not_executable, &dir.join("e.txt")))
        .err()
        .unwrap();
    let text = printed(&error);
    assert!(text.starts_with("start firmware"), "{text}");
    assert_eq!(text.matches("Permission denied").count(), 1, "{text}");
}
