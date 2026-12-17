//! The dose grid: energy per area in every cell of the sheet, in µJ/mm² (ADR dnm7 M-A).

use super::meter::Rect;
use super::sheet::LaserSheet;
use super::strip::Strip;
use crate::stock::CellRect;
use crate::{Joules, Mm, Mm2};

/// The most cells a dose map may have (a texture, not a mesh: 64 MB of `u32`).
pub const MAX_DOSE_CELLS: u64 = 16_000_000;
/// µJ in a J.
const MICRO: f64 = 1e6;

/// What one deposit changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Deposit {
    /// A cell reached the cut-through dose with it.
    pub newly_cut: bool,
}

/// One value per cell, row-major (`ny` rows of `nx`), cell (i, j) covering `[x0 + i cell, x0 + (i + 1) cell]` in X and
/// likewise in Y.
#[derive(Clone, Debug, PartialEq)]
pub struct DoseMap {
    x0: f64,
    y0: f64,
    cell: f64,
    nx: u32,
    ny: u32,
    values: Vec<u32>,
    mark: u32,
    cut: Option<u32>,
    /// Columns and rows (lowest, highest) of the cells at or above `mark`.
    marked: Option<[u32; 4]>,
    cut_cells: u64,
    changed: CellRect,
    touched: CellRect,
}

/// A dose in J/mm² as the µJ/mm² the grid holds.
fn micro(dose: f64) -> u32 {
    // invariant: a dose is finite and non-negative; `as` saturates.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let value = (dose * MICRO).round().max(0.0) as u32;
    value
}

/// The cells `lo..=hi` of a strip along one axis, clamped to the grid; empty when it misses.
fn span(lo: f64, hi: f64, origin: f64, cell: f64, count: u32) -> Option<(u32, u32)> {
    // invariant: positions are finite; the clamps keep the indexes inside the grid, `as` saturates.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let first = ((lo - origin) / cell).floor().max(0.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let last = (((hi - origin) / cell).floor().max(-1.0) + 0.0).min(f64::from(count) - 1.0);
    if last < 0.0 || first >= count {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let last = last as u32;
    (first <= last).then_some((first, last))
}

impl DoseMap {
    /// An empty map over `sheet`.
    #[must_use]
    pub fn new(sheet: &LaserSheet) -> DoseMap {
        let (nx, ny) = sheet.counts();
        let bounds = sheet.bounds();
        DoseMap {
            x0: bounds.x0.0,
            y0: bounds.y0.0,
            cell: sheet.cell().0,
            nx,
            ny,
            values: vec![0; nx as usize * ny as usize],
            mark: micro(sheet.laser().mark.0).max(1),
            cut: sheet.cut_dose().map(|dose| micro(dose.0)),
            marked: None,
            cut_cells: 0,
            changed: CellRect::EMPTY,
            touched: CellRect::EMPTY,
        }
    }

    /// Cells along X.
    #[must_use]
    pub fn nx(&self) -> u32 {
        self.nx
    }

    /// Cells along Y.
    #[must_use]
    pub fn ny(&self) -> u32 {
        self.ny
    }

    /// The cell size.
    #[must_use]
    pub fn cell(&self) -> Mm {
        Mm(self.cell)
    }

    /// Every value, row-major.
    #[must_use]
    pub fn values(&self) -> &[u32] {
        &self.values
    }

    /// The value of cell (i, j); 0 outside.
    #[must_use]
    pub fn get(&self, i: u32, j: u32) -> u32 {
        if i < self.nx && j < self.ny {
            self.values[j as usize * self.nx as usize + i as usize]
        } else {
            0
        }
    }

    /// The values of a rectangle, row by row; `None` when it does not fit the grid.
    #[must_use]
    pub fn cells(&self, rect: CellRect) -> Option<Vec<u32>> {
        if !rect.fits(self.nx, self.ny) {
            return None;
        }
        let mut out = Vec::with_capacity(rect.w as usize * rect.h as usize);
        for j in rect.j0..rect.j0 + rect.h {
            let row = j as usize * self.nx as usize;
            out.extend_from_slice(
                &self.values[row + rect.i0 as usize..row + (rect.i0 + rect.w) as usize],
            );
        }
        Some(out)
    }

    /// Sets a rectangle to `values` (the client's copy follows `DoseDelta`); `false` when it does not fit.
    pub fn set_cells(&mut self, rect: CellRect, values: &[u32]) -> bool {
        if !rect.fits(self.nx, self.ny) || values.len() != rect.w as usize * rect.h as usize {
            return false;
        }
        for (row, j) in (rect.j0..rect.j0 + rect.h).enumerate() {
            let start = j as usize * self.nx as usize + rect.i0 as usize;
            let from = row * rect.w as usize;
            self.values[start..start + rect.w as usize]
                .copy_from_slice(&values[from..from + rect.w as usize]);
        }
        true
    }

    /// Every cell of the grid.
    #[must_use]
    pub fn full(&self) -> CellRect {
        CellRect {
            i0: 0,
            j0: 0,
            w: self.nx,
            h: self.ny,
        }
    }

    /// The cells that ever received dose (bounding rectangle).
    #[must_use]
    pub fn touched(&self) -> CellRect {
        self.touched
    }

    /// The cells changed since the last call (bounding rectangle).
    pub fn take_changes(&mut self) -> CellRect {
        std::mem::take(&mut self.changed)
    }

    /// The box of the cells at or above `mark`, in mm.
    #[must_use]
    pub fn marked(&self) -> Option<Rect> {
        self.marked.map(|[i0, j0, i1, j1]| Rect {
            x0: Mm(self.x0 + f64::from(i0) * self.cell),
            y0: Mm(self.y0 + f64::from(j0) * self.cell),
            x1: Mm(self.x0 + f64::from(i1 + 1) * self.cell),
            y1: Mm(self.y0 + f64::from(j1 + 1) * self.cell),
        })
    }

    /// The area of the cells that are cut through.
    #[must_use]
    pub fn cut_area(&self) -> Mm2 {
        // Counts are far below 2^53.
        #[allow(clippy::cast_precision_loss)]
        let cells = self.cut_cells as f64;
        Mm2(cells * self.cell * self.cell)
    }

    /// Adds `joules` along `a` to `b` (machine mm): a strip of `kerf` width, shared among the cells in proportion to the
    /// area of the strip each one covers, so that the sum of dose times cell area is the energy (within rounding).
    pub fn deposit(&mut self, a: [Mm; 2], b: [Mm; 2], joules: Joules, kerf: Mm) -> Deposit {
        let (a, b, joules, kerf) = (a.map(|v| v.0), b.map(|v| v.0), joules.0, kerf.0);
        let mut result = Deposit::default();
        if !(joules > 0.0 && joules.is_finite()) {
            return result;
        }
        let strip = Strip::new(a, b, kerf);
        let (Some((i0, i1)), Some((j0, j1))) = (
            span(strip.min[0], strip.max[0], self.x0, self.cell, self.nx),
            span(strip.min[1], strip.max[1], self.y0, self.cell, self.ny),
        ) else {
            return result;
        };
        // µJ/mm² per mm² of overlap.
        let scale = joules / strip.area * MICRO / (self.cell * self.cell);
        let mut written: Option<[u32; 4]> = None;
        for j in j0..=j1 {
            let (y_low, y_high) = (
                self.y0 + f64::from(j) * self.cell,
                self.y0 + f64::from(j + 1) * self.cell,
            );
            for i in i0..=i1 {
                let x_low = self.x0 + f64::from(i) * self.cell;
                let overlap = strip.overlap((x_low, y_low), (x_low + self.cell, y_high));
                // invariant: an overlap is at most the cell's area times a huge scale; `as` saturates.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let add = (overlap * scale).round() as u32;
                if add == 0 {
                    continue;
                }
                let at = j as usize * self.nx as usize + i as usize;
                let old = self.values[at];
                let new = old.saturating_add(add);
                self.values[at] = new;
                written = Some(written.map_or([i, j, i, j], |w| {
                    [w[0].min(i), w[1].min(j), w[2].max(i), w[3].max(j)]
                }));
                if old < self.mark && new >= self.mark {
                    self.marked = Some(self.marked.map_or([i, j, i, j], |m| {
                        [m[0].min(i), m[1].min(j), m[2].max(i), m[3].max(j)]
                    }));
                }
                if let Some(cut) = self.cut
                    && old < cut
                    && new >= cut
                {
                    self.cut_cells += 1;
                    result.newly_cut = true;
                }
            }
        }
        if let Some([i0, j0, i1, j1]) = written {
            let rect = CellRect {
                i0,
                j0,
                w: i1 - i0 + 1,
                h: j1 - j0 + 1,
            };
            self.changed = self.changed.union(rect);
            self.touched = self.touched.union(rect);
        }
        result
    }
}
