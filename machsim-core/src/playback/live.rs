//! Feeds the events of a live run to the clients that follow it.

use crate::ToolNumber;
use crate::changer::Intervention;
use crate::stream::ServerMessage;
use crate::{FirmwareEvent, Ns};

use super::run::running_change;
use super::{Last, Playback, PlaybackError, check};

impl Playback {
    /// A late client of a live run: feeds `history` (the events the next [`Playback::push`] brings) into the stock
    /// at once and returns the whole grid as one `StockDelta`; the push then sends positions without deltas.
    pub fn catch_up_stock(&mut self, history: &[FirmwareEvent]) -> Vec<ServerMessage> {
        self.catch_up_stock_with(history, &[])
    }

    /// [`Playback::catch_up_stock`] for a history with the decisions `steps` of the customer at its holds (an index is
    /// the first event after the decision).
    pub fn catch_up_stock_with(
        &mut self,
        history: &[FirmwareEvent],
        steps: &[(usize, Intervention)],
    ) -> Vec<ServerMessage> {
        // The push that follows sends `history` through the timeline; a copy of it delays the events alike here.
        let (history, _) = self.timeline.clone().rebase_with(history, steps);
        let mut dose = self.catch_up_laser(&history);
        dose.extend(self.catch_up_table(&history));
        dose.extend(self.catch_up_homing(&history));
        let Some(run) = &mut self.stock else {
            return dose;
        };
        // invariant: the live feed checks every event against the machine before it is pushed; a bad event here
        // is refused by that push as well.
        let _ = run.feed(&history);
        run.take_changes();
        self.stock_next = self.events.len() + history.len();
        let at = history.last().map_or(self.now, FirmwareEvent::at);
        let mut out: Vec<ServerMessage> = self.full_grid(at).into_iter().collect();
        out.append(&mut dose);
        out
    }

    /// A late client of a live run: `Reset` at the time `history` reaches, the stock so far as one whole grid
    /// ([`Playback::catch_up_stock`]) and, if the machine waits for a tool change then, that `ToolChange` with the
    /// remaining time. Nothing for an empty history.
    pub fn late_join(&mut self, history: &[FirmwareEvent]) -> Vec<ServerMessage> {
        self.late_join_with(history, &[])
    }

    /// [`Playback::late_join`] for a history with the decisions `steps` of the customer at its holds.
    pub fn late_join_with(
        &mut self,
        history: &[FirmwareEvent],
        steps: &[(usize, Intervention)],
    ) -> Vec<ServerMessage> {
        let (events, changes) = self.timeline.clone().rebase_with(history, steps);
        let Some(at) = events.last().map(FirmwareEvent::at) else {
            return Vec::new();
        };
        self.catching_up = true;
        let mut out = vec![ServerMessage::Reset { at_ns: at }];
        out.extend(self.catch_up_stock_with(history, steps));
        out.extend(running_change(&changes, at));
        out
    }

    /// Feeds events of a live run (time order, equal times allowed).
    ///
    /// # Errors
    /// [`PlaybackError`] for an event that does not fit the machine or is out of order; nothing is taken then.
    pub fn push(&mut self, events: &[FirmwareEvent]) -> Result<Vec<ServerMessage>, PlaybackError> {
        let Some(last) = events.last() else {
            return Ok(Vec::new());
        };
        let mut previous = self.raw_last;
        for event in events {
            if previous.is_some_and(|previous| event.at() < previous) {
                return Err(PlaybackError::OutOfOrder);
            }
            previous = Some(event.at());
        }
        check(&self.machine, events)?;
        self.raw_last = Some(last.at());
        for event in events {
            self.timeline
                .push(event, &mut self.events, &mut self.changes);
        }
        let target = self.events.last().map_or(self.now, FirmwareEvent::at);
        // A late client gets the path so far and then one `Line` for all of it, not one per line it passed.
        self.quiet_lines = self.catching_up;
        let mut out = self.run_to(target, true, Last::IfChanged);
        if self.catching_up {
            self.quiet_lines = false;
            self.catching_up = false;
            if self.sends_lines() {
                out.push(self.line_message(self.now));
            }
        }
        Ok(out)
    }

    /// The customer decided at a hold (live run): the mount table changes, or a tool is put in by hand, which is a change
    /// at the end of the events so far.
    pub fn intervene(&mut self, step: &Intervention) -> Vec<ServerMessage> {
        if let Intervention::Mounts(mounts) = step {
            self.plan.mounts.clone_from(mounts);
        }
        self.timeline
            .intervene(step, &mut self.events, &mut self.changes);
        let target = self.events.last().map_or(self.now, FirmwareEvent::at);
        self.run_to(target, true, Last::IfChanged)
    }

    /// The tool in the spindle after `history` and the decisions `steps` of the customer, from the start of the run.
    #[must_use]
    pub fn tool_after(
        &self,
        history: &[FirmwareEvent],
        steps: &[(usize, Intervention)],
    ) -> Option<ToolNumber> {
        let (_, _, timeline) = self.timeline.clone().replay(history, steps);
        timeline.current()
    }

    /// A live run starts over, or its job changed in Setup: `Reset` at 0 and the whole uncut grid (spec hzak, part B).
    #[must_use]
    pub fn setup_messages(&mut self) -> Vec<ServerMessage> {
        let mut out = vec![ServerMessage::Reset { at_ns: Ns(0) }];
        out.extend(self.full_grid(Ns(0)));
        out.extend(self.full_dose(Ns(0)));
        out
    }

    /// The live run is over: `Ended` once.
    pub fn end_live(&mut self) -> Vec<ServerMessage> {
        if self.ended {
            return Vec::new();
        }
        self.ended = true;
        vec![ServerMessage::Ended { at_ns: self.now }]
    }
}
