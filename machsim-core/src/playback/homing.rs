//! The switches and the homing state of a playback: the messages follow the events (spec anjs part A1).

use crate::homing::HomingRun;
use crate::stream::ServerMessage;
use crate::{FirmwareEvent, Ns};

use super::Playback;

impl Playback {
    /// Feeds the event just applied to the switch and homing state and sends what it makes.
    pub(super) fn feed_homing(&mut self, event: &FirmwareEvent, out: &mut Vec<ServerMessage>) {
        if self.next <= self.homing_next {
            return;
        }
        out.extend(self.homing.apply(event));
        self.homing_next = self.next;
    }

    /// A seek: the state starts again, and the replay up to the target sends its messages. A machine that powers on
    /// standing on a switch is told so first.
    pub(super) fn reset_homing(&mut self) -> Vec<ServerMessage> {
        self.homing = HomingRun::new(&self.machine);
        self.homing_next = 0;
        self.homing.snapshot(Ns(0))
    }

    /// A late live client: `history` goes into the state at once, and the client is told the state the history ends in.
    pub(super) fn catch_up_homing(&mut self, history: &[FirmwareEvent]) -> Vec<ServerMessage> {
        for event in history {
            // Messages of the past are not sent; the snapshot tells where the state stands.
            drop(self.homing.apply(event));
        }
        self.homing_next = self.events.len() + history.len();
        let at = history.last().map_or(Ns(0), FirmwareEvent::at);
        self.homing.snapshot(at)
    }
}
