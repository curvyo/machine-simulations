//! Spec anjs part A2 in the app (criterion 41, headless, with the note of Frage 7d31): the shut-off switches of the VF1 file
//! are in the stream's machine info, a power cut shows in the chip, the line under it and the readout, the line says what
//! to do next, and nothing is clipped or overlaps at 1280 x 800. The pictures are the ignored screenshot tests.

use machsim_app::net::NetEvent;
use machsim_app::readout;
use machsim_core::homing::FirmwareState;
use machsim_core::stream::{AxisTravel, Control, LiveState, SenderInfo, ServerMessage, Source};
use machsim_core::switch::{Contact, End, Kind, Switch};
use machsim_core::{Axis, Mm, Ns};

use crate::support::{Harness, hello};
use crate::visual_hzak::{Window, assert_clean};

fn stop(axis: u8, end: End, at: f64) -> Switch {
    Switch {
        axis: Axis(axis),
        end,
        at: Mm(at),
        kind: Kind::Stop,
        contact: Contact::No,
    }
}

/// The VF1 machine file's six switches: the home switches at the front, the shut-off switches at the rear.
fn vf1_switches() -> Vec<Switch> {
    vec![
        Switch::home(Axis(0), End::Min, Mm(-1.0)),
        stop(0, End::Max, 561.0),
        Switch::home(Axis(1), End::Min, Mm(-1.0)),
        stop(1, End::Max, 911.0),
        stop(2, End::Min, -146.0),
        Switch::home(Axis(2), End::Max, Mm(1.0)),
    ]
}

fn vf1_hello(source: Source) -> ServerMessage {
    let mut message = hello(
        source,
        None,
        &[Control::Start, Control::Stop, Control::Mount],
    );
    if let ServerMessage::Hello {
        machine,
        live,
        sender,
        program,
        ..
    } = &mut message
    {
        "Volksfr\u{e4}se VF1 (Uncle Phil)".clone_into(&mut machine.name);
        machine.axes = [(0.0, 560.0), (0.0, 910.0), (-145.0, 0.0)]
            .map(|(min, max)| AxisTravel {
                min: Mm(min),
                max: Mm(max),
            })
            .to_vec();
        machine.switches = vf1_switches();
        if source == Source::Live {
            *live = Some(LiveState::Running);
            *program = None;
            *sender = Some(SenderInfo {
                tcp: Some("127.0.0.1:5000".to_owned()),
                pty: None,
                network: false,
                connected: None,
            });
        }
    }
    message
}

fn harness(source: Source) -> Harness {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(vf1_hello(source));
    h
}

fn cut(h: &mut Harness) {
    h.feed(ServerMessage::Switch {
        at_ns: Ns(1),
        axis: Axis(1),
        end: End::Max,
        pressed: true,
    });
    h.feed(ServerMessage::PowerCut {
        at_ns: Ns(1),
        axis: Axis(1),
        end: End::Max,
        position: Mm(911.0),
    });
}

fn drawn(window: &mut Window, h: &Harness) -> Vec<String> {
    window.draw(h.sim()).into_iter().map(|t| t.words).collect()
}

const CUT: &str = "Motor power cut: the shut-off switch Y max at Y 911.000.";

#[test]
fn c41_the_machine_info_keeps_the_kinds_of_the_switches_and_the_tooltip_tells_them_apart() {
    let h = harness(Source::Live);
    let info = h.sim().info.as_ref().unwrap();
    assert_eq!(info.switches.len(), 6);
    let tips: Vec<String> = info
        .switches
        .iter()
        .map(|switch| machsim_app::homing_view::tooltip(switch, false))
        .collect();
    assert!(
        tips.contains(&"Home switch X\u{2212} at X \u{2212}1 mm".to_owned()),
        "{tips:?}"
    );
    assert!(
        tips.contains(&"Shut-off switch Y+ at Y 911 mm".to_owned()),
        "{tips:?}"
    );
    assert!(
        tips.contains(&"Shut-off switch Z\u{2212} at Z \u{2212}146 mm".to_owned()),
        "{tips:?}"
    );
}

#[test]
fn c41_after_a_cut_the_chip_the_line_and_the_readout_say_so_and_nothing_is_clipped() {
    let mut h = harness(Source::Live);
    let mut window = Window::new(1280.0, 800.0);
    assert!(!readout::status(h.sim()).contains("Motors off"));
    cut(&mut h);
    let chip = readout::status(h.sim());
    assert!(chip.contains("Motors off"), "{chip}");
    let drawn_all = window.draw(h.sim());
    let words: Vec<&str> = drawn_all.iter().map(|t| t.words.as_str()).collect();
    let line = words
        .iter()
        .find(|t| t.starts_with("Motor power cut"))
        .unwrap_or_else(|| panic!("{words:?}"));
    assert!(line.starts_with(CUT), "{line}");
    // What to do next, and what the controller believes.
    assert!(line.contains("The controller is still on"), "{line}");
    assert!(
        line.ends_with("Stop, then Start switches the machine on again."),
        "{line}"
    );
    assert!(
        words.contains(&"Motors") && words.contains(&"off"),
        "{words:?}"
    );
    assert!(
        words.contains(&"Y+"),
        "the pressed shut-off switch is in the Switches row: {words:?}"
    );
    assert_clean("power cut line", &drawn_all, (1280.0, 800.0));
}

#[test]
fn c41_with_the_firmwares_hard_limit_alarm_the_line_names_both() {
    let mut h = harness(Source::Live);
    let mut window = Window::new(1280.0, 800.0);
    cut(&mut h);
    h.feed(ServerMessage::Firmware {
        at_ns: Ns(2),
        state: FirmwareState::Alarm,
    });
    h.feed(ServerMessage::Alarm {
        at_ns: Ns(2),
        code: 1,
        text: machsim_core::alarms::alarm_text(1),
    });
    let chip = readout::status(h.sim());
    assert!(chip.contains("Alarm 1 \u{b7} Motors off"), "{chip}");
    let all = window.draw(h.sim());
    let line = all
        .iter()
        .map(|t| t.words.as_str())
        .find(|t| t.starts_with("ALARM 1"))
        .unwrap_or_else(|| panic!("{:?}", all.iter().map(|t| &t.words).collect::<Vec<_>>()));
    assert!(line.contains(CUT), "{line}");
    assert!(
        line.ends_with("Stop, then Start switches the machine on again."),
        "{line}"
    );
    assert_clean("alarm and power cut line", &all, (1280.0, 800.0));
}

#[test]
fn c41_a_recording_with_a_cut_does_not_tell_to_stop_and_start() {
    let mut h = harness(Source::Recorded);
    cut(&mut h);
    let mut window = Window::new(1280.0, 800.0);
    let words = drawn(&mut window, &h);
    let line = words
        .iter()
        .find(|t| t.starts_with("Motor power cut"))
        .unwrap();
    assert!(!line.contains("Start"), "{line}");
}

#[test]
fn c41_a_new_run_starts_the_cut_over() {
    let mut h = harness(Source::Live);
    cut(&mut h);
    assert!(h.sim().homing.power_cut.is_some());
    // Stop and Start: the server sends a new Hello, and the controller is on again with its motors.
    h.feed(vf1_hello(Source::Live));
    assert!(h.sim().homing.power_cut.is_none());
    assert!(!readout::status(h.sim()).contains("Motors off"));
    let mut window = Window::new(1280.0, 800.0);
    assert!(
        !drawn(&mut window, &h)
            .iter()
            .any(|t| t.starts_with("Motor power cut"))
    );
}

#[test]
fn c41_up_to_the_shut_off_switch_the_axis_is_not_outside_its_travel() {
    let at = |y: f64| ServerMessage::Position {
        at_ns: Ns(1),
        x: Mm(280.0),
        y: Mm(y),
        z: Mm(0.0),
    };
    let mut h = harness(Source::Live);
    h.feed(at(911.0));
    assert!(readout::travel_notes(h.sim()).is_empty(), "the switch zone");
    h.feed(at(911.5));
    assert_eq!(readout::travel_notes(h.sim()).len(), 1, "past the switch");
}

#[test]
fn c41_a_machine_with_only_shut_off_switches_has_no_home_switches_in_the_readout() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    let mut message = vf1_hello(Source::Live);
    if let ServerMessage::Hello { machine, .. } = &mut message {
        machine.switches = vec![stop(0, End::Max, 561.0)];
    }
    h.feed(message);
    let rows = readout::homing_rows(h.sim());
    let labels: Vec<&str> = rows.iter().map(|(label, ..)| *label).collect();
    assert!(
        rows.iter()
            .any(|(label, value, _)| *label == "Homing" && value == "no home switches"),
        "{rows:?}"
    );
    assert!(!labels.contains(&"Homed"), "nothing to home: {rows:?}");
    // The shut-off switch is still listed, and a cut still shows.
    assert!(labels.contains(&"Switches"), "{rows:?}");
}
