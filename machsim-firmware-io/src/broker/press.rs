//! The `input` fault at a line of the sender: the line waits until the tap has pressed the input (spec anjs part B, ADR f8dh).
//!
//! The broker keeps the line back, sends the tap `input <pin> <level> <n> [<ticks>]` once the lines before it are answered, and
//! lets the line go on when the tap says `pressed`. The tap presses only when the machine is at rest and writes `pressed`, not
//! `ack`: it answers its other commands at once, so an `ack` can come first and would pass for the answer.

use serde_json::json;

use super::Shared;
use machsim_core::fault::{Level, seconds_of};
use machsim_core::pin::Pin;

/// The dump's `detail` of an `input` fault.
pub(super) fn input_detail(pin: Pin, level: Level, duration: Option<u64>) -> serde_json::Value {
    let mut detail = json!({ "pin": pin.name(), "level": level.word() });
    if let Some(ticks) = duration {
        detail["duration"] = json!(seconds_of(ticks));
    }
    detail
}

/// An `input` fault at a line of the sender (spec anjs part B): the line is held until the lines before it are answered, the
/// tap has found the machine at rest and pressed the input.
#[derive(Clone, Copy, Debug)]
pub(super) struct Press {
    pub(super) index: usize,
    pub(super) pin: Pin,
    pub(super) level: Level,
    pub(super) duration: Option<u64>,
    /// The command is with the tap.
    sent: bool,
}

impl Press {
    pub(super) fn new(index: usize, pin: Pin, level: Level, duration: Option<u64>) -> Press {
        Press {
            index,
            pin,
            level,
            duration,
            sent: false,
        }
    }

    /// Whether the command is with the tap, so that a `pressed` line is its answer.
    pub(super) fn is_sent(self) -> bool {
        self.sent
    }

    /// The command for the tap. The `duration` rides along: the tap sets the timer while the clock stands at the press, so
    /// the input goes back exactly that many ticks later, not when a later `timer` command happens to arrive.
    fn command(self) -> String {
        let ticks = self
            .duration
            .map_or_else(String::new, |ticks| format!(" {ticks}"));
        format!(
            "input {} {} {}{ticks}",
            self.pin.name(),
            self.level.word(),
            self.index
        )
    }
}

impl Shared {
    /// The line that waits for an `input` fault goes to the tap once every line before it is answered: the tap then waits for
    /// the machine to be at rest, presses the input and says `pressed` (spec anjs part B).
    pub(super) fn send_press_when_ready(&self) {
        let mut state = self.lock();
        // Lines owed an answer hold the press back, but not the lines held behind an open door: nothing answers them.
        let ready = (state.outstanding == 0 || state.points.door_blocks)
            && state.swallow == 0
            && state.capture.is_none();
        let Some(press) = state.points.press.filter(|press| ready && !press.is_sent()) else {
            return;
        };
        if press.duration.is_some() {
            // The tap stops `duration` ticks after the press, on its own clock: the input goes back there.
            state
                .points
                .switch_back
                .push((press.index, press.pin, press.level != Level::On));
        }
        if let Some(sent) = state.points.press.as_mut() {
            sent.sent = true;
        }
        self.command(&press.command());
    }

    /// The tap pressed the input of the line that waited: the line goes on (the caller releases it).
    pub(super) fn pressed(&self) {
        let mut state = self.lock();
        let Some(press) = state.points.pressed.take() else {
            return;
        };
        state.points.input_set(press.pin, press.level == Level::On);
    }
}

#[cfg(test)]
mod tests {
    use super::super::points::{Marker, marker_of};
    use super::super::state::State;
    use super::super::wire::Wait;
    use super::*;
    use machsim_core::fault::{Fault, FaultKind, Level, Schedule, Trigger};

    fn state_with_faults(kinds: Vec<FaultKind>) -> State {
        let faults = kinds
            .into_iter()
            .enumerate()
            .map(|(index, kind)| Fault {
                id: format!("fault-{index}"),
                kind,
                trigger: Trigger::Line(99),
            })
            .collect();
        State {
            owner: Some(1),
            faults: Schedule::new(faults),
            ..State::default()
        }
    }

    fn press_state() -> State {
        let mut state = state_with_faults(vec![FaultKind::Input {
            pin: Pin::Door,
            level: Level::On,
            duration: None,
        }]);
        let mut press = Press::new(0, Pin::Door, Level::On, None);
        press.sent = true;
        state.points.press = Some(press);
        state.wire.welcome_wait = Some(Wait::for_input());
        state
    }

    #[test]
    fn the_ack_of_a_later_command_is_not_the_answer_to_a_held_input_line() {
        // The tap answers an `arm` at once, but the press only when the machine is at rest: the `ack` comes first.
        let mut state = press_state();
        let mut out = Vec::new();
        state.line_done(b"\x01machsim-tap ack\r\n", 0, &mut out);
        assert!(state.points.press.is_some(), "the press is still waiting");
        assert!(state.points.pressed.is_none() && state.points.markers.is_empty());
        assert!(
            state
                .wire
                .welcome_wait
                .as_ref()
                .is_some_and(|w| !w.welcomed)
        );
        state.line_done(b"\x01machsim-tap pressed\r\n", 0, &mut out);
        assert!(state.points.press.is_none() && state.points.pressed.is_some());
        assert_eq!(state.points.markers, [Marker::Pressed]);
        assert!(state.wire.welcome_wait.as_ref().is_some_and(|w| w.welcomed));
    }

    #[test]
    fn a_pressed_line_without_a_command_sent_is_ignored() {
        let mut state = press_state();
        state.points.press.as_mut().unwrap().sent = false;
        let mut out = Vec::new();
        state.line_done(b"\x01machsim-tap pressed\r\n", 0, &mut out);
        assert!(state.points.press.is_some() && state.points.markers.is_empty());
    }

    #[test]
    fn the_press_command_carries_its_duration_for_the_tap_to_time_at_the_press() {
        assert_eq!(
            Press::new(3, Pin::Door, Level::On, Some(160_000)).command(),
            "input door on 3 160000"
        );
        assert_eq!(
            Press::new(3, Pin::Estop, Level::Off, None).command(),
            "input estop off 3"
        );
        assert_eq!(marker_of("\x01machsim-tap pressed"), Some(Marker::Pressed));
    }

    /// Spec zr2q part A-ii: the probe is forced with the same command as a control input, with its third level.
    #[test]
    fn the_probe_is_forced_with_the_pipe_command_of_a_control_input() {
        for (level, word) in [
            (Level::On, "on"),
            (Level::Off, "off"),
            (Level::Auto, "auto"),
        ] {
            assert_eq!(
                Press::new(5, Pin::Probe, level, None).command(),
                format!("input probe {word} 5")
            );
        }
        let detail = input_detail(Pin::Probe, Level::Auto, None);
        assert_eq!(detail, json!({ "pin": "probe", "level": "auto" }));
    }

    /// A forced probe is no door: it does not start the wait behind a door, and a press of it sets nothing a `duration` would
    /// have to undo.
    #[test]
    fn a_forced_probe_does_not_touch_the_door_wait() {
        let mut state = state_with_faults(Vec::new());
        state.points.input_set(Pin::Probe, true);
        assert!(!state.points.door_open && !state.points.door_blocks);
        assert!(state.points.switch_back.is_empty());
    }

    #[test]
    fn a_door_that_is_still_open_keeps_the_wait_behind_it_through_a_cycle_start_and_a_reset() {
        let mut state = state_with_faults(Vec::new());
        state.points.input_set(Pin::Door, true);
        state.count(b"~");
        assert!(
            state.points.door_blocks,
            "the firmware ignores the cycle start"
        );
        state.soft_reset();
        assert!(
            state.points.door_blocks,
            "it is behind the door again after a reset"
        );
        state.points.input_set(Pin::Door, false);
        assert!(
            state.points.door_blocks,
            "closing the door does not resume: the cycle start does"
        );
        state.count(b"~");
        assert!(!state.points.door_blocks);
    }
}
