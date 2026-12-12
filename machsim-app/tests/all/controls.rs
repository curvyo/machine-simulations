//! Criterion 22: keys and buttons become the stream's control messages.

use bevy::prelude::KeyCode;
use machsim_app::camera::View;
use machsim_app::controls::{Intent, SPEED_STEPS, key_intent, messages};
use machsim_core::stream::{ClientMessage, Control, ServerMessage, Source, SpeedFactor};

use crate::support::{Harness, hello, position, recorded_hello, state};

fn speed(factor: Option<f64>) -> ClientMessage {
    ClientMessage::Speed {
        factor: factor.map_or(SpeedFactor::Max, SpeedFactor::Factor),
    }
}

#[test]
fn c22_the_speed_steps_are_the_documented_list() {
    assert_eq!(
        SPEED_STEPS,
        [
            Some(0.1),
            Some(0.25),
            Some(0.5),
            Some(1.0),
            Some(2.0),
            Some(5.0),
            Some(10.0),
            Some(50.0),
            Some(100.0),
            None
        ]
    );
}

#[test]
fn c22_play_pause_restart_and_seek_send_the_messages() {
    let mut h = Harness::new();
    h.feed(recorded_hello());
    h.feed(state(false, SpeedFactor::Factor(1.0), 5_000_000_000));
    let sim = h.sim();
    assert_eq!(messages(sim, Intent::PlayPause), [ClientMessage::Play]);
    assert_eq!(
        messages(sim, Intent::Restart),
        [ClientMessage::Seek { at_ns: 0 }]
    );
    assert_eq!(
        messages(sim, Intent::SeekBy(1.0)),
        [ClientMessage::Seek {
            at_ns: 6_000_000_000
        }]
    );
    assert_eq!(
        messages(sim, Intent::SeekBy(-10.0)),
        [ClientMessage::Seek { at_ns: 0 }],
        "never below 0"
    );
    h.feed(state(true, SpeedFactor::Factor(1.0), 5_000_000_000));
    assert_eq!(messages(h.sim(), Intent::PlayPause), [ClientMessage::Pause]);
    h.feed(ServerMessage::Ended {
        at_ns: machsim_core::Ns(60_000_000_000),
    });
    assert_eq!(
        messages(h.sim(), Intent::PlayPause),
        [ClientMessage::Seek { at_ns: 0 }, ClientMessage::Play],
        "replay"
    );
}

#[test]
fn c22_the_keys_of_the_ux_notes() {
    let key = |code, shift| key_intent(code, shift);
    assert_eq!(key(KeyCode::Space, false), Some(Intent::PlayPause));
    assert_eq!(key(KeyCode::Home, false), Some(Intent::Restart));
    assert_eq!(key(KeyCode::ArrowLeft, false), Some(Intent::SeekBy(-1.0)));
    assert_eq!(key(KeyCode::ArrowRight, false), Some(Intent::SeekBy(1.0)));
    assert_eq!(key(KeyCode::ArrowLeft, true), Some(Intent::SeekBy(-10.0)));
    assert_eq!(key(KeyCode::ArrowRight, true), Some(Intent::SeekBy(10.0)));
    assert_eq!(key(KeyCode::BracketLeft, false), Some(Intent::SpeedDown));
    assert_eq!(key(KeyCode::BracketRight, false), Some(Intent::SpeedUp));
    assert_eq!(key(KeyCode::KeyF, false), Some(Intent::Frame));
    assert_eq!(key(KeyCode::KeyT, false), Some(Intent::ToggleTrail));
    assert_eq!(key(KeyCode::Tab, false), Some(Intent::TogglePanel));
    assert_eq!(key(KeyCode::Digit1, false), Some(Intent::View(View::Front)));
    assert_eq!(key(KeyCode::Digit3, false), Some(Intent::View(View::Side)));
    assert_eq!(key(KeyCode::Digit7, false), Some(Intent::View(View::Top)));
    assert_eq!(
        key(KeyCode::Digit0, false),
        Some(Intent::View(View::Isometric))
    );
    assert_eq!(key(KeyCode::KeyQ, false), None);
}

#[test]
fn c22_brackets_walk_the_speed_list_and_stop_at_both_ends() {
    let mut h = Harness::new();
    h.feed(recorded_hello());
    h.feed(state(false, SpeedFactor::Factor(1.0), 0));
    assert_eq!(messages(h.sim(), Intent::SpeedUp), [speed(Some(2.0))]);
    assert_eq!(messages(h.sim(), Intent::SpeedDown), [speed(Some(0.5))]);

    h.feed(state(false, SpeedFactor::Factor(0.1), 0));
    assert!(
        messages(h.sim(), Intent::SpeedDown).is_empty(),
        "lowest step"
    );
    assert_eq!(messages(h.sim(), Intent::SpeedUp), [speed(Some(0.25))]);

    h.feed(state(false, SpeedFactor::Factor(100.0), 0));
    assert_eq!(messages(h.sim(), Intent::SpeedUp), [speed(None)]);
    h.feed(state(false, SpeedFactor::Max, 0));
    assert!(
        messages(h.sim(), Intent::SpeedUp).is_empty(),
        "max is the top"
    );
    assert_eq!(messages(h.sim(), Intent::SpeedDown), [speed(Some(100.0))]);

    // A speed another client chose lands on the step below or above it.
    h.feed(state(false, SpeedFactor::Factor(3.0), 0));
    assert_eq!(messages(h.sim(), Intent::SpeedUp), [speed(Some(5.0))]);
    assert_eq!(messages(h.sim(), Intent::SpeedDown), [speed(Some(2.0))]);
}

#[test]
fn c22_a_live_run_sends_nothing_for_controls_it_does_not_list() {
    let mut h = Harness::new();
    h.feed(hello(Source::Live, None, &[]));
    for intent in [
        Intent::PlayPause,
        Intent::Restart,
        Intent::SeekBy(1.0),
        Intent::SeekTo(5),
        Intent::SpeedUp,
        Intent::SpeedDown,
        Intent::SpeedStep(2),
    ] {
        assert!(messages(h.sim(), intent).is_empty(), "{intent:?}");
    }
    // Through the whole app: key press, system, outbox.
    h.app
        .world_mut()
        .resource_mut::<machsim_app::controls::Intents>()
        .0
        .extend([Intent::PlayPause, Intent::SpeedUp]);
    h.app.update();
    assert!(h.sent().is_empty());
}

#[test]
fn c22_intents_reach_the_outbox_through_the_app() {
    let mut h = Harness::new();
    h.feed(recorded_hello());
    h.feed(position(1, 0.0, 0.0, 0.0));
    h.app
        .world_mut()
        .resource_mut::<bevy::prelude::ButtonInput<KeyCode>>()
        .press(KeyCode::Space);
    h.app.update();
    assert_eq!(h.sent(), [ClientMessage::Play]);
    // Only controls the source lists are sent: a recorded run without Seek ignores Home.
    let mut limited = Harness::new();
    limited.feed(hello(
        Source::Recorded,
        Some(1),
        &[Control::Play, Control::Pause],
    ));
    limited
        .app
        .world_mut()
        .resource_mut::<machsim_app::controls::Intents>()
        .0
        .push(Intent::Restart);
    limited.app.update();
    assert!(limited.sent().is_empty());
}
