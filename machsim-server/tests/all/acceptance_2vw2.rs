//! Acceptance tests of spec 2vw2 part A (the sender source of `machsim-server`), criteria 1 to 7, 9 to 11, 13 to 16, 18 and
//! 19, written from the specification before the implementation was read. Black box: the binary with its flags, TCP and pty
//! senders, and the JSON stream as a client reads it. The firmware is the grblHAL stand-in (spec yq50), strict about the
//! feed. Criteria 8, 12 and 17 need a built firmware (nightly); criteria 20 to 24 are the app's.

use std::net::TcpListener;
use std::time::{Duration, Instant};

use machsim_core::stream::{ClientMessage, decode_client, decode_server, encode_server};
use serde_json::{Value, json};

use super::support::stand_in;
use super::tester_2vw2_support::{
    Stream, Tx, firmware_processes, first_raw_line, free_port, hobby_args, of_type, probe_args,
    run_server, start, start_with, two_second_changer,
};

/// The sender port of the Hello, as the strip shows it.
fn hello_sender_tcp(hello: &Value) -> String {
    hello["sender"]["tcp"].as_str().unwrap().to_owned()
}

/// Waits until the stream reports the sender connected through TCP from `peer`.
fn wait_connected_tcp(client: &mut Stream, peer: &str, wait: Duration) -> Value {
    client
        .find(wait, |v| {
            v["t"] == "Sender" && v["connected"]["via"] == "tcp" && v["connected"]["peer"] == peer
        })
        .unwrap_or_else(|| panic!("no Sender connected from {peer} within {wait:?}"))
}

/// Waits for a `LiveState` of `state` (the lowercase name of the stream).
fn wait_live(client: &mut Stream, state: &str, wait: Duration) {
    assert!(
        client
            .find(wait, |v| v["t"] == "LiveState" && v["state"] == state)
            .is_some(),
        "no LiveState {state} within {wait:?}"
    );
}

/// Polls `?` until the status starts with `prefix`; returns it.
fn status_until(tx: &mut Tx, prefix: &str, wait: Duration) -> String {
    let end = Instant::now() + wait;
    loop {
        let status = tx.status();
        if status.starts_with(prefix) {
            return status;
        }
        assert!(
            Instant::now() < end,
            "status {status:?} never starts with {prefix:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

// ---- criterion 1

#[test]
fn c01_live_without_gcode_is_the_sender_source() {
    let srv = start(
        "a2vw2-c01",
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let tcp = srv.tcp_line();
    assert!(tcp.starts_with("127.0.0.1:"), "address {tcp}");
    assert!(
        !srv.children().is_empty(),
        "the firmware runs before any client connected"
    );
    let mut client = srv.stream();
    let hello = client.hello();
    assert_eq!(hello["source"], "live");
    assert!(hello["program"].is_null(), "program {}", hello["program"]);
    assert_eq!(hello["live"], "setup");
    assert_eq!(
        hello["sender"],
        json!({"tcp": tcp, "pty": null, "network": false, "connected": null})
    );
    let controls: Vec<String> = hello["controls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_lowercase())
        .collect();
    assert_eq!(controls, ["start", "stop", "mount"]);
}

// ---- criterion 2

#[test]
fn c02_fixed_port_is_bound_on_loopback() {
    let port = free_port();
    let srv = start(
        "a2vw2-c02a",
        &[
            "--sender",
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--tcp",
            &port.to_string(),
        ],
    );
    assert_eq!(srv.tcp_line(), format!("127.0.0.1:{port}"));
    let mut tx = Tx::connect(&format!("127.0.0.1:{port}"));
    tx.send("$I");
    let answer = tx.reply();
    assert!(answer[0].starts_with("[VER:"), "answer {answer:?}");
    assert_eq!(answer.last().unwrap(), "ok");
}

#[test]
fn c02_tcp_with_address_zero_picks_a_free_loopback_port() {
    let srv = start(
        "a2vw2-c02b",
        &[
            "--sender",
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--tcp",
            "127.0.0.1:0",
        ],
    );
    let tcp = srv.tcp_line();
    let port: u16 = tcp.strip_prefix("127.0.0.1:").unwrap().parse().unwrap();
    assert!(port > 0, "port {tcp}");
}

#[test]
fn c02_pty_alone_prints_only_the_pty_line() {
    let srv = start(
        "a2vw2-c02c",
        &[
            "--pty",
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
        ],
    );
    let pty = srv.pty_line();
    assert!(pty.starts_with("/dev/pts/"), "pty {pty}");
    assert!(
        srv.line(Duration::from_millis(500)).is_none(),
        "a second line on standard output"
    );
    let mut client = srv.stream();
    let hello = client.hello();
    assert!(
        hello["sender"]["tcp"].is_null(),
        "tcp {}",
        hello["sender"]["tcp"]
    );
    assert_eq!(hello["sender"]["pty"], pty);
}

#[test]
fn c02_tcp_zero_with_pty_prints_tcp_first_then_pty() {
    let srv = start(
        "a2vw2-c02d",
        &[
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--tcp",
            "0",
            "--pty",
        ],
    );
    let tcp = srv.tcp_line();
    assert!(
        tcp.starts_with("127.0.0.1:") && !tcp.ends_with(":0"),
        "tcp {tcp}"
    );
    assert!(srv.pty_line().starts_with("/dev/pts/"));
}

#[test]
fn c02_usage_conflicts_exit_2_with_one_line_naming_the_flag() {
    let gcode = super::support::fixture("grblhal-3axis.nc")
        .display()
        .to_string();
    let events = super::support::fixture("3axis-lines.events.txt.gz")
        .display()
        .to_string();
    let cases: [(Vec<&str>, &str); 4] = [
        (vec!["--sender", "--gcode", &gcode], "--gcode"),
        (vec!["--sender", "--events", &events], "--events"),
        (vec!["--tcp", "0", "--gcode", &gcode], "--gcode"),
        (
            vec![
                "--machine",
                "hobby-router",
                "--tools",
                "hobby-tools",
                "--tcp",
                "nonsense",
            ],
            "--tcp",
        ),
    ];
    for (index, (args, flag)) in cases.iter().enumerate() {
        let mut full = vec!["--live"];
        full.extend(args.iter().copied());
        let run = run_server(&format!("a2vw2-c02u{index}"), &full);
        assert_eq!(run.status.code(), Some(2), "{args:?}: {}", run.stderr);
        assert_eq!(
            run.stderr.trim().lines().count(),
            1,
            "{args:?}: {:?}",
            run.stderr
        );
        assert!(
            run.stderr.contains(flag),
            "{args:?} names no {flag}: {:?}",
            run.stderr
        );
    }
}

#[test]
fn c02_taken_port_exits_1_and_starts_no_firmware() {
    let holder = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = holder.local_addr().unwrap().port();
    let run = run_server(
        "a2vw2-c02t",
        &[
            "--live",
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--tcp",
            &port.to_string(),
        ],
    );
    assert_eq!(run.status.code(), Some(1), "stderr {}", run.stderr);
    assert!(
        run.stderr
            .contains(&format!("the sender port 127.0.0.1:{port} is taken")),
        "stderr {:?}",
        run.stderr
    );
    assert_eq!(
        firmware_processes(),
        "",
        "a firmware runs after a refused port"
    );
    drop(holder);
}

// ---- criterion 3

#[test]
fn c03_non_loopback_tcp_is_refused_without_the_switch() {
    let run = run_server(
        "a2vw2-c03a",
        &[
            "--live",
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--tcp",
            "0.0.0.0:0",
        ],
    );
    assert_eq!(run.status.code(), Some(2), "stderr {}", run.stderr);
    assert!(
        run.stderr.contains(
            "--tcp 0.0.0.0:0 is not a loopback address; add --open-to-network to let other computers connect"
        ),
        "stderr {:?}",
        run.stderr
    );
    let run = run_server(
        "a2vw2-c03b",
        &[
            "--live",
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--tcp",
            "[::]:0",
        ],
    );
    assert_eq!(run.status.code(), Some(2), "stderr {}", run.stderr);
    assert!(
        run.stderr.contains("[::]:0 is not a loopback address"),
        "stderr {:?}",
        run.stderr
    );
}

#[test]
fn c03_non_loopback_tcp_with_the_switch_binds_and_warns_once() {
    let srv = start(
        "a2vw2-c03c",
        &[
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--tcp",
            "0.0.0.0:0",
            "--open-to-network",
        ],
    );
    let tcp = srv.tcp_line();
    assert!(
        tcp.starts_with("0.0.0.0:") && !tcp.ends_with(":0"),
        "tcp {tcp}"
    );
    let mut client = srv.stream();
    let hello = client.hello();
    assert_eq!(hello["sender"]["network"], true);
    let warning = "is open to the network: anyone who can reach this computer can move the simulated machine. GRBL's protocol has no password.";
    let stderr = srv.stderr();
    assert_eq!(stderr.matches(warning).count(), 1, "stderr {stderr:?}");
}

#[test]
fn c03_loopback_ipv6_and_localhost_need_no_switch() {
    for (name, address) in [("a2vw2-c03d", "[::1]:0"), ("a2vw2-c03e", "localhost:0")] {
        let srv = start(
            name,
            &[
                "--machine",
                "hobby-router",
                "--tools",
                "hobby-tools",
                "--tcp",
                address,
            ],
        );
        let mut client = srv.stream();
        let hello = client.hello();
        assert_eq!(hello["sender"]["network"], false, "{address}");
        assert!(
            srv.stderr().is_empty(),
            "{address} warned: {:?}",
            srv.stderr()
        );
    }
}

// ---- criterion 4

#[test]
fn c04_no_sender_socket_or_pty_is_opened_in_the_binaries() {
    fn walk(dir: &std::path::Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                for word in ["TcpListener::bind", "openpt", "grantpt", "posix_openpt"] {
                    if text.contains(word) {
                        found.push(format!("{} contains {word}", path.display()));
                    }
                }
            }
        }
    }
    let mut found = Vec::new();
    for crate_dir in ["machsim-ctl/src", "machsim-server/src"] {
        walk(&super::support::root().join(crate_dir), &mut found);
    }
    assert!(
        found.is_empty(),
        "sender sockets or ptys opened outside machsim-firmware-io: {found:?}"
    );
}

// ---- criterion 5

#[test]
fn c05_the_server_port_speaks_the_grbl_protocol_and_refuses_a_second_sender() {
    let srv = start(
        "a2vw2-c05",
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let tcp = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut first = Tx::connect(&tcp);
    first.send("$I");
    let answer = first.reply();
    assert!(answer[0].starts_with("[VER:"), "$I answer {answer:?}");
    assert_eq!(answer.last().unwrap(), "ok");
    let status = first.status();
    assert!(
        status.starts_with('<') && status.ends_with('>'),
        "status {status:?}"
    );
    let mut second = Tx::connect(&tcp);
    second.send("$I");
    assert_eq!(
        second.read(Duration::from_secs(5)).as_deref(),
        Some("[MSG:busy: another sender is connected]")
    );
    // the first sender is not disturbed by the refused second one
    let again = first.status();
    assert!(again.starts_with('<'), "status {again:?}");
}

// ---- criterion 6

#[test]
fn c06_tcp_sender_connection_is_announced_within_200_ms_and_replayed_to_late_clients() {
    let srv = start(
        "a2vw2-c06",
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let tcp = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let tx = Tx::connect(&tcp);
    let peer = tx.local.clone();
    wait_connected_tcp(&mut client, &peer, Duration::from_millis(200));
    drop(tx);
    let closed = client.find(Duration::from_secs(5), |v| {
        v["t"] == "Sender" && v["connected"].is_null()
    });
    assert!(
        closed.is_some(),
        "no Sender connected:null after the sender closed"
    );
    let tx2 = Tx::connect(&tcp);
    let peer2 = tx2.local.clone();
    wait_connected_tcp(&mut client, &peer2, Duration::from_secs(5));
    drop(client);
    let mut late = srv.stream();
    let hello = late.hello();
    assert_eq!(hello["sender"]["connected"]["via"], "tcp");
    assert_eq!(hello["sender"]["connected"]["peer"], peer2);
    drop(tx2);
}

// ---- criterion 7

#[test]
fn c07_the_log_numbers_each_line_and_reports_only_the_answers_that_are_not_ok() {
    let srv = start(
        "a2vw2-c07",
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let tcp = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&tcp);
    tx.send("G21");
    assert_eq!(tx.reply(), ["ok"]);
    tx.send("$$");
    let settings = tx.reply();
    assert_eq!(settings.last().unwrap(), "ok", "$$ answer {settings:?}");
    assert!(tx.status().starts_with('<'));
    tx.send("G0 X10");
    assert_eq!(tx.reply(), ["ok"]);
    tx.bytes(b"~");
    tx.send("G1 X5");
    let answer = tx.reply();
    assert_eq!(
        answer.last().unwrap(),
        "error:22",
        "G1 without feed answered {answer:?}"
    );

    let messages = client.until(Duration::from_secs(10), |v| {
        v["t"] == "SenderAnswer" && v["n"] == 5
    });
    let lines: Vec<(u64, String)> = of_type(&messages, "SenderLine")
        .iter()
        .map(|v| {
            (
                v["n"].as_u64().unwrap(),
                v["text"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        lines,
        [
            (1, "G21".to_owned()),
            (2, "$$".to_owned()),
            (3, "G0 X10".to_owned()),
            (4, "~".to_owned()),
            (5, "G1 X5".to_owned()),
        ]
    );
    let answers = of_type(&messages, "SenderAnswer");
    assert_eq!(answers.len(), 1, "answers {answers:?}");
    assert_eq!(answers[0]["n"], 5);
    assert_eq!(answers[0]["answer"], "error:22");

    // after a reconnect the next line is 6
    drop(tx);
    let mut tx2 = Tx::connect(&tcp);
    tx2.send("G21");
    assert_eq!(tx2.reply(), ["ok"]);
    let six = client.find(Duration::from_secs(5), |v| {
        v["t"] == "SenderLine" && v["n"] == 6
    });
    assert_eq!(six.unwrap()["text"], "G21");

    // after a power cycle (Stop, Start) it is 1 again
    client.send(&ClientMessage::Stop);
    wait_live(&mut client, "ended", Duration::from_secs(10));
    client.send(&ClientMessage::Start);
    wait_live(&mut client, "setup", Duration::from_secs(10));
    let mut tx3 = Tx::connect(&tcp);
    tx3.send("G21");
    assert_eq!(tx3.reply(), ["ok"]);
    let one = client.find(Duration::from_secs(5), |v| {
        v["t"] == "SenderLine" && v["n"] == 1
    });
    assert_eq!(one.unwrap()["text"], "G21");
}

// ---- criterion 9

#[test]
fn c09_tool_change_holds_at_the_sender_and_the_stand_in_gets_no_tilde() {
    let tcp = "127.0.0.1:0";
    let srv = start("a2vw2-c09", &probe_args(tcp));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.send("T2 M6");
    assert_eq!(tx.reply(), ["ok"]);
    let msgs = client.until(Duration::from_secs(1), |v| v["t"] == "Hold");
    let hold = msgs.last().cloned().filter(|v| v["t"] == "Hold");
    let hold = hold.unwrap_or_else(|| panic!("no Hold within 1 s after T2 M6: {msgs:?}"));
    let n = msgs
        .iter()
        .find(|v| v["t"] == "SenderLine" && v["text"] == "T2 M6")
        .map(|v| v["n"].clone())
        .expect("no SenderLine for T2 M6 before the Hold");
    assert_eq!(hold["reason"], "tool_change");
    assert_eq!(hold["to"], 2);
    assert_eq!(hold["suggested"], 2);
    assert_eq!(hold["line"], n, "the hold names the SenderLine of T2 M6");
    let was_held = msgs
        .iter()
        .any(|v| v["t"] == "LiveState" && v["state"] == "held")
        || client
            .find(Duration::from_secs(1), |v| {
                v["t"] == "LiveState" && v["state"] == "held"
            })
            .is_some();
    assert!(was_held, "no LiveState held within 1 s");

    // three seconds, no `?` from the sender: the stand-in still holds in Tool, the server sent it no `~`
    let quiet = client.collect(Duration::from_secs(3));
    assert!(
        !quiet
            .iter()
            .any(|v| v["t"] == "LiveState" && v["state"] == "running"),
        "the run went on without the sender's ~"
    );
    assert!(
        tx.status().starts_with("<Tool"),
        "the firmware left Tool without the sender's ~"
    );

    // the sender's ~ ends the hold; Idle follows; the tool change is announced
    tx.bytes(b"~");
    status_until(&mut tx, "<Idle", Duration::from_secs(20));
    let after = client.collect(Duration::from_secs(4));
    // probe-router has `change_time_s = 0`: a change without a wait sends `Tool` and no `ToolChange` (criterion 9).
    assert!(
        !after.iter().any(|v| v["t"] == "ToolChange"),
        "a change time of 0 must not send a ToolChange"
    );
    assert!(
        after.iter().any(|v| v["t"] == "Tool" && v["tool"] == 2),
        "no Tool 2 after the ~"
    );
    assert!(
        after
            .iter()
            .any(|v| v["t"] == "LiveState" && v["state"] == "running"),
        "no LiveState running after the ~"
    );
}

#[test]
fn c09_a_changer_that_takes_time_adds_the_tool_change_message() {
    // `ToolChange` is the wait of a changer with `change_time_s` above 0: this copy of probe-router gives it 2 s.
    let srv = start_with("a2vw2-c09b", &probe_args("127.0.0.1:0"), |_, config| {
        two_second_changer(config);
        stand_in()
    });
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.send("T2 M6");
    assert_eq!(tx.reply(), ["ok"]);
    assert!(client.of("Hold", Duration::from_secs(1)).is_some());
    tx.bytes(b"~");
    status_until(&mut tx, "<Idle", Duration::from_secs(20));
    let after = client.collect(Duration::from_secs(4));
    assert!(
        after.iter().any(|v| v["t"] == "ToolChange" && v["to"] == 2),
        "no ToolChange to 2 after the ~"
    );
    assert!(after.iter().any(|v| v["t"] == "Tool" && v["tool"] == 2));
}

// ---- criterion 10

#[test]
fn c10_mount_chooses_the_tool_during_the_hold_and_continue_is_refused() {
    let srv = start("a2vw2-c10", &probe_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.send("T2 M6");
    assert_eq!(tx.reply(), ["ok"]);
    assert!(
        client.of("Hold", Duration::from_secs(2)).is_some(),
        "no Hold"
    );

    client.send(&ClientMessage::Mount { tool: 7 });
    let error = client
        .of("Error", Duration::from_secs(2))
        .expect("no Error for tool 7");
    assert_eq!(error["code"], "bad_message", "Mount 7 answered {error}");
    assert!(
        !client
            .collect(Duration::from_secs(1))
            .iter()
            .any(|v| v["t"] == "LiveState" && v["state"] == "running"),
        "the hold ended after Mount 7"
    );

    client.send(&ClientMessage::Mount { tool: 1 });
    assert!(
        client.of("Error", Duration::from_secs(1)).is_none(),
        "Mount 1 in the hold was refused"
    );
    assert!(
        tx.status().starts_with("<Tool"),
        "the server sent the firmware a ~"
    );

    client.send(&ClientMessage::Continue { tool: None });
    let refused = client
        .of("Error", Duration::from_secs(2))
        .expect("no Error for Continue");
    assert_eq!(refused["code"], "unsupported");
    assert!(
        refused["text"]
            .as_str()
            .unwrap()
            .contains("cycle start belongs to the sender"),
        "text {}",
        refused["text"]
    );

    tx.bytes(b"~");
    status_until(&mut tx, "<Idle", Duration::from_secs(20));
    let after = client.collect(Duration::from_secs(5));
    assert!(
        after
            .iter()
            .any(|v| v["t"] == "Tool" && v["tool"] == 1 && v["programmed"] == 2),
        "no Tool 1 (programmed 2) after the sender's ~"
    );
    assert!(
        after
            .iter()
            .any(|v| v["t"] == "LiveState" && v["state"] == "running"),
        "the run did not go on after the ~"
    );

    client.send(&ClientMessage::Mount { tool: 1 });
    let not_held = client
        .of("Error", Duration::from_secs(2))
        .expect("no Error for Mount without a hold");
    assert_eq!(not_held["code"], "not_held");
}

// ---- criterion 11

#[test]
fn c11_m0_is_a_program_pause_and_mount_at_it_gives_a_tool_change_without_programmed() {
    let srv = start("a2vw2-c11a", &probe_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.send("M0");
    let msgs = client.until(Duration::from_secs(5), |v| v["t"] == "Hold");
    let hold = msgs.last().cloned().unwrap();
    assert_eq!(hold["t"], "Hold", "no Hold after M0: {msgs:?}");
    assert_eq!(hold["reason"], "program_pause");
    let m0 = msgs
        .iter()
        .find(|v| v["t"] == "SenderLine" && v["text"] == "M0")
        .expect("no SenderLine for M0");
    assert_eq!(hold["line"], m0["n"]);
    tx.bytes(b"~");
    let reply = tx.reply();
    assert_eq!(reply.last().map(String::as_str), Some("ok"), "{reply:?}");
    assert!(
        client
            .find(Duration::from_secs(10), |v| v["t"] == "LiveState"
                && v["state"] == "running")
            .is_some()
    );
    drop(srv);
}

#[test]
fn c11_feed_hold_without_m0_has_no_line() {
    let srv = start("a2vw2-c11b", &probe_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.send("G1 X1 F100");
    assert_eq!(tx.reply(), ["ok"]);
    tx.bytes(b"!");
    let hold_status = status_until(&mut tx, "<Hold", Duration::from_secs(5));
    assert!(hold_status.starts_with("<Hold:0"), "status {hold_status}");
    let msgs = client.until(Duration::from_secs(5), |v| v["t"] == "Hold");
    let hold = msgs.last().cloned().unwrap();
    assert_eq!(hold["t"], "Hold", "no Hold after !: {msgs:?}");
    assert_eq!(hold["reason"], "feed_hold");
    assert!(hold["line"].is_null(), "line {}", hold["line"]);
    tx.bytes(b"~");
    assert!(
        client
            .find(Duration::from_secs(10), |v| v["t"] == "LiveState"
                && v["state"] == "running")
            .is_some()
    );
}

#[test]
fn c11_mount_at_m0_sets_tool_2_on_the_shipped_machine() {
    let srv = start("a2vw2-c11d", &probe_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.send("M0");
    assert!(client.of("Hold", Duration::from_secs(5)).is_some());
    client.send(&ClientMessage::Mount { tool: 2 });
    assert!(
        client.of("Error", Duration::from_secs(1)).is_none(),
        "Mount 2 at M0 refused"
    );
    tx.bytes(b"~");
    let reply = tx.reply();
    assert_eq!(reply.last().map(String::as_str), Some("ok"), "{reply:?}");
    let tool = client
        .find(Duration::from_secs(10), |v| {
            v["t"] == "Tool" && v["tool"] == 2
        })
        .expect("no Tool 2 after the mount at M0");
    drop(tool);
    drop(srv);
}

#[test]
fn c11_mount_at_m0_gives_a_tool_change_to_2_with_programmed_null() {
    // criterion 11 with a changer that takes time (`change_time_s` above 0): `ToolChange` is the wait of a changer that takes time (hzak criterion 36's lead note): the copy gives it 2 s.
    let srv = start_with("a2vw2-c11c", &probe_args("127.0.0.1:0"), |_, config| {
        two_second_changer(config);
        stand_in()
    });
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.send("M0");
    assert!(client.of("Hold", Duration::from_secs(5)).is_some());
    client.send(&ClientMessage::Mount { tool: 2 });
    assert!(
        client.of("Error", Duration::from_secs(1)).is_none(),
        "Mount 2 at M0 refused"
    );
    tx.bytes(b"~");
    let reply = tx.reply();
    assert_eq!(reply.last().map(String::as_str), Some("ok"), "{reply:?}");
    let change = client
        .find(Duration::from_secs(10), |v| {
            v["t"] == "ToolChange" && v["to"] == 2
        })
        .expect("no ToolChange to 2 after the mount at M0");
    assert!(
        change["programmed"].is_null(),
        "programmed {}",
        change["programmed"]
    );
    drop(srv);
}

// ---- criterion 13

#[test]
fn c13_set_job_in_setup_restarts_the_firmware_and_a_new_work_zero_shows_in_dollar_hash() {
    // the baseline: the job as it starts, no SetJob
    let base = start("a2vw2-c13b", &probe_args("127.0.0.1:0"));
    let base_addr = base.tcp_line();
    let mut base_tx = Tx::connect(&base_addr);
    base_tx.send("$#");
    let base_g54 = base_tx
        .reply()
        .into_iter()
        .find(|l| l.starts_with("[G54:"))
        .expect("no G54 in the baseline");
    drop(base_tx);
    drop(base);

    let srv = start("a2vw2-c13", &probe_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    let hello = client.hello();
    assert_eq!(hello["live"], "setup");
    client.send_raw(r#"{"t":"SetJob","job":{"anchor":"front-left"}}"#);
    let new_hello = client
        .of("Hello", Duration::from_secs(5))
        .expect("no Hello after SetJob");
    assert_eq!(hello_sender_tcp(&new_hello), addr, "the address changed");
    wait_live(&mut client, "setup", Duration::from_secs(5));
    let mut tx = Tx::connect(&addr);
    tx.send("$#");
    let g54 = tx
        .reply()
        .into_iter()
        .find(|l| l.starts_with("[G54:"))
        .expect("no G54 after SetJob");
    assert_ne!(g54, base_g54, "G54 did not change with the new work zero");
    tx.send("G21");
    assert_eq!(tx.reply(), ["ok"]);
    wait_live(&mut client, "running", Duration::from_secs(5));
    client.send_raw(r#"{"t":"SetJob","job":{"anchor":"centre"}}"#);
    let refused = client
        .of("Error", Duration::from_secs(2))
        .expect("no Error while running");
    assert_eq!(refused["code"], "running");
    assert!(
        refused["text"].as_str().unwrap().contains("stop the run"),
        "text {}",
        refused["text"]
    );
}

// ---- criterion 14

#[test]
fn c14_stop_ends_the_controller_and_start_powers_on_with_a_fresh_stock() {
    let srv = start("a2vw2-c14", &hobby_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.send("G21");
    assert_eq!(tx.reply(), ["ok"]);
    wait_live(&mut client, "running", Duration::from_secs(5));
    assert!(!srv.children().is_empty(), "no firmware while running");

    client.send(&ClientMessage::Stop);
    wait_live(&mut client, "ended", Duration::from_secs(5));
    let end = Instant::now() + Duration::from_secs(5);
    while !srv.children().is_empty() {
        assert!(
            Instant::now() < end,
            "the firmware is still there 5 s after Stop"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        tx.closed_within(Duration::from_secs(5)),
        "the TCP sender was not closed by Stop"
    );

    let mut late = Tx::connect(&addr);
    assert_eq!(
        late.read(Duration::from_secs(5)).as_deref(),
        Some("[MSG:machsim: the controller is off; press Start in the app]")
    );
    assert!(late.closed_within(Duration::from_secs(2)));

    client.send(&ClientMessage::Start);
    assert!(
        client
            .find(Duration::from_secs(10), |v| v["t"] == "Reset")
            .is_some(),
        "no Reset (fresh stock) after Start"
    );
    wait_live(&mut client, "setup", Duration::from_secs(10));
    let mut again = Tx::connect(&addr);
    again.send("$I");
    assert!(
        again.reply()[0].starts_with("[VER:"),
        "no firmware after Start"
    );

    client.send(&ClientMessage::Start);
    let error = client
        .of("Error", Duration::from_secs(5))
        .expect("no Error for Start while on");
    assert_eq!(error["code"], "running");
    assert!(
        error["text"]
            .as_str()
            .unwrap()
            .contains("the controller is on")
    );
}

// ---- criterion 15

#[test]
fn c15_a_sender_that_leaves_mid_move_leaves_the_firmware_going() {
    let srv = start("a2vw2-c15", &hobby_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.send("G1 X60 F500");
    assert_eq!(tx.reply(), ["ok"]);
    let peer = tx.local.clone();
    wait_connected_tcp(&mut client, &peer, Duration::from_secs(5));
    drop(tx);
    let after = client.collect(Duration::from_secs(4));
    assert!(
        !of_type(&after, "Position").is_empty(),
        "no Position after the sender left"
    );
    assert!(
        after
            .iter()
            .any(|v| v["t"] == "Sender" && v["connected"].is_null()),
        "no Sender connected:null"
    );
    assert!(
        !after
            .iter()
            .any(|v| v["t"] == "LiveState" && v["state"] == "ended"),
        "the run ended with the sender"
    );
    let mut second = Tx::connect(&addr);
    second.send("$I");
    assert!(
        second.reply()[0].starts_with("[VER:"),
        "the second sender got no firmware reply"
    );
    let peer2 = second.local.clone();
    wait_connected_tcp(&mut client, &peer2, Duration::from_secs(5));
}

// ---- criterion 16

#[test]
fn c16_sigterm_shuts_the_firmware_down_and_removes_the_socket() {
    let mut srv = start("a2vw2-c16a", &hobby_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.send("$I");
    assert!(tx.reply()[0].starts_with("[VER:"));
    let socket = srv.socket.clone();
    srv.signal("TERM");
    let status = srv
        .exit_within(Duration::from_secs(6))
        .expect("the server did not exit within 6 s of SIGTERM");
    assert_eq!(status.code(), Some(0), "exit status {status:?}");
    assert!(!socket.exists(), "the socket is still there");
    let end = Instant::now() + Duration::from_secs(6);
    while !firmware_processes().is_empty() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(firmware_processes(), "", "the firmware outlived the server");
}

#[test]
fn c16_sigterm_with_a_stream_client_that_stopped_reading() {
    let mut srv = start("a2vw2-c16c", &hobby_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    // From here on the client never reads again; the sender's lines (one `SenderLine` each) fill the socket until the
    // server's session blocks writing to it.
    let mut tx = Tx::connect(&addr);
    let filler = format!("({})", "x".repeat(200));
    for _ in 0..60 {
        for _ in 0..100 {
            tx.send(&filler);
        }
        for _ in 0..100 {
            assert_eq!(tx.reply(), ["ok"]);
        }
    }
    let socket = srv.socket.clone();
    srv.signal("TERM");
    let status = srv
        .exit_within(Duration::from_secs(6))
        .expect("the server did not exit within 6 s of SIGTERM with a stuck client");
    assert_eq!(status.code(), Some(0), "exit status {status:?}");
    assert!(!socket.exists(), "the socket is still there");
    let end = Instant::now() + Duration::from_secs(6);
    while !firmware_processes().is_empty() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(firmware_processes(), "", "the firmware outlived the server");
    drop(client);
}

#[test]
fn c16_firmware_exit_is_a_server_exit_1() {
    let mut srv = start("a2vw2-c16b", &hobby_args("127.0.0.1:0"));
    let addr = srv.tcp_line();
    let mut client = srv.stream();
    client.hello();
    let mut tx = Tx::connect(&addr);
    tx.send("G0 X1 (die)");
    let status = srv
        .exit_within(Duration::from_secs(10))
        .expect("the server did not exit after the firmware died");
    assert_eq!(status.code(), Some(1));
    assert!(
        srv.stderr().contains("firmware exited early ("),
        "stderr {:?}",
        srv.stderr()
    );
}

// ---- criterion 18

#[test]
fn c18_linuxcnc_and_g2core_are_refused_with_the_text_of_out() {
    let run = run_server(
        "a2vw2-c18a",
        &[
            "--live",
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--controller",
            "linuxcnc",
        ],
    );
    assert_eq!(run.status.code(), Some(2), "stderr {}", run.stderr);
    assert!(
        run.stderr.contains(
            "the sender source works with grblhal and fluidnc; LinuxCNC's linuxcncrsh port: machsim-ctl run --controller linuxcnc"
        ),
        "stderr {:?}",
        run.stderr
    );
    let run = run_server(
        "a2vw2-c18b",
        &[
            "--live",
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--controller",
            "g2core",
            "--sender",
        ],
    );
    assert_eq!(run.status.code(), Some(2), "stderr {}", run.stderr);
    assert!(
        run.stderr
            .contains("g2core runs a G-code file to its end; no sender can connect"),
        "stderr {:?}",
        run.stderr
    );
}

// ---- criterion 19

#[test]
fn c19_the_stream_is_format_10_and_its_new_messages_round_trip() {
    let srv = start("a2vw2-c19", &hobby_args("127.0.0.1:0"));
    let line = first_raw_line(&srv.socket);
    assert!(line.contains("\"format_version\":17"), "Hello {line}");
    let old = line.replacen("\"format_version\":17", "\"format_version\":8", 1);
    let refused = decode_server(1, &old).expect_err("a format 8 Hello was accepted");
    let text = refused.to_string();
    assert!(
        text.contains('8') && text.contains("16"),
        "refusal {text:?} names not both numbers"
    );

    let samples = [
        r#"{"t":"Sender","connected":null}"#,
        r#"{"t":"Sender","connected":{"via":"tcp","peer":"127.0.0.1:50000"}}"#,
        r#"{"t":"Sender","connected":{"via":"pty","peer":"/dev/pts/3"}}"#,
        r#"{"t":"SenderLine","n":1,"text":"G21"}"#,
        r#"{"t":"SenderAnswer","n":5,"answer":"error:22"}"#,
        r#"{"t":"Hold","at_ns":5,"reason":"feed_hold","from":null,"to":null,"suggested":null,"line":null}"#,
        r#"{"t":"Hold","at_ns":5,"reason":"program_pause","from":null,"to":null,"suggested":null,"line":7}"#,
        r#"{"t":"LiveState","at_ns":0,"state":"held"}"#,
    ];
    for sample in samples {
        let message = decode_server(1, sample)
            .unwrap_or_else(|error| panic!("{sample} does not decode: {error}"))
            .unwrap_or_else(|| panic!("{sample} decodes to nothing"));
        let back = encode_server(&message);
        assert_eq!(
            serde_json::from_str::<Value>(&back).unwrap(),
            serde_json::from_str::<Value>(sample).unwrap(),
            "round trip of {sample}"
        );
    }
    for (sample, expected) in [
        (r#"{"t":"Mount","tool":3}"#, r#"{"t":"Mount","tool":3}"#),
        (r#"{"t":"Continue"}"#, r#"{"t":"Continue"}"#),
    ] {
        let message = decode_client(1, sample).unwrap().unwrap();
        let back = machsim_core::stream::encode_client(&message);
        assert_eq!(
            serde_json::from_str::<Value>(&back).unwrap(),
            serde_json::from_str::<Value>(expected).unwrap()
        );
    }
}
