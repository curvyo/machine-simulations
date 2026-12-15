//! Black-box acceptance tests of spec 2vw2 part B criteria 25 to 27 (the server side of the start screen's sender Open),
//! written from the spec before the implementation was read. The socket client and the idle server are those of
//! `acceptance_s9ke_b.rs`; a sender is the TCP client of `tester_2vw2_support`.

use std::net::TcpListener;
use std::time::Duration;

use serde_json::json;

use super::acceptance_s9ke_b::{
    Idle, LINES, connect_hello, hello_or_error, open_atc, play_positions, reference_trace, send,
    to_state,
};
use super::tester_2vw2_support::{Tx, of_type};

const WAIT: Duration = Duration::from_secs(30);

/// Criterion 25: `Hello.controllers` has `sender` true for grblhal and fluidnc, false for linuxcnc and g2core.
#[test]
fn c25_controllers_say_which_accept_a_sender() {
    let idle = Idle::start("2v-c25", &[]);
    let hello = idle.stream().hello();
    let controllers = hello["controllers"]
        .as_array()
        .expect("controllers")
        .clone();
    let sender_of = |name: &str| -> bool {
        controllers
            .iter()
            .find(|c| c["name"] == name)
            .unwrap_or_else(|| panic!("no controller {name}: {hello}"))["sender"]
            .as_bool()
            .expect("sender is a bool")
    };
    assert!(sender_of("grblhal"));
    assert!(sender_of("fluidnc"));
    assert!(!sender_of("linuxcnc"));
    assert!(!sender_of("g2core"));
}

/// Criterion 26: `Open` of probe-router on grblhal with a TCP sender on a free loopback port: Hello has run.sender as
/// given, run.program and run.recording null, `sender.tcp` the bound address; `LiveState setup` follows without Start; a
/// sender that connects gets the firmware's reply to `$I`.
#[test]
fn c26_sender_open_binds_the_port_and_runs_setup_without_start() {
    let idle = Idle::start("2v-c26", &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    let sender = json!({"tcp": "127.0.0.1:0", "pty": false});
    send(
        &mut s,
        &json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "sender": sender, "job": "probe-demo"}),
    );
    let hello = s
        .find(WAIT, |v| v["t"] == "Hello")
        .expect("no Hello after sender Open");
    assert_eq!(hello["source"], "live", "{hello}");
    assert_eq!(
        hello["run"]["sender"]["tcp"], sender["tcp"],
        "run.sender is not as given: {hello}"
    );
    assert!(hello["run"]["program"].is_null(), "{hello}");
    assert!(hello["run"]["recording"].is_null(), "{hello}");
    let bound = hello["sender"]["tcp"]
        .as_str()
        .expect("sender.tcp")
        .to_owned();
    assert!(bound.starts_with("127.0.0.1:"), "{bound}");
    assert_ne!(bound, "127.0.0.1:0", "the port was not bound");
    let state = s
        .find(WAIT, |v| v["t"] == "LiveState")
        .expect("no LiveState after the sender Open");
    assert_eq!(state["state"], "setup", "{state}");

    let mut tx = Tx::connect(&bound);
    tx.send("$I");
    let reply = tx.reply();
    assert!(
        reply.iter().any(|line| line.starts_with("[VER:")),
        "the sender got no firmware version: {reply:?}"
    );
}

/// Criterion 27: each of the refused sender Opens answers one `Error open` naming the field, and the run before is
/// unchanged (criterion 19 of s9ke).
#[test]
fn c27_refused_sender_opens_change_nothing() {
    let reference = reference_trace("2v-r27", 40);

    // A port that is taken for the whole test.
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let taken_port = taken.local_addr().unwrap().port();
    let loopback = json!({"tcp": "127.0.0.1:0", "pty": false});

    let refused: Vec<(&str, serde_json::Value, &[&str])> = vec![
        (
            "sender with a program",
            json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "program": "plate-at-job.nc", "sender": loopback}),
            &["sender", "program"],
        ),
        (
            "sender with a recording",
            json!({"t": "Open", "machine": "atc-router", "recording": LINES, "sender": loopback}),
            &["sender", "recording"],
        ),
        (
            "sender with linuxcnc",
            json!({"t": "Open", "machine": "probe-router", "controller": "linuxcnc", "sender": loopback}),
            &["sender", "controller"],
        ),
        (
            "sender with g2core",
            json!({"t": "Open", "machine": "probe-router", "controller": "g2core", "sender": loopback}),
            &["sender", "controller"],
        ),
        (
            "sender without controller",
            json!({"t": "Open", "machine": "probe-router", "sender": loopback}),
            &["controller"],
        ),
        (
            "non-loopback address without open_to_network",
            json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "sender": {"tcp": "0.0.0.0:0", "pty": false}}),
            &["sender", "tcp", "loopback", "network"],
        ),
        (
            "address that does not parse",
            json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "sender": {"tcp": "nonsense", "pty": false}}),
            &["sender", "tcp"],
        ),
        (
            "taken port",
            json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "sender": {"tcp": format!("127.0.0.1:{taken_port}"), "pty": false}}),
            &["tcp", "port"],
        ),
    ];

    for (index, (label, bad, fields)) in refused.into_iter().enumerate() {
        let idle = Idle::start(&format!("2v-c27-{index}"), &[]);
        let mut s = idle.stream();
        connect_hello(&mut s);
        send(&mut s, &open_atc());
        to_state(&mut s);

        send(&mut s, &bad);
        let answer = hello_or_error(&mut s);
        assert_eq!(answer["t"], "Error", "{label}: {bad} answered {answer}");
        assert_eq!(answer["code"], "open", "{label}: {answer}");
        let text = answer["text"].as_str().unwrap_or_default().to_lowercase();
        assert!(
            fields.iter().any(|f| text.contains(f)),
            "{label}: the Error text names none of {fields:?}: {answer}"
        );
        assert!(
            of_type(&s.collect(Duration::from_secs(1)), "Hello").is_empty(),
            "{label}: a Hello followed the refused Open"
        );
        assert!(
            idle.children().is_empty(),
            "{label}: a firmware process was started for a refused Open"
        );
        let positions = play_positions(&mut s, 40);
        assert_eq!(
            positions, reference.positions,
            "{label}: the run before changed"
        );
    }
    drop(taken);
}

/// Criterion 27 (with the sender reply of criterion 26): a refused sender Open leaves a working recorded run: the
/// messages after the refusal are only the run's own.
#[test]
fn c27_a_refused_sender_open_sends_no_hello_and_no_firmware_message() {
    let idle = Idle::start("2v-c27b", &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    send(
        &mut s,
        &json!({"t": "Open", "machine": "probe-router", "controller": "linuxcnc", "sender": {"tcp": "127.0.0.1:0", "pty": false}}),
    );
    let messages = s.collect(Duration::from_secs(2));
    assert_eq!(of_type(&messages, "Error").len(), 1, "{messages:?}");
    assert!(of_type(&messages, "Hello").is_empty(), "{messages:?}");
    assert!(of_type(&messages, "LiveState").is_empty(), "{messages:?}");
}
