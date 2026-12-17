//! The laser's side of a playback: the dose map, the meter and the warnings follow the events (spec qrdr parts C and D).

use crate::dose::{LaserRun, LaserSheet};
use crate::stock::CellRect;
use crate::stream::{ServerMessage, WarningCode};
use crate::{FirmwareEvent, Ns};

use super::Playback;

/// The meter is sent at most this often in simulated time (250 ms), and always at a seek, at the end and for a late client.
const METER_EVERY_NS: u64 = 250_000_000;
/// A `DoseDelta` carries at most this many cells; a larger rectangle goes in bands of rows.
const BAND_CELLS: usize = 262_144;

impl Playback {
    /// The same playback with a laser's sheet (call after `with_cutting`, before `begin`); a mill ignores it.
    #[must_use]
    pub fn with_sheet(mut self, sheet: Option<LaserSheet>) -> Playback {
        self.laser = LaserRun::new(&self.machine, sheet);
        self.laser_start.clone_from(&self.laser);
        self.laser_next = 0;
        self
    }

    /// The laser run as it stands, if the machine is a laser.
    #[must_use]
    pub fn laser(&self) -> Option<&LaserRun> {
        self.laser.as_ref()
    }

    /// Feeds one event to the laser and sends the warnings it raised.
    pub(super) fn feed_laser(&mut self, event: &FirmwareEvent, out: &mut Vec<ServerMessage>) {
        let Some(run) = &mut self.laser else { return };
        if self.next <= self.laser_next {
            return;
        }
        run.apply(event);
        self.laser_next = self.next;
        self.send_warnings(out);
    }

    fn send_warnings(&mut self, out: &mut Vec<ServerMessage>) {
        let Some(run) = &self.laser else { return };
        let found = run.warnings();
        out.extend(
            found
                .iter()
                .skip(self.dose_warned)
                .map(|warning| ServerMessage::Warning {
                    at_ns: warning.at,
                    code: WarningCode::from(warning.kind),
                    text: warning.text(),
                }),
        );
        self.dose_warned = self.dose_warned.max(found.len());
    }

    /// The changed cells and, now and then, the meter.
    pub(super) fn dose_messages(&mut self, force: bool, out: &mut Vec<ServerMessage>) {
        let now = self.now;
        let Some(run) = &mut self.laser else { return };
        let changed = run.take_changes();
        if let Some(map) = run.map()
            && let Some(values) = map.cells(changed)
            && !changed.is_empty()
        {
            out.extend(bands(now, changed, &values));
        }
        let due = force
            || self
                .meter_sent
                .as_ref()
                .is_none_or(|(at, _)| now.0 >= at.0 + METER_EVERY_NS);
        if due {
            let meter = run.meter();
            if self
                .meter_sent
                .as_ref()
                .is_none_or(|(_, sent)| *sent != meter)
            {
                out.push(ServerMessage::Meter {
                    at_ns: now,
                    meter: meter.clone(),
                });
                self.meter_sent = Some((now, meter));
            }
        }
    }

    /// The whole dose map so far (the rectangle that ever got dose) and the meter.
    pub(super) fn full_dose(&mut self, at: Ns) -> Vec<ServerMessage> {
        let Some(run) = &self.laser else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(map) = run.map() {
            let rect = map.touched();
            if let Some(values) = map.cells(rect)
                && !rect.is_empty()
            {
                out.extend(bands(at, rect, &values));
            }
        }
        let meter = run.meter();
        out.push(ServerMessage::Meter {
            at_ns: at,
            meter: meter.clone(),
        });
        self.meter_sent = Some((at, meter));
        out
    }

    /// A seek: the laser is replayed from the start to `target`, and the client gets the whole dose map.
    pub(super) fn seek_laser(&mut self, target: Ns) -> Vec<ServerMessage> {
        let Some(start) = &self.laser_start else {
            return Vec::new();
        };
        let mut run = start.clone();
        let count = self.events.partition_point(|event| event.at() <= target);
        for event in &self.events[..count] {
            run.apply(event);
        }
        run.take_changes();
        self.laser = Some(run);
        self.laser_next = count;
        let mut out = Vec::new();
        self.send_warnings(&mut out);
        out.extend(self.full_dose(target));
        out
    }

    /// A late live client: `history` goes into the laser at once; the client gets the dose map so far.
    pub(super) fn catch_up_laser(&mut self, history: &[FirmwareEvent]) -> Vec<ServerMessage> {
        let Some(run) = &mut self.laser else {
            return Vec::new();
        };
        for event in history {
            run.apply(event);
        }
        run.take_changes();
        self.laser_next = self.events.len() + history.len();
        let at = history.last().map_or(self.now, FirmwareEvent::at);
        let mut out = Vec::new();
        self.send_warnings(&mut out);
        out.extend(self.full_dose(at));
        out
    }
}

/// `values` of `rect` as `DoseDelta` messages of whole rows, at most [`BAND_CELLS`] cells each.
fn bands(at: Ns, rect: CellRect, values: &[u32]) -> Vec<ServerMessage> {
    let width = rect.w as usize;
    let rows = (BAND_CELLS / width.max(1)).max(1);
    values
        .chunks(rows * width)
        .enumerate()
        .map(|(band, chunk)| ServerMessage::DoseDelta {
            at_ns: at,
            i0: rect.i0,
            // invariant: the band index times the rows is inside the rectangle's rows, so it fits `u32`.
            j0: rect.j0 + u32::try_from(band * rows).unwrap_or(0),
            w: rect.w,
            h: u32::try_from(chunk.len() / width.max(1)).unwrap_or(0),
            ujmm2: chunk.to_vec(),
        })
        .collect()
}
