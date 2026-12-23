//! Tester's black-box acceptance tests of spec anjs part A2 for the server's stream and sender source: criterion 38 (the
//! Volksfräse VF1's rear shut-off switch in the sender source, against the built simulator) and criterion 40 (stream format
//! 16: `switches[].kind` and `contact`, the message `PowerCut`, and a format 15 `Hello` refused). Written from the
//! specification before the implementation was read. Expected values are the spec's.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::float_cmp
)]

use std::io::{BufRead, BufReader, Write};
use std::time::Duration;

use machsim_core::stream::{ServerMessage, decode_server, encode_server};
use machsim_core::switch::End;
use machsim_core::{Axis, Mm, Ns};

use crate::homing_anjs::{real, start, until};
use crate::sender_2vw2::copy_dir;
use crate::support::{Server, root, scratch};

/// The `?` reply of a sender connection: the first line that starts with `<`.
fn status_of(
    reader: &mut BufReader<std::net::TcpStream>,
    stream: &mut std::net::TcpStream,
) -> String {
    stream.write_all(b"?\n").unwrap();
    loop {
        let mut line = String::new();
        assert!(
            reader.read_line(&mut line).unwrap() > 0,
            "the sender closed"
        );
        if line.starts_with('<') {
            return line.trim_end().to_owned();
        }
    }
}

fn is_power_cut(message: &ServerMessage) -> bool {
    matches!(message, ServerMessage::PowerCut { .. })
}

/// Sends the program of a rapid into the VF1's rear switch through the sender and reads the stream to the cut.
/// Returns the stream up to the cut and the sender's `?` after it.
fn rapid_into_the_rear_switch(name: &str, setup: &[&str]) -> (Vec<ServerMessage>, String) {
    let firmware = real();
    let (_server, mut client, mut sender, _hello) =
        start(name, &firmware, "volksfraese-vf1", setup);
    let mut reader = BufReader::new(sender.stream.try_clone().unwrap());
    for line in ["G21", "G90", "G0 Y500"] {
        sender
            .stream
            .write_all(format!("{line}\n").as_bytes())
            .unwrap();
        loop {
            let mut reply = String::new();
            assert!(
                reader.read_line(&mut reply).unwrap() > 0,
                "the sender closed"
            );
            let reply = reply.trim_end();
            if reply == "ok" || reply.starts_with("error:") || reply.starts_with("ALARM:") {
                break;
            }
        }
    }
    let mut stream = until(&mut client, is_power_cut);
    let status = status_of(&mut reader, &mut sender.stream);
    // What follows the cut (the firmware's Alarm 1 with $21=1) comes after the status poll; read until the stream is quiet.
    while let Some(message) = client.read_within(Duration::from_secs(5)) {
        stream.push(message);
    }
    (stream, status)
}

// ---- criterion 38 (built simulator): the connection stays open, `?` answers, the stream says PowerCut ---------------------

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 38: PowerCut at Y 911 in the sender source, the sender stays connected)"]
fn c38_the_sender_stays_connected_and_the_stream_says_power_cut_at_y_911() {
    let (stream, status) = rapid_into_the_rear_switch("c38-cut", &[]);
    let Some(ServerMessage::PowerCut {
        axis,
        end,
        position,
        ..
    }) = stream.iter().find(|message| is_power_cut(message))
    else {
        panic!("the stream must have the cut: {stream:?}");
    };
    assert_eq!(*axis, Axis(1), "the Y axis");
    assert_eq!(*end, End::Max, "the max end");
    assert!(
        (position.0 - 911.0).abs() <= 0.004,
        "position {}",
        position.0
    );
    assert!(
        status.starts_with('<') && status.contains("Pn:Y"),
        "? is answered with Pn:Y: {status}"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 38 with $21=1: PowerCut, then the firmware's Alarm 1 on the stream)"]
fn c38_with_21_1_the_stream_has_the_power_cut_and_the_firmware_alarm_1() {
    let (stream, _status) = rapid_into_the_rear_switch("c38-alarm", &["$21=1"]);
    assert!(stream.iter().any(is_power_cut), "a PowerCut: {stream:?}");
    assert!(
        stream
            .iter()
            .any(|message| matches!(message, ServerMessage::Alarm { code, .. } if *code == 1)),
        "an Alarm with code 1 follows the cut: {stream:?}"
    );
}

// ---- criterion 40 (no firmware): format 16, the switch kinds and the contacts, PowerCut, and the refused format 15 -------

fn vf1_hello() -> (ServerMessage, String) {
    let dir = scratch("c40-hello");
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    let config = config.to_str().unwrap().to_owned();
    let mut server = Server::start(
        &dir,
        &["--config", config.as_str(), "--machine", "volksfraese-vf1"],
    );
    let (_client, hello) = crate::sender_2vw2::hello(&mut server);
    let text = encode_server(&hello);
    (hello, text)
}

#[test]
fn c40_hello_is_format_16_and_the_vf1_switches_carry_kind_and_contact() {
    let (hello, text) = vf1_hello();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["format_version"], 18, "{text}");
    assert!(matches!(
        hello,
        ServerMessage::Hello {
            format_version: 18,
            ..
        }
    ));
    let json = value.to_string();
    assert!(
        json.contains("\"kind\":\"stop\""),
        "the shut-off switches have kind stop: {json}"
    );
    assert!(
        json.contains("\"kind\":\"limit\""),
        "the home switches have kind limit: {json}"
    );
    assert!(
        json.contains("\"contact\":\"no\""),
        "every switch has contact no: {json}"
    );
    assert!(
        !json.contains("\"contact\":\"nc\""),
        "no normally closed switch on the VF1: {json}"
    );
}

#[test]
fn c40_a_format_15_hello_is_refused() {
    let (_hello, text) = vf1_hello();
    let older = text.replace("\"format_version\":18", "\"format_version\":15");
    assert_ne!(
        older, text,
        "the Hello must carry format_version 18: {text}"
    );
    assert!(
        decode_server(1, &older).is_err(),
        "a format 15 Hello must fail to decode"
    );
}

#[test]
fn c40_power_cut_encodes_and_decodes_to_itself() {
    let message = ServerMessage::PowerCut {
        at_ns: Ns(1_234_567_890),
        axis: Axis(1),
        end: End::Max,
        position: Mm(911.0),
    };
    let text = encode_server(&message);
    assert!(text.contains("PowerCut"), "{text}");
    let decoded = decode_server(1, &text).unwrap().expect("a message");
    assert_eq!(
        encode_server(&decoded),
        text,
        "the decoded message encodes to the same line"
    );
    assert!(matches!(decoded, ServerMessage::PowerCut { .. }));
}

#[test]
fn c40_a_format_16_hello_of_the_catalog_vf1_has_no_stop_kind() {
    // Edge: the catalog entry has home switches (assumed) only; no `stop` kind and no `PowerCut` is announced.
    let dir = scratch("c40-catalog");
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    let config = config.to_str().unwrap().to_owned();
    let mut server = Server::start(
        &dir,
        &[
            "--config",
            config.as_str(),
            "--machine",
            "db:unclephil-volksfraese-vf1",
        ],
    );
    let (_client, hello) = crate::sender_2vw2::hello(&mut server);
    let json: serde_json::Value = serde_json::from_str(&encode_server(&hello)).unwrap();
    assert_eq!(json["format_version"], 18);
    assert!(!json.to_string().contains("\"kind\":\"stop\""), "{json}");
}

#[test]
fn edge_the_vf1_hello_has_three_home_switches_and_three_shut_off_switches() {
    // Edge: six switches in the Hello of the file: X, Y and Z home (`limit`) and the three shut-off (`stop`) switches.
    let (_hello, text) = vf1_hello();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    let switches = value
        .pointer("/machine/switches")
        .and_then(serde_json::Value::as_array)
        .expect("machine.switches");
    assert_eq!(switches.len(), 6, "{switches:?}");
    let kinds = |kind: &str| switches.iter().filter(|s| s["kind"] == kind).count();
    assert_eq!(kinds("limit"), 3, "{switches:?}");
    assert_eq!(kinds("stop"), 3, "{switches:?}");
}
