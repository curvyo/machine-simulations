//! The tester's edge tests of spec 2vw2 part A, written after the diff was read (white box on the edges it names): a
//! non-loopback address with a real port, a sender that connects while the firmware starts, a line longer than a
//! firmware buffer, a soft reset from the sender, FluidNC with a setter, and a pty sender beside a TCP one.

use std::time::{Duration, Instant};

use serde_json::json;

use super::tester_2vw2_support::{Pty, Tx, free_port, hobby_args, run_server, start};

/// `0.0.0.0:<port>` and `[::]:<port>` need `--open-to-network` just as `:0` does: a real port changes nothing.
#[test]
fn e02_wildcard_addresses_with_a_real_port_are_refused_without_the_switch() {
    let port = free_port();
    for address in [format!("0.0.0.0:{port}"), format!("[::]:{port}")] {
        let run = run_server(
            &format!("a2vw2-e02-{}", address.len()),
            &[
                "--live",
                "--machine",
                "hobby-router",
                "--tools",
                "hobby-tools",
                "--tcp",
                &address,
            ],
        );
        assert_eq!(
            run.status.code(),
            Some(2),
            "{address}: stderr {:?}",
            run.stderr
        );
        assert!(
            run.stderr
                .contains(&format!("{address} is not a loopback address")),
            "{address}: stderr {:?}",
            run.stderr
        );
    }
}

/// A sender that connects while the firmware is still starting gets nothing from it before it answers: the first reply
/// to `$I` is the firmware's `[VER:` and `ok`, never an error or silence from a firmware that is not there yet.
#[test]
fn e03_a_sender_that_connects_while_the_firmware_starts_gets_its_first_reply_from_the_firmware() {
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let _srv = start(
        "a2vw2-e03",
        &[
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--tcp",
            &addr,
        ],
    );
    let end = Instant::now() + Duration::from_secs(30);
    let mut tx = loop {
        if let Some(tx) = Tx::try_connect(&addr) {
            break tx;
        }
        assert!(
            Instant::now() < end,
            "nothing listens on {addr} within 30 s"
        );
        std::thread::sleep(Duration::from_millis(1));
    };
    tx.send("$I");
    let answer = tx.reply();
    assert!(answer[0].starts_with("[VER:"), "first reply {answer:?}");
    assert_eq!(answer.last().unwrap(), "ok", "answer {answer:?}");
}

/// A line longer than a firmware buffer: the firmware answers it (here `ok`, the stand-in drops comments), the log keeps
/// the line whole and the server goes on answering.
#[test]
fn e06_a_line_longer_than_the_buffer_is_logged_whole_and_the_run_goes_on() {
    let srv = start("a2vw2-e06", &hobby_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    let long = format!("G21 ({})", "x".repeat(600));
    tx.send(&long);
    let answer = tx.reply();
    let last = answer.last().unwrap();
    assert!(
        last == "ok" || last.starts_with("error:"),
        "answer {answer:?}"
    );
    let logged = client.until(Duration::from_secs(5), |v| {
        v["t"] == "SenderLine" && v["text"] == long.as_str()
    });
    assert_eq!(
        logged.last().unwrap()["text"],
        long.as_str(),
        "the long line was not logged whole"
    );
    tx.send("$I");
    assert!(
        tx.reply()[0].starts_with("[VER:"),
        "the server stopped answering after the long line"
    );
    assert!(
        !client
            .collect(Duration::from_secs(1))
            .iter()
            .any(|v| v["t"] == "LiveState" && v["state"] == "ended"),
        "the run ended after a long line"
    );
}

/// A soft reset (0x18) from the sender is a logged realtime entry `0x18`; it does not end the run or the server.
#[test]
fn e07_a_soft_reset_from_the_sender_is_logged_and_does_not_end_the_run() {
    let srv = start("a2vw2-e07", &hobby_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.send("G21");
    assert_eq!(tx.reply(), ["ok"]);
    tx.bytes(&[0x18]);
    let logged = client.find(Duration::from_secs(5), |v| {
        v["t"] == "SenderLine" && v["text"] == "0x18"
    });
    let entry = logged.expect("no SenderLine 0x18");
    assert_eq!(
        entry["n"], 2,
        "the reset is the second line of the power-on"
    );
    assert!(
        !client
            .collect(Duration::from_secs(2))
            .iter()
            .any(|v| v["t"] == "LiveState" && v["state"] == "ended"),
        "a soft reset from the sender ended the run"
    );
    tx.send("$I");
    // Like the firmware, the stand-in prints the welcome line after a soft reset (spec kthx part B), before the answer.
    assert!(
        tx.reply().iter().any(|line| line.starts_with("[VER:")),
        "no answer after the reset"
    );
    assert!(
        !srv.children().is_empty(),
        "the firmware is gone after a sender's soft reset"
    );
}

/// FluidNC has no setter or plate in sender mode: probe-router is refused with the text of spec 2vw2, before any
/// firmware starts.
#[test]
fn e11_fluidnc_with_a_setter_machine_is_refused_before_a_firmware_starts() {
    let run = run_server(
        "a2vw2-e11",
        &[
            "--live",
            "--sender",
            "--machine",
            "probe-router",
            "--tools",
            "probe-tools",
            "--job",
            "probe-demo",
            "--controller",
            "fluidnc",
            "--speed",
            "0",
        ],
    );
    assert_ne!(run.status.code(), Some(0), "stderr {}", run.stderr);
    assert!(
        run.stderr
            .contains("a machine with a tool setter, a touch plate or limit switches needs --controller grblhal"),
        "stderr {:?}",
        run.stderr
    );
}

/// A pty and a TCP sender on one server: the pty counts as connected from its first byte, a TCP sender is refused while
/// it is connected, and the pty's close is announced.
#[test]
fn e12_pty_and_tcp_share_the_one_sender_seat() {
    let srv = start(
        "a2vw2-e12",
        &[
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--tcp",
            "127.0.0.1:0",
            "--pty",
        ],
    );
    let tcp = srv.tcp_line();
    let pty_path = srv.pty_line();
    let mut client = srv.stream();
    let hello = client.hello();
    assert_eq!(hello["sender"]["tcp"], json!(tcp));
    assert_eq!(hello["sender"]["pty"], json!(pty_path));

    let mut device = Pty::open(&pty_path);
    device.send("$I");
    let answer = device.reply();
    assert!(answer[0].starts_with("[VER:"), "pty answer {answer:?}");
    assert_eq!(answer.last().unwrap(), "ok");
    let connected = client.find(Duration::from_secs(2), |v| {
        v["t"] == "Sender" && v["connected"]["via"] == "pty"
    });
    assert!(
        connected.is_some(),
        "no Sender via pty after the first byte"
    );

    let mut tx = Tx::connect(&tcp);
    tx.send("$I");
    assert_eq!(
        tx.read(Duration::from_secs(5)).as_deref(),
        Some("[MSG:busy: another sender is connected]"),
        "a TCP sender was let in beside the pty"
    );
    drop(tx);

    drop(device);
    let gone = client.find(Duration::from_secs(5), |v| {
        v["t"] == "Sender" && v["connected"].is_null()
    });
    assert!(
        gone.is_some(),
        "no Sender connected:null after the pty closed"
    );
    let mut tx2 = Tx::connect(&tcp);
    tx2.send("$I");
    assert!(
        tx2.reply()[0].starts_with("[VER:"),
        "TCP sender refused after the pty closed"
    );
}
