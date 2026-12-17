//! The laser's side of the folded stream: the dose map the sheet is drawn from, and the beam-off path (spec qrdr parts C and D).
//!
//! The app holds no dose logic: it stores the values the server sends and remembers which cells changed since the sheet's
//! textures followed them.

use bevy::log::warn;
use bevy::math::Vec3;
use bevy::prelude::Resource;
use machsim_core::dose::{DoseMap, LaserSheet};
use machsim_core::stock::CellRect;
use machsim_core::stream::ServerMessage;

use crate::laser_head;
use crate::model::Sim;

/// The beam-off path keeps at most this many points.
const TRAVEL_CAP: usize = 200_000;
/// The beam-off lines lie this far (mm) above the sheet's top, so that they do not sink into it.
const LINE_LIFT: f32 = 0.2;

/// The received sheet and the beam-off path.
#[derive(Resource, Debug, Default)]
pub struct LaserView {
    /// The sheet, when the run has one.
    pub sheet: Option<LaserSheet>,
    /// The dose map as received.
    pub map: Option<DoseMap>,
    /// Cells changed since the textures followed.
    pub dirty: CellRect,
    /// A new sheet arrived (or the map was cleared): the textures are made anew.
    pub rebuild: bool,
    /// Runs of positions the head took with the beam off, oldest first.
    pub travel: Vec<Vec<Vec3>>,
    points: usize,
    last: Option<Vec3>,
}

impl LaserView {
    /// Folds one stream message (a `Position` is followed by [`LaserView::follow`] once the state has it).
    pub fn apply(&mut self, message: &ServerMessage) {
        match message {
            ServerMessage::Hello { sheet, .. } => {
                self.sheet = sheet
                    .as_ref()
                    .and_then(machsim_core::dose::SheetInfo::sheet);
                if sheet.is_some() && self.sheet.is_none() {
                    warn!("ignored a sheet that does not make its grid");
                }
                self.clear();
            }
            ServerMessage::Reset { .. } => self.clear(),
            ServerMessage::DoseDelta {
                i0,
                j0,
                w,
                h,
                ujmm2,
                ..
            } => {
                let rect = CellRect {
                    i0: *i0,
                    j0: *j0,
                    w: *w,
                    h: *h,
                };
                if self
                    .map
                    .as_mut()
                    .is_some_and(|map| map.set_cells(rect, ujmm2))
                {
                    self.dirty = self.dirty.union(rect);
                } else {
                    warn!("ignored a DoseDelta {w} x {h} at ({i0}, {j0}) outside the sheet");
                }
            }
            _ => {}
        }
    }

    fn clear(&mut self) {
        self.map = self.sheet.as_ref().map(DoseMap::new);
        self.dirty = self.map.as_ref().map_or(CellRect::EMPTY, DoseMap::full);
        self.rebuild = true;
        self.travel.clear();
        self.points = 0;
        self.last = None;
    }

    /// A position sample: the way from the last one is travel when the beam is off now.
    pub fn follow(&mut self, sim: &Sim) {
        if !laser_head::is_laser(sim) {
            return;
        }
        let top = self
            .sheet
            .as_ref()
            .map_or(0.0, |sheet| top_of(sheet) + LINE_LIFT);
        let here = Vec3::new(sim.position.x, sim.position.y, top);
        let before = self.last.replace(here);
        if laser_head::beam_strength(sim) > 0.0 {
            // Beam-on motion is not a line: the dose shows it. The next run starts fresh.
            if let Some(run) = self.travel.last_mut()
                && !run.is_empty()
            {
                self.travel.push(Vec::new());
            }
            return;
        }
        let Some(before) = before else { return };
        if before.distance(here) <= 1e-6 {
            return;
        }
        match self.travel.last_mut() {
            Some(run) if !run.is_empty() => run.push(here),
            Some(run) => run.extend([before, here]),
            None => self.travel.push(vec![before, here]),
        }
        self.points += 1;
        if self.points > TRAVEL_CAP {
            self.travel.remove(0);
            self.points = self.travel.iter().map(Vec::len).sum();
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
fn top_of(sheet: &LaserSheet) -> f32 {
    sheet.bounds().top_z.0 as f32
}
