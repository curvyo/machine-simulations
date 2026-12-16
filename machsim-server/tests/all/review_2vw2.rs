//! Tests of the review and tester findings on spec 2vw2 part A that the first round did not cover: a status byte that is
//! not a line, a sender that cannot switch the controller off, and a setup change the firmware rejects.

use std::time::Duration;

use machsim_core::stream::ClientMessage;

use super::rejection_95sn::rejecting_firmware;
use super::tester_2vw2_support::{Tx, hobby_args, of_type, start, start_with};

/// grblHAL's own status request is the byte 0x80 (ioSender polls with it): it is no `SenderLine`, and polling alone does not
/// turn `setup` into `running`; the UTF-8 of a comment stays in its line.
#[test]
fn r01_the_status_byte_0x80_is_not_logged_and_does_not_start_the_run() {
    let srv = start("a2vw2-r01", &hobby_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    for _ in 0..5 {
        tx.bytes(&[0x80]);
        std::thread::sleep(Duration::from_millis(50));
    }
    let quiet = client.collect(Duration::from_millis(700));
    assert!(
        of_type(&quiet, "SenderLine").is_empty(),
        "0x80 was logged: {quiet:?}"
    );
    assert!(
        !quiet
            .iter()
            .any(|v| v["t"] == "LiveState" && v["state"] == "running"),
        "polling made the run `running`: {quiet:?}"
    );
    tx.bytes("G0 X1 (caf\u{e9})\n".as_bytes());
    assert_eq!(tx.reply().last().map(String::as_str), Some("ok"));
    let line = client
        .find(Duration::from_secs(5), |v| v["t"] == "SenderLine")
        .expect("no SenderLine for the line");
    assert_eq!(line["text"], "G0 X1 (caf\u{e9})");
    assert_eq!(line["n"], 1);
}

/// The sender source gives its sender motion and holds; power belongs to the app. A Ctrl-F from a sender (what
/// `machsim-ctl run` ends a run with) neither shuts the firmware down nor leaves the server running a dead controller.
#[test]
fn r02_a_ctrl_f_from_the_sender_does_not_switch_the_controller_off() {
    let mut srv = start("a2vw2-r02", &hobby_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.bytes(&[0x06]);
    std::thread::sleep(Duration::from_millis(1500));
    assert!(
        srv.exit_within(Duration::from_millis(1)).is_none(),
        "the server ended"
    );
    assert!(!srv.children().is_empty(), "the firmware is gone");
    tx.send("$I");
    assert!(tx.reply()[0].starts_with("[VER:"), "no answer after Ctrl-F");
}

/// A setup change whose power cycle fails (the firmware rejects a setup line of the new machine) leaves the old setup on
/// and the controller running: the client is told, and can change the job again.
#[test]
fn r03_a_rejected_setup_change_keeps_the_old_setup_and_the_controller_on() {
    let srv = start_with("a2vw2-r03", &hobby_args("127.0.0.1:0"), |dir, _| {
        rejecting_firmware(dir)
    });
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    let first = client.hello();
    assert_eq!(first["live"], "setup");
    client.send(&ClientMessage::Configure {
        machine: Some("db:sienci-altmill-4x8".to_owned()),
        tools: None,
        material: None,
        job: None,
    });
    let answer = client.until(Duration::from_secs(40), |v| {
        v["t"] == "LiveState" || v["t"] == "Error" && v["code"] != "config"
    });
    let error = answer
        .iter()
        .find(|v| v["t"] == "Error")
        .unwrap_or_else(|| panic!("no Error after the rejected change: {answer:?}"));
    assert_eq!(error["code"], "config", "{error}");
    let text = error["text"].as_str().unwrap();
    assert!(text.contains("$122=200.000"), "{text}");
    let state = answer
        .iter()
        .rev()
        .find(|v| v["t"] == "LiveState")
        .unwrap_or_else(|| panic!("no LiveState after the rejected change: {answer:?}"));
    assert_eq!(state["state"], "setup", "{answer:?}");
    // The old setup is back: the fresh `Hello` carries the configuration of the first one, not the rejected machine. The
    // `$I` below runs after a successful `SetJob` and so proves only that the restarted firmware answers; this is what
    // says that the firmware kept after the rejection is the old setup.
    let hello_again = answer
        .iter()
        .find(|v| v["t"] == "Hello")
        .unwrap_or_else(|| panic!("no Hello after the rejected change: {answer:?}"));
    assert_eq!(hello_again["config"], first["config"], "{answer:?}");
    client.send_raw(r#"{"t":"SetJob","job":{"anchor":"front-left"}}"#);
    let again = client.until(Duration::from_secs(40), |v| v["t"] == "LiveState");
    assert!(
        of_type(&again, "Error").is_empty(),
        "the job cannot be changed after the rejected change: {again:?}"
    );
    // The controller is on and answers a sender. This comes after the job change on purpose: a line written by a sender
    // makes the state `running` (spec 2vw2 B, `LiveState`), and `SetJob` is refused while it runs; before, whether the
    // event had reached the log when `SetJob` arrived was a race (the test failed once in the full gate).
    let mut tx = Tx::connect(&addr);
    tx.send("$I");
    assert!(tx.reply()[0].starts_with("[VER:"));
}

/// Criterion 4: neither binary binds a sender socket or opens a pty; both get them from `machsim-firmware-io`.
#[test]
fn r04_neither_binary_binds_a_sender_socket_or_opens_a_pty() {
    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    for krate in ["machsim-ctl", "machsim-server"] {
        rust_files(&super::support::root().join(krate).join("src"), &mut files);
    }
    assert!(files.len() > 10, "only {} files found", files.len());
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for needle in ["TcpListener::bind", "openpt", "openpty", "pty::open"] {
            assert!(
                !text.contains(needle),
                "{} contains {needle}",
                file.display()
            );
        }
    }
}
