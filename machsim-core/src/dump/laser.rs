//! The dump's `laser` key (spec qrdr part C, #56 point 4): the power meter of a laser run, `null` for a mill.

use serde::Serialize;

use crate::dose::{LaserRun, LaserSheet, Meter, Rect};
use crate::{FirmwareEvent, Machine};

/// A number rounded to 0.001, never a negative zero.
fn r3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0 + 0.0
}

#[derive(Serialize)]
struct BoxOut {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl From<Rect> for BoxOut {
    fn from(rect: Rect) -> Self {
        BoxOut {
            x0: r3(rect.x0.0),
            y0: r3(rect.y0.0),
            x1: r3(rect.x1.0),
            y1: r3(rect.y1.0),
        }
    }
}

#[derive(Serialize)]
struct RowOut {
    s: f64,
    watts: f64,
    time_ns: u64,
    energy_j: f64,
}

/// The value of the dump's `laser` key.
#[derive(Serialize)]
pub struct LaserOut {
    power_w: f64,
    s_max: f64,
    curve: Option<Vec<[f64; 2]>>,
    beam_ns: u64,
    energy_j: f64,
    by_s: Vec<RowOut>,
    travel: Option<BoxOut>,
    marked: Option<BoxOut>,
    cut_area_mm2: f64,
}

/// The meter of `events` on `machine` (and `sheet`, for the marked box and the cut area), and the laser's warnings.
pub(super) fn of(
    machine: &Machine,
    sheet: Option<&LaserSheet>,
    events: &[FirmwareEvent],
) -> Option<(LaserOut, LaserRun)> {
    let spec = machine.laser()?;
    let mut run = LaserRun::new(machine, sheet.cloned())?;
    for event in events {
        run.apply(event);
    }
    let Meter {
        beam_ns,
        energy_j,
        by_s,
        travel,
        marked,
        cut_area_mm2,
    } = run.meter();
    let out = LaserOut {
        power_w: spec.power_w.0,
        s_max: spec.s_max.0,
        curve: spec
            .curve
            .as_ref()
            .map(|curve| curve.iter().map(|p| [p.s.0, p.w.0]).collect()),
        beam_ns: beam_ns.0,
        energy_j: r3(energy_j.0),
        by_s: by_s
            .iter()
            .map(|row| RowOut {
                s: r3(row.s.as_f64()),
                watts: r3(row.watts.0),
                time_ns: row.time_ns.0,
                energy_j: r3(row.energy_j.0),
            })
            .collect(),
        travel: travel.map(BoxOut::from),
        marked: marked.map(BoxOut::from),
        cut_area_mm2: r3(cut_area_mm2.0),
    };
    Some((out, run))
}
