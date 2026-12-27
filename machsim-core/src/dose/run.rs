//! Firmware events to dose, power meter and warnings (spec qrdr parts C and D).
//!
//! Counted time (ADR dnm7): only the time between two consecutive step-clock events (`S` or `Q`) of one busy stretch
//! counts, at the power in effect at its start. An `M` event or an idle marker ends the stretch, because those carry the
//! host's clock; the time after one of them never counts. Only an `M` event can raise `beam_on_still`: a program that ends
//! lit in `M3` waits for the sender with the beam still on (criterion 31 says criteria 19, 22 and 26 give none), so an idle
//! marker alone is no sign of a burning spot. Every counted interval deposits its energy along the path the
//! steps took in it.

use std::collections::BTreeMap;

use super::map::DoseMap;
use super::meter::{Meter, MeterRow, Rect};
use super::sheet::LaserSheet;
use super::warning::{LaserWarning, LaserWarningKind};
use crate::stock::CellRect;
use crate::{FirmwareEvent, Joules, LaserSpec, Machine, Mm, Mm2, Ns, SpindleS, Watts};

/// A position this far (mm) outside the sheet is still on it.
const EDGE_TOLERANCE: f64 = 1e-6;
const NANOS: f64 = 1e9;

/// The previous step-clock event of the stretch: when, and where the head was.
#[derive(Clone, Copy, Debug)]
struct Prev {
    at: Ns,
    pos: [f64; 2],
}

/// A laser machine running the events of one run on a sheet (or on no sheet: then only the meter and the warnings that
/// need none).
#[derive(Clone, Debug)]
pub struct LaserRun {
    laser: LaserSpec,
    per_mm: [f64; 2],
    /// Where the head stands at power-on (mm).
    start: [f64; 2],
    steps: [i64; 2],
    on: bool,
    s: SpindleS,
    flood: bool,
    prev: Option<Prev>,
    /// Counts up at every end of a stretch; a warning is raised once per stretch.
    stretch: u32,
    moved: bool,
    last_step: Ns,
    warned: [Option<u32>; 3],
    sheet: Option<LaserSheet>,
    map: Option<DoseMap>,
    time: BTreeMap<SpindleS, u64>,
    beam_ns: u64,
    travel: Option<[f64; 4]>,
    warnings: Vec<LaserWarning>,
}

impl LaserRun {
    /// A run on `machine` (a laser) over `sheet`; `None` for a mill.
    #[must_use]
    pub fn new(machine: &Machine, sheet: Option<LaserSheet>) -> Option<LaserRun> {
        let laser = machine.laser()?.clone();
        let per_mm = [0_u8, 1].map(|axis| {
            machine
                .axis(crate::Axis(axis))
                .map_or(1.0, |config| config.steps_per_mm.0)
        });
        let start = [0_u8, 1].map(|axis| machine.start(crate::Axis(axis)).0);
        Some(LaserRun {
            laser,
            per_mm,
            start,
            steps: [0; 2],
            on: false,
            s: SpindleS(0),
            flood: false,
            prev: None,
            stretch: 0,
            moved: false,
            last_step: Ns(0),
            warned: [None; 3],
            map: sheet.as_ref().map(DoseMap::new),
            sheet,
            time: BTreeMap::new(),
            beam_ns: 0,
            travel: None,
            warnings: Vec::new(),
        })
    }

    /// The dose map, if the run has a sheet.
    #[must_use]
    pub fn map(&self) -> Option<&DoseMap> {
        self.map.as_ref()
    }

    /// The sheet.
    #[must_use]
    pub fn sheet(&self) -> Option<&LaserSheet> {
        self.sheet.as_ref()
    }

    /// The cells changed since the last call.
    pub fn take_changes(&mut self) -> CellRect {
        self.map
            .as_mut()
            .map_or(CellRect::EMPTY, DoseMap::take_changes)
    }

    /// Every warning so far, in the order they arose.
    #[must_use]
    pub fn warnings(&self) -> &[LaserWarning] {
        &self.warnings
    }

    fn position(&self) -> [f64; 2] {
        // Step counts are far below 2^53.
        #[allow(clippy::cast_precision_loss)]
        [
            self.start[0] + self.steps[0] as f64 / self.per_mm[0],
            self.start[1] + self.steps[1] as f64 / self.per_mm[1],
        ]
    }

    fn beam(&self) -> bool {
        LaserSpec::beam_on(self.on, self.s)
    }

    /// Applies one event.
    pub fn apply(&mut self, event: &FirmwareEvent) {
        match *event {
            FirmwareEvent::Step { at, axes, negative } => {
                for axis in axes.axes() {
                    if let Some(count) = self.steps.get_mut(usize::from(axis.0)) {
                        *count += if negative.contains(axis) { -1 } else { 1 };
                    }
                }
                self.last_step = at;
                self.moved = true;
                if !self.beam() {
                    self.reach();
                }
                self.tick(at);
            }
            FirmwareEvent::Power { at, s, .. } => {
                self.tick(at);
                self.s = s;
            }
            FirmwareEvent::Spindle { on, s, .. } => {
                self.warn_still(on, s);
                self.on = on;
                self.s = s;
                self.end_stretch();
            }
            FirmwareEvent::Idle { .. } => {
                // Ends the counted stretch; the motion before it is still "motion that ended lit" for the next `M`.
                self.prev = None;
                self.stretch += 1;
            }
            FirmwareEvent::Coolant { flood, .. } => self.flood = flood,
            FirmwareEvent::ToolChanged { .. }
            | FirmwareEvent::Mounted { .. }
            | FirmwareEvent::Probe { .. }
            | FirmwareEvent::Line { .. }
            | FirmwareEvent::Alarm { .. }
            | FirmwareEvent::Inputs { .. }
            | FirmwareEvent::State { .. }
            | FirmwareEvent::Homed { .. }
            | FirmwareEvent::PowerCut { .. }
            | FirmwareEvent::FaultPoint { .. }
            | FirmwareEvent::Message { .. } => {}
        }
    }

    fn end_stretch(&mut self) {
        self.prev = None;
        self.moved = false;
        self.stretch += 1;
    }

    /// The head reached its position with the beam off: the travel box grows.
    fn reach(&mut self) {
        let [x, y] = self.position();
        self.travel = Some(self.travel.map_or([x, y, x, y], |t| {
            [t[0].min(x), t[1].min(y), t[2].max(x), t[3].max(y)]
        }));
    }

    /// A step-clock event at `at`: the time since the previous one counts at the power in effect, along the path.
    fn tick(&mut self, at: Ns) {
        let here = self.position();
        if let Some(prev) = self.prev
            && at.0 > prev.at.0
            && self.beam()
        {
            self.burn(prev, at, here);
        }
        self.prev = Some(Prev { at, pos: here });
    }

    fn burn(&mut self, prev: Prev, at: Ns, here: [f64; 2]) {
        let nanos = at.0 - prev.at.0;
        *self.time.entry(self.s).or_default() += nanos;
        self.beam_ns += nanos;
        // Counted times are far below 2^53 ns.
        #[allow(clippy::cast_precision_loss)]
        let joules = self.laser.watts(self.s).0 * nanos as f64 / NANOS;
        if self.outside(here) {
            self.warn(LaserWarningKind::BeamOutsideSheet, 1, here, None);
        }
        let kerf = self.sheet.as_ref().map(|sheet| sheet.laser().kerf.0);
        if let (Some(map), Some(kerf)) = (&mut self.map, kerf)
            && map
                .deposit(prev.pos.map(Mm), here.map(Mm), Joules(joules), Mm(kerf))
                .newly_cut
            && self.laser.air_assist
            && !self.flood
        {
            self.warn(LaserWarningKind::CutWithoutAir, 2, here, None);
        }
    }

    fn outside(&self, at: [f64; 2]) -> bool {
        self.sheet.as_ref().is_some_and(|sheet| {
            let b = sheet.bounds();
            at[0] < b.x0.0 - EDGE_TOLERANCE
                || at[0] > b.x1.0 + EDGE_TOLERANCE
                || at[1] < b.y0.0 - EDGE_TOLERANCE
                || at[1] > b.y1.0 + EDGE_TOLERANCE
        })
    }

    /// `beam_on_still` at an `M` event (`on` and `s` are its values): power that comes while nothing moves, or motion that
    /// ends with the beam lit.
    fn warn_still(&mut self, on: bool, s: SpindleS) {
        let power_now = LaserSpec::beam_on(on, s);
        let lit_after_motion = self.moved && self.beam();
        let s = if power_now { s } else { self.s };
        if power_now || lit_after_motion {
            self.warn(LaserWarningKind::BeamOnStill, 0, self.position(), Some(s));
        }
    }

    fn warn(&mut self, kind: LaserWarningKind, slot: usize, at: [f64; 2], s: Option<SpindleS>) {
        if self.warned[slot] == Some(self.stretch) {
            return;
        }
        self.warned[slot] = Some(self.stretch);
        self.warnings.push(LaserWarning {
            kind,
            at: self.last_step,
            x: Mm(at[0]),
            y: Mm(at[1]),
            s,
        });
    }

    /// The power meter as the run stands.
    #[must_use]
    pub fn meter(&self) -> Meter {
        let by_s: Vec<MeterRow> = self
            .time
            .iter()
            .map(|(s, nanos)| {
                let watts = self.laser.watts(*s);
                // Counted times are far below 2^53 ns.
                #[allow(clippy::cast_precision_loss)]
                let energy = watts.0 * *nanos as f64 / NANOS;
                MeterRow {
                    s: *s,
                    watts: Watts(watts.0),
                    time_ns: Ns(*nanos),
                    energy_j: Joules(energy),
                }
            })
            .collect();
        Meter {
            beam_ns: Ns(self.beam_ns),
            energy_j: Joules(by_s.iter().map(|row| row.energy_j.0).sum()),
            by_s,
            travel: self.travel.map(|[x0, y0, x1, y1]| Rect {
                x0: Mm(x0),
                y0: Mm(y0),
                x1: Mm(x1),
                y1: Mm(y1),
            }),
            marked: self.map.as_ref().and_then(DoseMap::marked),
            cut_area_mm2: self.map.as_ref().map_or(Mm2(0.0), DoseMap::cut_area),
        }
    }
}
