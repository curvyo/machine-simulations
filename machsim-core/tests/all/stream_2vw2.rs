//! Spec 2vw2 part A criterion 19: the format 8 messages round-trip as one line each, a format 7 `Hello` fails naming both
//! numbers, and the sender source's `Hello` has the fields and controls of the spec.

use machsim_core::Machine;
use machsim_core::playback::Playback;
use machsim_core::stream::{
    ClientMessage, Control, HoldReason, LiveState, SenderInfo, SenderPeer, SenderVia,
    ServerMessage, decode_client, decode_server, encode_client, encode_server,
};
use machsim_core::{Ns, ToolNumber};

fn round_trip(message: &ServerMessage) -> String {
    let line = encode_server(message);
    assert!(!line.contains('\n'), "{line}");
    assert_eq!(&decode_server(1, &line).unwrap().unwrap(), message);
    line
}

fn info(connected: Option<SenderPeer>) -> SenderInfo {
    SenderInfo {
        tcp: Some("127.0.0.1:41234".to_owned()),
        pty: None,
        network: false,
        connected,
    }
}

fn peer() -> SenderPeer {
    SenderPeer {
        via: SenderVia::Tcp,
        peer: "127.0.0.1:50000".to_owned(),
    }
}

#[test]
fn c19_the_sender_messages_round_trip_as_one_line_each() {
    let line = round_trip(&ServerMessage::Sender {
        connected: Some(peer()),
    });
    assert_eq!(
        line,
        r#"{"t":"Sender","connected":{"via":"tcp","peer":"127.0.0.1:50000"}}"#
    );
    round_trip(&ServerMessage::Sender { connected: None });
    let line = round_trip(&ServerMessage::SenderLine {
        n: 4,
        text: "~".to_owned(),
    });
    assert_eq!(line, r#"{"t":"SenderLine","n":4,"text":"~"}"#);
    let line = round_trip(&ServerMessage::SenderAnswer {
        n: 5,
        answer: "error:22".to_owned(),
    });
    assert_eq!(line, r#"{"t":"SenderAnswer","n":5,"answer":"error:22"}"#);
    let line = round_trip(&ServerMessage::Hold {
        at_ns: Ns(1),
        reason: HoldReason::FeedHold,
        from: Some(ToolNumber(1)),
        to: None,
        suggested: None,
        line: None,
    });
    assert!(line.contains(r#""reason":"feed_hold""#), "{line}");
}

#[test]
fn c19_mount_round_trips_and_is_a_control() {
    let message = ClientMessage::Mount { tool: 3 };
    let line = encode_client(&message);
    assert_eq!(line, r#"{"t":"Mount","tool":3}"#);
    assert_eq!(decode_client(1, &line).unwrap().unwrap(), message);
    let line = serde_json::to_string(&Control::Mount).unwrap();
    assert_eq!(line, r#""Mount""#);
}

#[test]
fn c1_c19_a_sender_hello_has_the_sender_no_program_and_the_controls_start_stop_mount() {
    let playback = Playback::live(Machine::generic_3axis())
        .with_live_holds()
        .with_live_state(LiveState::Setup)
        .with_sender(Some(info(None)));
    let hello = playback.hello();
    let line = round_trip(&hello);
    assert!(
        line.contains(
            r#""sender":{"tcp":"127.0.0.1:41234","pty":null,"network":false,"connected":null}"#
        ),
        "{line}"
    );
    let ServerMessage::Hello {
        controls,
        program,
        live,
        ..
    } = hello
    else {
        panic!()
    };
    assert_eq!(controls, [Control::Start, Control::Stop, Control::Mount]);
    assert_eq!(program, None);
    assert_eq!(live, Some(LiveState::Setup));
}

#[test]
fn c19_a_run_without_a_sender_has_no_sender_key_and_keeps_its_controls() {
    let playback = Playback::live(Machine::generic_3axis()).with_live_holds();
    let line = encode_server(&playback.hello());
    assert!(!line.contains(r#""sender""#), "{line}");
    let ServerMessage::Hello { controls, .. } = playback.hello() else {
        panic!()
    };
    assert_eq!(controls, [Control::Start, Control::Stop, Control::Continue]);
}

#[test]
fn c19_a_format_7_hello_fails_naming_both_numbers() {
    let hello = Playback::live(Machine::generic_3axis()).hello();
    let line = encode_server(&hello).replace(r#""format_version":15"#, r#""format_version":7"#);
    let error = decode_server(1, &line).unwrap_err().to_string();
    assert!(
        error.contains("format 7") && error.contains("speaks 15"),
        "{error}"
    );
}

#[test]
fn c39_save_setup_and_setup_saved_round_trip_as_one_line_each() {
    let message = ClientMessage::SaveSetup {
        name: "longmill-sender".to_owned(),
        replace: true,
    };
    let line = encode_client(&message);
    assert_eq!(
        line,
        r#"{"t":"SaveSetup","name":"longmill-sender","replace":true}"#
    );
    assert_eq!(decode_client(1, &line).unwrap().unwrap(), message);
    // A line without `replace` (an older client of format 10) refuses to overwrite.
    let bare = decode_client(1, r#"{"t":"SaveSetup","name":"x"}"#)
        .unwrap()
        .unwrap();
    assert_eq!(
        bare,
        ClientMessage::SaveSetup {
            name: "x".to_owned(),
            replace: false
        }
    );
    let line = round_trip(&ServerMessage::SetupSaved {
        path: "/c/scenarios/longmill-sender.toml".to_owned(),
        scenarios: vec!["longmill-sender".to_owned()],
    });
    assert_eq!(
        line,
        r#"{"t":"SetupSaved","path":"/c/scenarios/longmill-sender.toml","scenarios":["longmill-sender"]}"#
    );
}
