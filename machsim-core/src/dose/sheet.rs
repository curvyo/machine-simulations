//! The sheet a laser works: its box, its dose cell and the material's answer to the beam.

use serde::{Deserialize, Serialize};

use super::map::MAX_DOSE_CELLS;
use crate::stock::{JOB_CELL_MAX, StockBox, cell_counts};
use crate::{JPerMm2, MaterialLaser, Mm};

/// The cell sizes a sheet grows through, in steps of 1/20 mm (as a job's block does, spec hzak).
const CELL_STEPS_PER_MM: f64 = 20.0;
/// Slack (mm) of the comparison of a cell with a multiple of 0.05 mm and with the kerf.
const SLACK: f64 = 1e-9;

/// The cell of the dose map: `cell`, or the next multiple of 0.05 mm that keeps the grid at 16 000 000 cells or fewer.
#[must_use]
pub fn cell_in_use(bounds: &StockBox, cell: Mm) -> Mm {
    let fits = |cell: Mm| {
        let (nx, ny) = cell_counts(bounds, cell);
        nx.saturating_mul(ny) <= MAX_DOSE_CELLS
    };
    if fits(cell) {
        return cell;
    }
    // invariant: `cell` is a finite size in 0.05 to 5 mm (the material's), so the step count is small and positive.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let first = (cell.0 * CELL_STEPS_PER_MM - SLACK).ceil().max(1.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let last = (JOB_CELL_MAX * CELL_STEPS_PER_MM).round() as u32;
    (first..=last)
        .map(|step| Mm(f64::from(step) / CELL_STEPS_PER_MM))
        .find(|cell| fits(*cell))
        .unwrap_or(Mm(JOB_CELL_MAX))
}

/// A sheet on a laser: the box (its thickness counts, its Z does not), the dose cell and how the material reacts.
#[derive(Clone, Debug, PartialEq)]
pub struct LaserSheet {
    bounds: StockBox,
    cell: Mm,
    asked: Mm,
    laser: MaterialLaser,
    colour: String,
}

impl LaserSheet {
    /// The sheet of `bounds` with the material's `cell` (coarsened when the grid would have more than 16 000 000 cells).
    #[must_use]
    pub fn new(bounds: StockBox, asked: Mm, laser: MaterialLaser, colour: &str) -> LaserSheet {
        LaserSheet {
            cell: cell_in_use(&bounds, asked),
            bounds,
            asked,
            laser,
            colour: colour.to_owned(),
        }
    }

    /// The box.
    #[must_use]
    pub fn bounds(&self) -> StockBox {
        self.bounds
    }

    /// The cell in use.
    #[must_use]
    pub fn cell(&self) -> Mm {
        self.cell
    }

    /// The cell the material asked for.
    #[must_use]
    pub fn asked_cell(&self) -> Mm {
        self.asked
    }

    /// Cells along X and Y.
    #[must_use]
    pub fn counts(&self) -> (u32, u32) {
        let (nx, ny) = cell_counts(&self.bounds, self.cell);
        // invariant: the grid has at most 16 000 000 cells, so each count fits.
        (
            u32::try_from(nx).unwrap_or(u32::MAX),
            u32::try_from(ny).unwrap_or(u32::MAX),
        )
    }

    /// The material's `[laser]`.
    #[must_use]
    pub fn laser(&self) -> &MaterialLaser {
        &self.laser
    }

    /// `#rrggbb` of the unmarked material.
    #[must_use]
    pub fn colour(&self) -> &str {
        &self.colour
    }

    /// The thickness.
    #[must_use]
    pub fn thickness(&self) -> Mm {
        Mm(self.bounds.top_z.0 - self.bounds.bottom_z.0)
    }

    /// The dose that cuts the sheet through; `None` for a material that is never removed.
    #[must_use]
    pub fn cut_dose(&self) -> Option<JPerMm2> {
        self.laser.cut_dose(self.thickness())
    }

    /// The cell in use is above the kerf: a thin line averages down on it (warning `cell_coarser_than_kerf`).
    #[must_use]
    pub fn cell_coarser_than_kerf(&self) -> bool {
        self.cell.0 > self.laser.kerf.0 + SLACK
    }

    /// What `Hello` says about the sheet.
    #[must_use]
    pub fn info(&self) -> SheetInfo {
        let (nx, ny) = self.counts();
        SheetInfo {
            x0: self.bounds.x0,
            y0: self.bounds.y0,
            x1: self.bounds.x1,
            y1: self.bounds.y1,
            top_z: self.bounds.top_z,
            bottom_z: self.bounds.bottom_z,
            cell: self.cell,
            nx,
            ny,
            color: self.colour.clone(),
            laser: self.laser.clone(),
        }
    }
}

/// The sheet of a laser run as `Hello` tells it (spec qrdr part C).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SheetInfo {
    /// Lowest X.
    pub x0: Mm,
    /// Lowest Y.
    pub y0: Mm,
    /// Highest X.
    pub x1: Mm,
    /// Highest Y.
    pub y1: Mm,
    /// The top face.
    pub top_z: Mm,
    /// The bottom face.
    pub bottom_z: Mm,
    /// The dose cell in use.
    pub cell: Mm,
    /// Cells along X.
    pub nx: u32,
    /// Cells along Y.
    pub ny: u32,
    /// `#rrggbb` of the unmarked material.
    pub color: String,
    /// How the material answers the beam.
    pub laser: MaterialLaser,
}

impl SheetInfo {
    /// The sheet this describes, or `None` when the numbers do not make the grid they announce.
    #[must_use]
    pub fn sheet(&self) -> Option<LaserSheet> {
        let bounds = StockBox {
            x0: self.x0,
            y0: self.y0,
            x1: self.x1,
            y1: self.y1,
            top_z: self.top_z,
            bottom_z: self.bottom_z,
        };
        let sheet = LaserSheet {
            bounds,
            cell: self.cell,
            asked: self.cell,
            laser: self.laser.clone(),
            colour: self.color.clone(),
        };
        (sheet.counts() == (self.nx, self.ny)).then_some(sheet)
    }
}
