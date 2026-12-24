//! Issue 107: the firmware run and the sender's replies never wait for a stream client (spec b9zd, note of 2026-12-24).
//! A client that reads gets the stream complete and in order; one that does not read costs bounded memory and, when it is
//! too far behind, is told so and cut off. Everything is counted in messages: no test depends on how fast anything runs.

use std::time::Duration;

use machsim_core::stream::{ErrorCode, ServerMessage};

use crate::homing_anjs::{HOME_SETTINGS, start, until};
use crate::sender_2vw2::{Sender, hello};
use crate::support::{Client, stand_in};

/// One comment line of the sender, long enough that a few thousand of them fill the socket and the server's bound.
fn filler() -> String {
    format!("({})", "x".repeat(4000))
}

/// `count` filler lines, a hundred at a time, each answered `ok`.
fn send_fillers(sender: &mut Sender, count: usize) {
    let hundred = format!("{}\n", filler()).repeat(100);
    for _ in 0..count / 100 {
        sender.write(&hundred);
        for _ in 0..100 {
            assert!(sender.read_until("\r\n").starts_with("ok"));
        }
    }
}

fn homed_at_zero(sender: &mut Sender) {
    assert_eq!(sender.line("$H"), "ok");
    sender.write("?");
    let status = sender.read_until(">\r\n");
    assert!(status.contains("<Idle|MPos:0.000,0.000,0.000"), "{status}");
}

#[test]
fn a_client_that_never_reads_does_not_hold_the_run_and_is_cut_off_with_an_error() {
    let (mut server, mut client, mut sender, _) = start(
        "slow107-never",
        &stand_in(),
        "limits-router",
        &HOME_SETTINGS,
    );
    // The client has read everything up to the first position, then reads nothing: a homing cycle and 2 800 sender
    // lines (about 11 MB of stream, more than the socket and the server's bound hold) are all answered, as they are with
    // no client at all.
    until(&mut client, |m| matches!(m, ServerMessage::Position { .. }));
    homed_at_zero(&mut sender);
    send_fillers(&mut sender, 2_800);
    sender.write("?");
    assert!(sender.read_until(">\r\n").contains("<Idle"));

    // It reads now: what was in the socket, then one `Error` that says what to do, then the end of the stream.
    let mut last = None;
    while let Some(message) = client.try_read() {
        last = Some(message);
    }
    let Some(ServerMessage::Error { code, text }) = last else {
        panic!("the stream ended without the error: {last:?}");
    };
    assert_eq!(code, ErrorCode::Failed);
    assert!(text.contains("reconnect"), "{text}");

    // Reconnecting is not refused as busy and gets the run as it is: the lines so far and the machine at its zero.
    let (mut again, hello) = hello(&mut server);
    assert!(matches!(hello, ServerMessage::Hello { .. }));
    let mut lines = 0;
    while let Some(message) = again.read_within(Duration::from_millis(500)) {
        lines += usize::from(matches!(message, ServerMessage::SenderLine { .. }));
    }
    assert!(lines > 0, "the late client gets the lines so far");
}

#[test]
fn a_client_that_reads_gets_every_line_of_the_sender_in_order() {
    let (_server, client, mut sender, _) = start(
        "slow107-reads",
        &stand_in(),
        "limits-router",
        &HOME_SETTINGS,
    );
    let collector = std::thread::spawn(move || {
        let mut client: Client = client;
        let mut numbers = Vec::new();
        loop {
            match client.try_read() {
                Some(ServerMessage::SenderLine { n, text }) => {
                    numbers.push(n);
                    if text == "(last)" {
                        return numbers;
                    }
                }
                Some(_) => {}
                None => return numbers,
            }
        }
    });
    homed_at_zero(&mut sender);
    send_fillers(&mut sender, 1_500);
    assert_eq!(sender.line("(last)"), "ok");
    let numbers = collector.join().unwrap();
    assert_eq!(numbers.len(), 1_500 + 2);
    assert!(numbers.windows(2).all(|pair| pair[0] < pair[1]));
}
