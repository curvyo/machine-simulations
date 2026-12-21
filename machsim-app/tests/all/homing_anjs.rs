//! Spec anjs part A1 in the app (criterion 34, headless): the switches and the homing state are folded from the stream, the
//! chip, the readout rows and the two lines under the chip say them, and nothing is clipped or overlaps at 1280 x 800. The
//! pictures (VF1 at rest, during the Z seek, after `$H`, a hard limit, a refused `$H` without switches) are the ignored screenshot tests.

use machsim_app::net::NetEvent;
use machsim_app::readout;
use machsim_core::homing::{FirmwareState, Phase};
use machsim_core::stream::{AxisTravel, Control, LiveState, SenderInfo, ServerMessage, Source};
use machsim_core::switch::{End, Switch};
use machsim_core::{Axis, Mm, Ns};

use crate::support::{Harness, hello};
use crate::visual_hzak::{Window, assert_clean};

/// The Volksfräse's travel and the switches the mapping assumes.
fn vf1_hello(with_switches: bool) -> ServerMessage {
    let mut message = hello(
        Source::Live,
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
        "Volksfr\u{e4}se VF1".clone_into(&mut machine.name);
        machine.axes = [(0.0, 560.0), (0.0, 910.0), (-145.0, 0.0)]
            .map(|(min, max)| AxisTravel {
                min: Mm(min),
                max: Mm(max),
            })
            .to_vec();
        if with_switches {
            machine.switches = vec![
                Switch {
                    axis: Axis(0),
                    end: End::Min,
                    at: Mm(-1.0),
                },
                Switch {
                    axis: Axis(1),
                    end: End::Min,
                    at: Mm(-1.0),
                },
                Switch {
                    axis: Axis(2),
                    end: End::Max,
                    at: Mm(1.0),
                },
            ];
        }
        *live = Some(LiveState::Setup);
        *program = None;
        *sender = Some(SenderInfo {
            tcp: Some("127.0.0.1:5000".to_owned()),
            pty: None,
            network: false,
            connected: None,
        });
    }
    message
}

fn harness(with_switches: bool) -> Harness {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(vf1_hello(with_switches));
    h
}

fn firmware(h: &mut Harness, state: FirmwareState) {
    h.feed(ServerMessage::Firmware {
        at_ns: Ns(1),
        state,
    });
}

fn homing(h: &mut Harness, axis: u8, phase: Phase) {
    h.feed(ServerMessage::Homing {
        at_ns: Ns(1),
        axis: Axis(axis),
        phase,
    });
}

fn switch(h: &mut Harness, axis: u8, end: End, pressed: bool) {
    h.feed(ServerMessage::Switch {
        at_ns: Ns(1),
        axis: Axis(axis),
        end,
        pressed,
    });
}

fn texts(window: &mut Window, h: &Harness) -> Vec<String> {
    window.draw(h.sim()).into_iter().map(|t| t.words).collect()
}

#[test]
fn c34_the_chip_names_the_state_and_the_phase() {
    let mut h = harness(true);
    assert!(!readout::status(h.sim()).contains("Homing"));
    firmware(&mut h, FirmwareState::Home);
    homing(&mut h, 2, Phase::Seek);
    assert!(
        readout::status(h.sim()).contains("Homing Z \u{b7} seek"),
        "{}",
        readout::status(h.sim())
    );
    // The chip keeps the source part first: `Live · Waiting for a sender · Homing Z · seek · <machine>`.
    let chip = readout::status(h.sim());
    assert!(
        chip.find("Homing").unwrap() < chip.find("Volksf").unwrap(),
        "{chip}"
    );
    homing(&mut h, 0, Phase::PullOff);
    homing(&mut h, 1, Phase::PullOff);
    assert!(readout::status(h.sim()).contains("Homing X Y \u{b7} pull-off"));
    firmware(&mut h, FirmwareState::Idle);
    assert!(!readout::status(h.sim()).contains("Homing"));
}

#[test]
fn c34_the_readout_rows_follow_the_switches_and_the_homed_axes() {
    let mut h = harness(true);
    let mut window = Window::new(1280.0, 800.0);
    let texts_at_rest = texts(&mut window, &h);
    for wanted in ["Firmware", "Idle", "Homed", "no", "Switches", "none"] {
        assert!(
            texts_at_rest.iter().any(|t| t == wanted),
            "{wanted}: {texts_at_rest:?}"
        );
    }
    switch(&mut h, 2, End::Max, true);
    firmware(&mut h, FirmwareState::Home);
    let shown = texts(&mut window, &h);
    assert!(shown.iter().any(|t| t == "Z+"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "Home"), "{shown:?}");
    switch(&mut h, 2, End::Max, false);
    h.feed(ServerMessage::Homed {
        at_ns: Ns(2),
        axes: vec![Axis(0), Axis(1), Axis(2)],
        ok: true,
    });
    firmware(&mut h, FirmwareState::Idle);
    let shown = texts(&mut window, &h);
    assert!(shown.iter().any(|t| t == "X Y Z"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "none"), "{shown:?}");
}

#[test]
fn c34_a_machine_without_switches_has_no_homed_and_switches_rows() {
    let h = harness(false);
    let mut window = Window::new(1280.0, 800.0);
    let shown = texts(&mut window, &h);
    assert!(shown.iter().any(|t| t == "Firmware"));
    assert!(
        !shown.iter().any(|t| t == "Homed" || t == "Switches"),
        "{shown:?}"
    );
}

#[test]
fn c34_the_no_switch_line_and_the_alarm_line_are_shown_and_nothing_is_clipped() {
    let mut h = harness(false);
    let mut window = Window::new(1280.0, 800.0);
    firmware(&mut h, FirmwareState::Home);
    homing(&mut h, 2, Phase::Seek);
    let drawn = window.draw(h.sim());
    let words: Vec<&str> = drawn.iter().map(|t| t.words.as_str()).collect();
    assert!(
        words
            .iter()
            .any(|t| t.starts_with("No switch on Z in this machine's model")),
        "{words:?}"
    );
    assert_clean("no-switch line", &drawn, (1280.0, 800.0));
    // The alarm replaces it.
    h.feed(ServerMessage::Alarm {
        at_ns: Ns(3),
        code: 9,
        text: machsim_core::alarms::alarm_text(9),
    });
    firmware(&mut h, FirmwareState::Alarm);
    let drawn = window.draw(h.sim());
    let words: Vec<&str> = drawn.iter().map(|t| t.words.as_str()).collect();
    assert!(
        words
            .iter()
            .any(|t| t.starts_with("ALARM 9 \u{b7} Homing failed")),
        "{words:?}"
    );
    assert!(
        !words.iter().any(|t| t.starts_with("No switch on")),
        "{words:?}"
    );
    assert!(readout::status(h.sim()).contains("Alarm 9"));
    assert_clean("alarm line", &drawn, (1280.0, 800.0));
    // It goes with the state it names.
    firmware(&mut h, FirmwareState::Idle);
    let drawn = window.draw(h.sim());
    assert!(!drawn.iter().any(|t| t.words.starts_with("ALARM 9")));
}

/// Frage 8jfp: the firmware refuses `$H` on a machine without home switches; the app shows the answer and says why.
#[test]
fn c34_a_refused_h_on_a_machine_without_switches_says_so_and_nothing_is_clipped() {
    let refuse = |h: &mut Harness| {
        h.feed(ServerMessage::SenderLine {
            n: 1,
            text: "$H".to_owned(),
        });
        h.feed(ServerMessage::SenderAnswer {
            n: 1,
            answer: "error:5".to_owned(),
        });
    };
    let mut h = harness(false);
    let mut window = Window::new(1280.0, 800.0);
    let shown = texts(&mut window, &h);
    assert!(shown.iter().any(|t| t == "Homing"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "no home switches"), "{shown:?}");
    assert!(
        !shown.iter().any(|t| t.starts_with("The firmware refused")),
        "{shown:?}"
    );
    refuse(&mut h);
    let drawn = window.draw(h.sim());
    assert!(
        drawn.iter().any(|t| t.words
            == "The firmware refused $H (error:5): this machine has no home switches, so homing is off ($22=0)."),
        "{drawn:?}"
    );
    assert_clean("refused $H", &drawn, (1280.0, 800.0));
    // It goes with the sender's next line.
    h.feed(ServerMessage::SenderLine {
        n: 2,
        text: "G0 X1".to_owned(),
    });
    let shown = texts(&mut window, &h);
    assert!(
        !shown.iter().any(|t| t.starts_with("The firmware refused")),
        "{shown:?}"
    );
    // A machine with switches whose homing a scenario turned off: the answer stays in the Received log, no line.
    let mut h = harness(true);
    refuse(&mut h);
    let shown = texts(&mut window, &h);
    assert!(
        !shown.iter().any(|t| t.starts_with("The firmware refused")),
        "{shown:?}"
    );
    assert!(!shown.iter().any(|t| t == "no home switches"), "{shown:?}");
}

#[test]
fn c34_a_replay_after_a_reset_starts_the_switches_over() {
    let mut h = harness(true);
    switch(&mut h, 0, End::Min, true);
    assert_eq!(h.sim().homing.switches_text().as_deref(), Some("X\u{2212}"));
    h.feed(ServerMessage::Reset { at_ns: Ns(0) });
    assert_eq!(h.sim().homing.switches_text(), None);
}

#[test]
fn c34_the_machine_info_keeps_the_switches_for_the_markers() {
    let h = harness(true);
    let info = h.sim().info.as_ref().unwrap();
    assert_eq!(info.switches.len(), 3);
    assert!(!info.switches_assumed, "no facts: not assumed");
}
