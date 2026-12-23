//! Tester's black-box checks of spec hzak part B, criterion 29 (the keys of a live run): Space starts a run waiting in
//! Setup or ended, Stop has no key, and nothing sent by Space while the run is running or held.

use bevy::prelude::KeyCode;
use machsim_app::controls::{key_intent, messages};
use machsim_core::Ns;
use machsim_core::stream::{ClientMessage, Control, LiveState, ServerMessage, Source};

use crate::support::{Harness, hello};

/// A live `Hello` in `state` with the controls of a live run.
fn live_hello(state: LiveState) -> ServerMessage {
    let ServerMessage::Hello {
        job,
        format_version,
        machine,
        stock,
        tools,
        config,
        available,
        changer,
        material,
        warnings,
        probes,
        program,
        ..
    } = hello(Source::Live, None, &[Control::Start, Control::Stop])
    else {
        unreachable!()
    };
    ServerMessage::Hello {
        machine_facts: None,
        sender: None,
        run: None,
        controllers: Vec::new(),
        programs: machsim_core::stream::Programs::default(),
        job,
        live: Some(state),
        format_version,
        source: Source::Live,
        machine,
        duration_ns: None,
        controls: vec![Control::Start, Control::Stop],
        stock,
        tools,
        config,
        available,
        changer,
        material,
        warnings,
        probes,
        program,
        sheet: None,
        library: None,
        machine_tools: None,
    }
}

fn connected(state: LiveState) -> Harness {
    let mut h = Harness::new();
    h.feed(live_hello(state));
    h
}

fn space(h: &Harness) -> Vec<ClientMessage> {
    let intent = key_intent(KeyCode::Space, false).expect("Space has an intent");
    messages(h.sim(), intent)
}

#[test]
fn t29_tester_space_starts_a_live_run_waiting_in_setup() {
    let h = connected(LiveState::Setup);
    assert_eq!(space(&h), [ClientMessage::Start]);
    assert!(h.sent().is_empty(), "Space sent something by itself");
}

#[test]
fn t29_tester_space_starts_again_after_the_run_ended() {
    let mut h = connected(LiveState::Setup);
    h.feed(ServerMessage::LiveState {
        at_ns: Ns(0),
        state: LiveState::Ended,
    });
    assert_eq!(space(&h), [ClientMessage::Start]);
}

#[test]
fn t29_tester_space_while_running_or_held_sends_neither_start_nor_stop() {
    for state in [LiveState::Running, LiveState::Held] {
        let mut h = connected(LiveState::Setup);
        h.feed(ServerMessage::LiveState {
            at_ns: Ns(0),
            state,
        });
        let sent = space(&h);
        assert!(
            !sent
                .iter()
                .any(|m| matches!(m, ClientMessage::Start | ClientMessage::Stop)),
            "{state:?}: Space sent {sent:?}"
        );
    }
}
