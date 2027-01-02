//! Sends what the client sees while the events of a run are played up to a time.

use crate::changer::Change;
use crate::cut::StockRun;
use crate::stock::{CellRect, Stock};

use super::SAMPLE_NS;
use crate::stream::{ServerMessage, WarningCode};
use crate::{FirmwareEvent, Mm, Ns};

use super::{Last, Playback};

impl Playback {
    pub(super) fn full_grid(&self, at: Ns) -> Option<ServerMessage> {
        // A laser's sheet is a dose map; no heightmap is sent for it (spec qrdr).
        if self.machine.laser().is_some() {
            return None;
        }
        let stock = self.stock()?;
        Some(Playback::delta(stock, stock.full(), at))
    }

    fn delta(stock: &Stock, rect: CellRect, at: Ns) -> ServerMessage {
        ServerMessage::StockDelta {
            at_ns: at,
            i0: rect.i0,
            j0: rect.j0,
            w: rect.w,
            h: rect.h,
            // invariant: the rectangles come from the stock itself and fit its grid.
            heights_um: stock.cells(rect).unwrap_or_default(),
        }
    }

    /// Plays from `now` to `target`: the grid points in between and, per `last`, the end.
    pub(super) fn run_to(
        &mut self,
        target: Ns,
        out_of_travel: bool,
        last: Last,
    ) -> Vec<ServerMessage> {
        let mut out = Vec::new();
        loop {
            let grid = Ns((self.now.0 / SAMPLE_NS + 1) * SAMPLE_NS);
            let busy = self
                .events
                .get(self.next)
                .is_some_and(|event| event.at() <= target);
            let stop = if busy { grid.min(target) } else { target };
            self.apply_until(stop, out_of_travel, &mut out);
            self.now = stop;
            if stop == target && last == Last::Always {
                self.position(true, &mut out);
            } else if stop == grid || (stop == target && last == Last::IfChanged) {
                self.position(false, &mut out);
            }
            if stop >= target {
                return out;
            }
        }
    }

    fn apply_until(&mut self, stop: Ns, out_of_travel: bool, out: &mut Vec<ServerMessage>) {
        while let Some(event) = self.events.get(self.next).cloned()
            && event.at() <= stop
            && !self.blocked(self.next)
        {
            self.announce_changes(event.at(), false, out_of_travel, out);
            let index = self.next;
            self.next += 1;
            if let Some(run) = &mut self.stock
                && self.next > self.stock_next
            {
                // invariant: every step's axes were checked against the machine when the events came in.
                let _ = run.apply(&event);
                self.stock_next = self.next;
            }
            self.announce_event(index, &event, out);
            self.feed_laser(&event, out);
            self.feed_table(out);
            self.feed_homing(&event, out);
            // invariant: every step's axes were checked against the machine when the events came in.
            if let Ok(reports) = self.state.apply(&event)
                && out_of_travel
            {
                out.extend(
                    reports
                        .into_iter()
                        .map(|report| ServerMessage::OutOfTravel {
                            at_ns: report.at,
                            axis: report.axis,
                            position: report.position,
                        }),
                );
            }
        }
        self.announce_changes(stop, true, out_of_travel, out);
    }

    /// The message of one firmware event, and the laser warnings it raises.
    fn announce_event(
        &mut self,
        index: usize,
        event: &FirmwareEvent,
        out: &mut Vec<ServerMessage>,
    ) {
        match *event {
            FirmwareEvent::Spindle { at, on, ccw, s } => out.push(ServerMessage::Spindle {
                at_ns: at,
                on,
                ccw,
                s,
            }),
            FirmwareEvent::Power { at, s, .. } => out.push(ServerMessage::Power {
                at_ns: at,
                s,
                watts: self.machine.laser().map(|laser| laser.watts(s)),
            }),
            FirmwareEvent::Coolant { at, flood, mist } => out.push(ServerMessage::Coolant {
                at_ns: at,
                flood,
                mist,
            }),
            FirmwareEvent::ToolChanged { at, tool } => {
                if self.machine.laser().is_some() {
                    self.warn_once(1, at, out);
                }
                let programmed = self
                    .changes
                    .binary_search_by_key(&index, |change| change.event)
                    .ok()
                    .and_then(|found| self.changes[found].programmed);
                out.push(ServerMessage::Tool {
                    at_ns: at,
                    tool,
                    programmed,
                });
            }
            FirmwareEvent::Probe { at, triggered } => out.push(ServerMessage::Probe {
                at_ns: at,
                triggered,
            }),
            FirmwareEvent::Line { at, line } => {
                if !self.quiet_lines {
                    out.push(ServerMessage::Line { at_ns: at, line });
                }
            }
            FirmwareEvent::Step { at, axes, .. } => {
                if axes.axes().any(|axis| self.machine.is_phantom(axis)) {
                    self.warn_once(0, at, out);
                }
            }
            FirmwareEvent::Alarm { .. }
            | FirmwareEvent::Mounted { .. }
            | FirmwareEvent::Inputs { .. }
            | FirmwareEvent::State { .. }
            | FirmwareEvent::Homed { .. }
            | FirmwareEvent::PowerCut { .. }
            | FirmwareEvent::FaultPoint { .. }
            | FirmwareEvent::Message { .. }
            | FirmwareEvent::Idle { .. } => {}
        }
    }

    /// The laser warning `which` (0 `z_without_axis`, 1 `tool_change_on_laser`), the first time only.
    fn warn_once(&mut self, which: usize, at: Ns, out: &mut Vec<ServerMessage>) {
        if std::mem::replace(&mut self.laser_warned[which], true) {
            return;
        }
        let (code, text) = if which == 0 {
            (
                WarningCode::ZWithoutAxis,
                "The program moves Z, but this laser has no Z axis; Z moves are not shown.",
            )
        } else {
            (
                WarningCode::ToolChangeOnLaser,
                "The program changes the tool, but this machine is a laser; there is no tool to change.",
            )
        };
        out.push(ServerMessage::Warning {
            at_ns: at,
            code,
            text: text.to_owned(),
        });
    }

    /// The changes that begin before `until` (or at it, if `inclusive`): `ToolChange` while playing (none for a change
    /// without a wait), and each change's warnings the first time the playback passes it.
    fn announce_changes(
        &mut self,
        until: Ns,
        inclusive: bool,
        playing: bool,
        out: &mut Vec<ServerMessage>,
    ) {
        while let Some(change) = self.changes.get(self.change_next)
            && (change.at < until || (inclusive && change.at == until))
            && !self.change_blocked(self.change_next)
        {
            if playing && change.duration > Ns(0) {
                out.push(tool_change(change, change.at));
            }
            if self.change_next >= self.warned {
                out.extend(
                    change
                        .warnings
                        .iter()
                        .map(|warning| ServerMessage::Warning {
                            at_ns: change.at,
                            code: warning.code,
                            text: warning.text.clone(),
                        }),
                );
                self.warned = self.change_next + 1;
            }
            self.change_next += 1;
        }
    }

    /// A `Position` (unless nothing moved and `force` is off), then a `StockDelta` if cells changed since the last one.
    fn position(&mut self, force: bool, out: &mut Vec<ServerMessage>) {
        let changed = self
            .stock
            .as_mut()
            .map_or(CellRect::EMPTY, StockRun::take_changes);
        let now = (self.state.steps().to_vec(), self.state.lost().to_vec());
        if !force && changed.is_empty() && self.sent.as_ref() == Some(&now) {
            self.dose_messages(false, out);
            return;
        }
        self.sent = Some(now);
        let position = self.state.position();
        let axis = |index: usize| position.get(index).copied().unwrap_or(Mm(0.0));
        out.push(ServerMessage::Position {
            at_ns: self.now,
            x: axis(0),
            y: axis(1),
            z: axis(2),
        });
        if let Some(stock) = self.stock()
            && !changed.is_empty()
        {
            out.push(Playback::delta(stock, changed, self.now));
        }
        self.dose_messages(force, out);
    }
}

/// `ToolChange` for `change`, seen from `at` (its start, or later with the remaining time).
fn tool_change(change: &Change, at: Ns) -> ServerMessage {
    ServerMessage::ToolChange {
        at_ns: at,
        from: change.from,
        to: change.to,
        slot: change.slot,
        duration_ns: Ns(change.end().0.saturating_sub(at.0)),
        programmed: change.programmed,
    }
}

/// `ToolChange` with the remaining time if the machine waits for a change at `at`.
pub(super) fn running_change(changes: &[Change], at: Ns) -> Option<ServerMessage> {
    changes
        .iter()
        .find(|change| change.is_running_at(at))
        .map(|change| tool_change(change, at))
}
