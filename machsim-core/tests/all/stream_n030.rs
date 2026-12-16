//! Spec n030 criteria 16 and 17 in the core: stream format 4 round trips, an older `Hello` names both versions, and
//! the playback sends `Probe` at the `P` events and after a `Reset`.

use machsim_core::playback::{HelloConfig, Playback};
use machsim_core::probe::{Probes, ToolSetter, TouchPlate};
use machsim_core::stream::{
    ClientMessage, ServerMessage, StreamError, decode_server, encode_server,
};
use machsim_core::{ClockRate, FirmwareEvent, Machine, Mm, Ns, Run, parse_events};

fn probes() -> Probes {
    Probes {
        setter: Some(ToolSetter {
            x: Mm(280.0),
            y: Mm(160.0),
            diameter: Mm(10.0),
            top_z: Mm(-70.0),
        }),
        plate: Some(TouchPlate {
            x: Mm(20.0),
            y: Mm(20.0),
            width: Mm(30.0),
            depth: Mm(30.0),
            thickness: Mm(10.0),
            top_z: Mm(-50.0),
        }),
    }
}

/// Steps and P events at 1 us: the level is triggered between 2 us and 4 us and again from 6 us.
fn events() -> Vec<FirmwareEvent> {
    let text = "0 T 1\n16 S 1 0\n32 S 1 0\n32 P 1\n64 S 1 1\n64 P 0\n96 S 1 0\n96 P 1\n";
    parse_events(text, ClockRate::GRBLHAL_SIM).unwrap()
}

fn playback(probes: Probes) -> Playback {
    let run = Run::new(Machine::generic_3axis(), events()).unwrap();
    Playback::recorded(&run).unwrap().with_config(HelloConfig {
        probes,
        ..HelloConfig::default()
    })
}

#[test]
fn c16_hello_with_probes_and_probe_round_trip_as_one_line_each() {
    let hello = playback(probes()).hello();
    let line = encode_server(&hello);
    assert!(
        !line.contains('\n') && line.contains(r#""format_version":11"#),
        "{line}"
    );
    assert!(line.contains(r#""probes":{"setter":{"x":280.0"#), "{line}");
    assert_eq!(decode_server(1, &line).unwrap(), Some(hello));
    let none = playback(Probes::default()).hello();
    let line = encode_server(&none);
    assert!(
        line.contains(r#""probes":{"setter":null,"plate":null}"#),
        "{line}"
    );
    assert_eq!(decode_server(1, &line).unwrap(), Some(none));

    for triggered in [true, false] {
        let probe = ServerMessage::Probe {
            at_ns: Ns(1_500),
            triggered,
        };
        let line = encode_server(&probe);
        assert_eq!(
            line,
            format!(r#"{{"t":"Probe","at_ns":1500,"triggered":{triggered}}}"#)
        );
        assert_eq!(decode_server(1, &line).unwrap(), Some(probe));
    }
}

#[test]
fn c16_a_hello_of_format_1_to_4_names_the_supported_and_the_found_version() {
    for found in 1..=4 {
        let line = encode_server(&playback(probes()).hello()).replace(
            r#""format_version":11"#,
            &format!(r#""format_version":{found}"#),
        );
        assert_eq!(
            decode_server(2, &line).unwrap_err(),
            StreamError::Version {
                line: 2,
                found,
                supported: 11
            }
        );
    }
}

fn probe_levels(messages: &[ServerMessage]) -> Vec<(u64, bool)> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Probe { at_ns, triggered } => Some((at_ns.0, *triggered)),
            _ => None,
        })
        .collect()
}

#[test]
fn c17_probe_follows_the_p_events_and_a_seek_sends_the_level_after_the_reset() {
    let mut playback = playback(probes());
    let mut all = playback.begin();
    all.extend(playback.handle(&ClientMessage::Play));
    all.extend(playback.advance(Ns(1_000_000_000)));
    let times = |ticks: u64| ticks * 1_000_000_000 / 16_000_000;
    assert_eq!(
        probe_levels(&all),
        [(times(32), true), (times(64), false), (times(96), true)]
    );

    // A seek replays the path after the Reset, the `Probe` events included, so the client ends at the level of then.
    let seek = playback.handle(&ClientMessage::Seek {
        at_ns: i64::try_from(times(40)).unwrap(),
    });
    assert!(matches!(seek[0], ServerMessage::Reset { .. }), "{seek:?}");
    assert_eq!(probe_levels(&seek), [(times(32), true)]);
    // Seek into the open span, and to 0.
    let seek = playback.handle(&ClientMessage::Seek {
        at_ns: i64::try_from(times(70)).unwrap(),
    });
    assert_eq!(probe_levels(&seek), [(times(32), true), (times(64), false)]);
    let seek = playback.handle(&ClientMessage::Seek { at_ns: 0 });
    assert!(probe_levels(&seek).is_empty());
    assert!(matches!(seek[0], ServerMessage::Reset { .. }));
}

#[test]
fn c17_without_a_setter_and_a_plate_no_probe_message_is_sent() {
    let mut playback = playback(Probes::default());
    let seek = playback.handle(&ClientMessage::Seek { at_ns: 1_000 });
    assert!(probe_levels(&seek).is_empty(), "{seek:?}");
}

#[test]
fn a_live_late_client_gets_the_level_after_the_reset_from_the_replayed_events() {
    let mut live = Playback::live(Machine::generic_3axis()).with_config(HelloConfig {
        probes: probes(),
        ..HelloConfig::default()
    });
    let history = events();
    let mut messages = live.late_join(&history);
    assert!(
        matches!(messages[0], ServerMessage::Reset { .. }),
        "{messages:?}"
    );
    messages.extend(live.push(&history).unwrap());
    let levels = probe_levels(&messages);
    assert_eq!(levels.last().map(|(_, level)| *level), Some(true));
}
