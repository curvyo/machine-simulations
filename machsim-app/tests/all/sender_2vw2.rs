//! Spec 2vw2 part A in the app (criteria 20 to 23): the Connect strip, the Received log, the Hold card without Continue,
//! the bar and the chip, for a server whose `Hello.sender` is set. Model and layout run headless.

use bevy_egui::egui;
use machsim_app::controls::{Intent, messages};
use machsim_app::gcode_panel::GcodePanel;
use machsim_app::model::RECEIVED_CAP;
use machsim_app::net::NetEvent;
use machsim_app::readout;
use machsim_core::stream::{
    ClientMessage, Control, HoldReason, LiveState, SenderInfo, SenderPeer, SenderVia,
    ServerMessage, Source,
};
use machsim_core::{Ns, ToolNumber};

use crate::support::{Harness, hello};
use crate::visual_hzak::{Window, assert_clean};

const ADDRESS: &str = "127.0.0.1:41234";

fn peer() -> SenderPeer {
    SenderPeer {
        via: SenderVia::Tcp,
        peer: "127.0.0.1:50000".to_owned(),
    }
}

/// A `Hello` of the sender source in `state`.
fn sender_hello(state: LiveState, network: bool, pty: bool) -> ServerMessage {
    let mut message = hello(
        Source::Live,
        None,
        &[Control::Start, Control::Stop, Control::Mount],
    );
    if let ServerMessage::Hello {
        live,
        sender,
        program,
        ..
    } = &mut message
    {
        *live = Some(state);
        *program = None;
        *sender = Some(SenderInfo {
            tcp: Some(if network {
                "0.0.0.0:5000".to_owned()
            } else {
                ADDRESS.to_owned()
            }),
            pty: pty.then(|| "/dev/pts/7".to_owned()),
            network,
            connected: None,
        });
    }
    message
}

fn harness(state: LiveState, network: bool, pty: bool) -> Harness {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(sender_hello(state, network, pty));
    h
}

fn line(n: u32, text: &str) -> ServerMessage {
    ServerMessage::SenderLine {
        n,
        text: text.to_owned(),
    }
}

fn hold(reason: HoldReason, to: Option<u32>, line: Option<u32>) -> ServerMessage {
    ServerMessage::Hold {
        at_ns: Ns(2),
        reason,
        from: Some(ToolNumber(1)),
        to: to.map(ToolNumber),
        suggested: to.map(ToolNumber),
        line,
    }
}

fn texts_of(window: &mut Window, h: &Harness) -> Vec<String> {
    window.draw(h.sim()).into_iter().map(|t| t.words).collect()
}

// ---- criterion 20: the strip --------------------------------------------------------------------------------------------

#[test]
fn c20_the_strip_names_the_address_and_the_indicator_follows_sender_and_live_state() {
    let mut h = harness(LiveState::Setup, false, true);
    let mut window = Window::new(1280.0, 800.0);
    let texts = texts_of(&mut window, &h);
    for wanted in [
        "CONNECT YOUR SENDER TO",
        ADDRESS,
        "/dev/pts/7",
        "Waiting for a sender",
    ] {
        assert!(texts.iter().any(|t| t == wanted), "{wanted}: {texts:?}");
    }
    h.feed(ServerMessage::Sender {
        connected: Some(peer()),
    });
    let texts = texts_of(&mut window, &h);
    assert!(
        texts
            .iter()
            .any(|t| t == "Connected \u{b7} TCP 127.0.0.1:50000"),
        "{texts:?}"
    );
    h.feed(ServerMessage::LiveState {
        at_ns: Ns(0),
        state: LiveState::Ended,
    });
    let texts = texts_of(&mut window, &h);
    assert!(texts.iter().any(|t| t == "Controller off"), "{texts:?}");
    assert!(
        texts.iter().any(|t| t == ADDRESS),
        "the address stays shown"
    );
}

#[test]
fn c20_a_run_without_a_sender_has_no_strip() {
    let mut h = Harness::new();
    h.feed(hello(Source::Live, None, &[Control::Start, Control::Stop]));
    let mut window = Window::new(1280.0, 800.0);
    let texts = texts_of(&mut window, &h);
    assert!(!texts.iter().any(|t| t == "CONNECT YOUR SENDER TO"));
}

#[test]
fn c20_the_network_warning_is_shown_in_the_strip_and_nothing_is_clipped() {
    let h = harness(LiveState::Setup, true, true);
    for size in [(1280.0, 800.0), (1920.0, 1080.0)] {
        let mut window = Window::new(size.0, size.1);
        let texts = window.draw(h.sim());
        assert!(
            texts.iter().any(|t| t.words
                == "The sender port 0.0.0.0:5000 is open to the network: anyone who can reach this computer can move the simulated machine. GRBL's protocol has no password."),
            "{:?}",
            texts.iter().map(|t| &t.words).collect::<Vec<_>>()
        );
        assert_clean("strip with warning", &texts, size);
    }
}

#[test]
fn c20_each_copy_button_puts_exactly_its_address_on_the_clipboard() {
    let h = harness(LiveState::Setup, false, true);
    let mut window = Window::new(1280.0, 800.0);
    window.draw(h.sim());
    let mut copied = Vec::new();
    // The buttons are small: find them by pressing along the strip's line (under the chip, 32 points high).
    'rows: for y in [60.0, 68.0] {
        let mut x = 300.0;
        while x < 1100.0 {
            let at = egui::pos2(x, y);
            window.events.push(egui::Event::PointerMoved(at));
            for pressed in [true, false] {
                window.events.push(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            window.draw(h.sim());
            if let Some((text, _)) = window.strip.copied.take()
                && !copied.contains(&text)
            {
                copied.push(text);
            }
            if copied.len() == 2 {
                break 'rows;
            }
            x += 4.0;
        }
    }
    copied.sort();
    assert_eq!(copied, ["/dev/pts/7", ADDRESS]);
}

// ---- criterion 21: the Received log -------------------------------------------------------------------------------------

#[test]
fn c21_rows_follow_in_order_with_their_answers_and_realtime_names() {
    let mut h = harness(LiveState::Running, false, false);
    for (n, text) in [
        (1, "G0 X10 Y10"),
        (2, "T2 M6"),
        (3, "~"),
        (4, "G1 X5"),
        (5, "!"),
        (6, "0x18"),
    ] {
        h.feed(line(n, text));
    }
    h.feed(ServerMessage::SenderAnswer {
        n: 4,
        answer: "error:22".to_owned(),
    });
    let rows = &h.sim().received;
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[3].answer.as_deref(), Some("error:22"));
    let mut window = Window::new(1280.0, 800.0);
    window
        .column
        .show(machsim_app::left_column::LeftColumn::tabs(h.sim())[2]);
    let texts = texts_of(&mut window, &h);
    for wanted in [
        "G0 X10 Y10",
        "T2 M6",
        "~ cycle start",
        "G1 X5",
        "! feed hold",
        "0x18 reset",
        "error:22",
        "Received",
    ] {
        assert!(texts.iter().any(|t| t == wanted), "{wanted}: {texts:?}");
    }
    assert_clean("received", &window.draw(h.sim()), (1280.0, 800.0));
}

#[test]
fn c21_the_log_keeps_a_thousand_rows_and_a_reset_or_hello_empties_it() {
    let mut h = harness(LiveState::Running, false, false);
    for n in 1..=1200_u32 {
        h.feed(line(n, "G90"));
    }
    let sim = h.sim();
    assert_eq!(sim.received.len(), RECEIVED_CAP);
    assert_eq!(sim.received.front().map(|row| row.n), Some(201));
    h.feed(ServerMessage::Reset { at_ns: Ns(0) });
    assert!(h.sim().received.is_empty(), "a power-on empties the log");
    h.feed(line(1, "G21"));
    h.feed(sender_hello(LiveState::Setup, false, false));
    assert!(h.sim().received.is_empty());
}

#[test]
fn c21_the_panel_follows_the_newest_row_unless_scrolled_up() {
    let mut h = harness(LiveState::Running, false, false);
    for n in 1..=100_u32 {
        h.feed(line(n, "G90"));
    }
    let mut panel = GcodePanel::default();
    panel.visible_rows = 20;
    panel.follow_end(h.sim());
    assert_eq!(panel.first_row, 80);
    assert!(panel.scroll_to);
    h.feed(line(101, "G90"));
    panel.follow_end(h.sim());
    assert_eq!(panel.first_row, 81);
    panel.user_scrolled();
    h.feed(line(102, "G90"));
    panel.follow_end(h.sim());
    assert_eq!(panel.first_row, 81, "scrolled up: it stays");
}

// ---- criterion 22: the Hold card ----------------------------------------------------------------------------------------

#[test]
fn c22_the_hold_card_has_no_continue_and_says_the_sender_presses_cycle_start() {
    let mut h = harness(LiveState::Running, false, false);
    h.feed(line(41, "T2 M6"));
    h.feed(hold(HoldReason::ToolChange, Some(2), Some(41)));
    h.feed(ServerMessage::LiveState {
        at_ns: Ns(2),
        state: LiveState::Held,
    });
    let mut window = Window::new(1280.0, 800.0);
    let texts = window.draw(h.sim());
    let words: Vec<&str> = texts.iter().map(|t| t.words.as_str()).collect();
    for wanted in [
        "Tool change",
        "Program asks for",
        "Mounted tool",
        "Continue with cycle start in your sender",
    ] {
        assert!(words.contains(&wanted), "{wanted}: {words:?}");
    }
    assert!(
        !words.contains(&"Continue"),
        "no Continue button: {words:?}"
    );
    assert_clean("sender hold", &texts, (1280.0, 800.0));
}

#[test]
fn c22_a_pause_names_its_line_and_a_feed_hold_has_no_tool_rows() {
    let mut h = harness(LiveState::Running, false, false);
    h.feed(hold(HoldReason::ProgramPause, None, Some(43)));
    let mut window = Window::new(1280.0, 800.0);
    let words = texts_of(&mut window, &h);
    assert!(
        words.iter().any(|t| t == "Program paused, line 43"),
        "{words:?}"
    );
    h.feed(hold(HoldReason::FeedHold, None, None));
    let words = texts_of(&mut window, &h);
    assert!(words.iter().any(|t| t == "Feed hold"), "{words:?}");
    assert!(!words.iter().any(|t| t == "Mounted tool"), "{words:?}");
    assert!(
        words
            .iter()
            .any(|t| t == "Continue with cycle start in your sender")
    );
}

#[test]
fn c22_a_picked_tool_or_enter_is_one_mount_and_continue_and_space_send_nothing() {
    let mut h = harness(LiveState::Running, false, false);
    h.feed(hold(HoldReason::ToolChange, Some(2), Some(41)));
    let sim = h.sim();
    assert_eq!(
        messages(sim, Intent::Mount(3)),
        [ClientMessage::Mount { tool: 3 }]
    );
    assert!(messages(sim, Intent::Continue(Some(3))).is_empty());
    assert!(messages(sim, Intent::Continue(None)).is_empty());
    assert!(
        messages(sim, Intent::PlayPause).is_empty(),
        "Space does nothing"
    );
    // Without a hold there is nothing to mount.
    let h = harness(LiveState::Running, false, false);
    assert!(messages(h.sim(), Intent::Mount(3)).is_empty());
}

/// A key press and release over two frames.
fn tap(h: &mut Harness, key: bevy::input::keyboard::KeyCode) {
    use bevy::prelude::ButtonInput;
    h.app
        .world_mut()
        .resource_mut::<ButtonInput<bevy::input::keyboard::KeyCode>>()
        .press(key);
    h.app.update();
    let mut keys = h
        .app
        .world_mut()
        .resource_mut::<ButtonInput<bevy::input::keyboard::KeyCode>>();
    keys.release(key);
    keys.clear();
    h.app.update();
}

#[test]
fn c22_enter_at_a_sender_hold_sends_one_mount_with_the_pickers_tool_and_never_a_continue() {
    use bevy::input::keyboard::KeyCode;
    let mut h = harness(LiveState::Running, false, false);
    h.feed(hold(HoldReason::ToolChange, Some(2), Some(41)));
    h.app.update();
    h.sent();
    // The picker is preset to `suggested` (T2): Enter mounts it.
    tap(&mut h, KeyCode::Enter);
    assert_eq!(h.sent(), [ClientMessage::Mount { tool: 2 }]);
    // Up chooses the tool before it; Enter then mounts that one, again as one `Mount`.
    tap(&mut h, KeyCode::ArrowUp);
    assert!(h.sent().is_empty(), "choosing sends nothing");
    tap(&mut h, KeyCode::Enter);
    assert_eq!(h.sent(), [ClientMessage::Mount { tool: 1 }]);
    // The keypad's Enter is the same key; Space still does nothing.
    tap(&mut h, KeyCode::NumpadEnter);
    assert_eq!(h.sent(), [ClientMessage::Mount { tool: 1 }]);
    tap(&mut h, KeyCode::Space);
    assert!(h.sent().is_empty(), "Space sends nothing");
}

// ---- criterion 23: the bar and the chip ------------------------------------------------------------------------------------

#[test]
fn c23_stop_is_on_while_the_controller_is_on_and_start_only_when_it_is_off() {
    for (state, stop, start) in [
        (LiveState::Setup, true, false),
        (LiveState::Running, true, false),
        (LiveState::Held, true, false),
        (LiveState::Ended, false, true),
    ] {
        let h = harness(state, false, false);
        assert_eq!(
            (h.sim().stoppable(), h.sim().startable()),
            (stop, start),
            "{state:?}"
        );
    }
}

/// The tooltips the bar shows (the pointer rests on its centre line, step by step).
fn bar_tips(h: &Harness) -> Vec<String> {
    let mut window = Window::new(1280.0, 800.0);
    let mut seen: Vec<String> = Vec::new();
    let mut x = 8.0;
    while x < 1272.0 {
        for text in window.hover(h.sim(), egui::Pos2::new(x, 781.0)) {
            if !seen.contains(&text) {
                seen.push(text);
            }
        }
        x += 12.0;
    }
    seen
}

#[test]
fn c23_the_bars_stop_says_it_turns_the_controller_off_and_start_says_it_turns_it_on() {
    const STOP: &str = "Turns the controller off; the sender is disconnected";
    for state in [LiveState::Setup, LiveState::Running, LiveState::Held] {
        let tips = bar_tips(&harness(state, false, false));
        assert!(tips.iter().any(|t| t == STOP), "{state:?}: {tips:?}");
        assert!(
            !tips.iter().any(|t| t == "Turns the controller on"),
            "{state:?}: {tips:?}"
        );
    }
    let tips = bar_tips(&harness(LiveState::Ended, false, false));
    assert!(
        tips.iter().any(|t| t == "Turns the controller on"),
        "{tips:?}"
    );
    assert!(!tips.iter().any(|t| t == STOP), "{tips:?}");
}

#[test]
fn c23_the_chip_reads_waiting_connected_held_or_off_with_the_machine_and_the_address() {
    let mut h = harness(LiveState::Setup, false, false);
    let machine = "generic-3axis";
    assert_eq!(
        readout::status(h.sim()),
        format!("Live \u{b7} Waiting for a sender \u{b7} {machine} \u{b7} {ADDRESS}")
    );
    h.feed(ServerMessage::Sender {
        connected: Some(peer()),
    });
    h.feed(ServerMessage::LiveState {
        at_ns: Ns(0),
        state: LiveState::Running,
    });
    assert!(readout::status(h.sim()).starts_with("Live \u{b7} Sender connected \u{b7} "));
    h.feed(ServerMessage::LiveState {
        at_ns: Ns(0),
        state: LiveState::Held,
    });
    assert!(readout::status(h.sim()).starts_with("Live \u{b7} Held \u{b7} "));
    h.feed(ServerMessage::LiveState {
        at_ns: Ns(0),
        state: LiveState::Ended,
    });
    assert!(readout::status(h.sim()).starts_with("Live \u{b7} Off \u{b7} "));
}

#[test]
fn c23_the_chip_names_the_controller_after_the_machine_when_the_server_says_it() {
    use machsim_core::stream::{ControllerId, Pace, RunInfo, SenderRequest};
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    let mut message = sender_hello(LiveState::Setup, false, false);
    if let ServerMessage::Hello { run, .. } = &mut message {
        *run = Some(RunInfo {
            source: Source::Live,
            controller: Some(ControllerId::Grblhal),
            program: None,
            recording: None,
            pace: Pace::RealTime,
            sender: Some(SenderRequest::default()),
        });
    }
    h.feed(message);
    let machine = "generic-3axis";
    let chip = |state: &str| {
        format!("Live \u{b7} {state} \u{b7} {machine} \u{b7} grblHAL \u{b7} {ADDRESS}")
    };
    assert_eq!(readout::status(h.sim()), chip("Waiting for a sender"));
    h.feed(ServerMessage::Sender {
        connected: Some(peer()),
    });
    assert_eq!(readout::status(h.sim()), chip("Sender connected"));
    for (state, text) in [(LiveState::Held, "Held"), (LiveState::Ended, "Off")] {
        h.feed(ServerMessage::LiveState {
            at_ns: Ns(0),
            state,
        });
        assert_eq!(readout::status(h.sim()), chip(text));
    }
}

#[test]
fn c23_the_job_stays_editable_only_in_setup_with_the_sender_source() {
    for (state, editable) in [
        (LiveState::Setup, true),
        (LiveState::Running, false),
        (LiveState::Held, false),
        (LiveState::Ended, false),
    ] {
        let h = harness(state, false, false);
        assert_eq!(h.sim().job_editable().is_ok(), editable, "{state:?}");
    }
}
