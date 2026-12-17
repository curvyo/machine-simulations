//! The power meter: how long the beam burned at which S, and the boxes of travel and marks (spec qrdr, #56 point 4).

use serde::{Deserialize, Serialize};

use crate::{Joules, Mm, Ns, SpindleS, Watts};

/// A box in machine coordinates (mm).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    /// Lowest X.
    pub x0: Mm,
    /// Lowest Y.
    pub y0: Mm,
    /// Highest X.
    pub x1: Mm,
    /// Highest Y.
    pub y1: Mm,
}

/// One S that burned: its watts, its counted time and the energy.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeterRow {
    /// S as the firmware applied it.
    pub s: SpindleS,
    /// The optical power of that S.
    pub watts: Watts,
    /// Counted time with the beam on at this S.
    pub time_ns: Ns,
    /// Watts times time.
    pub energy_j: Joules,
}

/// What the run has burned so far.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Meter {
    /// Counted time with the beam on.
    pub beam_ns: Ns,
    /// The sum of watts times time.
    pub energy_j: Joules,
    /// One row per S above 0 that counted time, ascending.
    pub by_s: Vec<MeterRow>,
    /// All positions reached with the beam off.
    pub travel: Option<Rect>,
    /// The cells at or above `mark`.
    pub marked: Option<Rect>,
    /// Cut-through cells times the cell's area (mm²).
    pub cut_area_mm2: f64,
}
