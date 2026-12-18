//! The stock as a heightmap over a box in machine coordinates, lowered by tool moves (ADR whf1, option C).
//!
//! One height per cell, read at the cell centre and stored in whole micrometres: cell (i, j) has its centre at
//! `(x0 + (i + 0.5) cell, y0 + (j + 0.5) cell)`, heights are row-major (j rows of i).

mod sweep;
mod tool;

pub use tool::{Tool, ToolError, ToolKind};

use crate::{Mm, Mm3, Um};
use sweep::{Segment, lowest_surface};

/// The default cell size (Proposal; 0.15 mm since issue 33, the finest that keeps the m585 ceilings).
pub const DEFAULT_CELL: Mm = Mm(0.15);
/// The most cells a stock may have (16 MB of heights).
pub const MAX_CELLS: u64 = 4_000_000;
const CELL_MIN: f64 = 0.05;
const CELL_MAX: f64 = 5.0;
/// The coarsest cell a job's block may get (spec hzak: a large block never fails, it gets coarser): a block of
/// 100 000 x 100 000 mm needs 50 mm to stay within [`MAX_CELLS`].
pub const JOB_CELL_MAX: f64 = 100.0;
/// Slack (mm) of the cell size limits and of the cell count of a box that is a whole number of cells.
const SIZE_TOLERANCE: f64 = 1e-9;

/// A box of material in machine coordinates (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StockBox {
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
}

impl StockBox {
    /// The default stock (Proposal, until slice 5): X 0..100, Y 0..60, Z -20..0 mm.
    #[must_use]
    pub fn default_box() -> StockBox {
        StockBox {
            x0: Mm(0.0),
            y0: Mm(0.0),
            x1: Mm(100.0),
            y1: Mm(60.0),
            top_z: Mm(0.0),
            bottom_z: Mm(-20.0),
        }
    }
}

impl StockBox {
    /// The same box moved in Z so that its bottom is at `table_top`: the stock lying on the table.
    #[must_use]
    pub fn resting_on(self, table_top: Mm) -> StockBox {
        let thickness = self.top_z.0 - self.bottom_z.0;
        StockBox {
            top_z: Mm(table_top.0 + thickness),
            bottom_z: table_top,
            ..self
        }
    }
}

/// A stock that cannot be built; the text names the value.
#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum StockError {
    /// The cell size is outside 0.05 to 5 mm.
    #[error("cell size {} mm is outside 0.05 to 5 mm", .0.0)]
    Cell(Mm),
    /// The grid has more than [`MAX_CELLS`] cells.
    #[error("{nx} x {ny} cells is more than 4 000 000")]
    TooManyCells {
        /// Cells along X.
        nx: u64,
        /// Cells along Y.
        ny: u64,
    },
    /// `x1` is not greater than `x0`.
    #[error("stock x1 {} mm is not greater than x0 {} mm", .x1.0, .x0.0)]
    Width {
        /// Lowest X.
        x0: Mm,
        /// Highest X.
        x1: Mm,
    },
    /// `y1` is not greater than `y0`.
    #[error("stock y1 {} mm is not greater than y0 {} mm", .y1.0, .y0.0)]
    Depth {
        /// Lowest Y.
        y0: Mm,
        /// Highest Y.
        y1: Mm,
    },
    /// The top is not above the bottom.
    #[error("stock top {} mm is not above its bottom {} mm (zero thickness)", .top_z.0, .bottom_z.0)]
    Thickness {
        /// Top face.
        top_z: Mm,
        /// Bottom face.
        bottom_z: Mm,
    },
}

/// A rectangle of cells: columns `i0 .. i0 + w`, rows `j0 .. j0 + h`; empty when `w` or `h` is 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CellRect {
    /// First column.
    pub i0: u32,
    /// First row.
    pub j0: u32,
    /// Columns.
    pub w: u32,
    /// Rows.
    pub h: u32,
}

impl CellRect {
    /// No cells.
    pub const EMPTY: CellRect = CellRect {
        i0: 0,
        j0: 0,
        w: 0,
        h: 0,
    };

    /// Whether the rectangle holds no cell.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }

    /// The smallest rectangle holding both.
    #[must_use]
    pub fn union(self, other: CellRect) -> CellRect {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let (i0, j0) = (self.i0.min(other.i0), self.j0.min(other.j0));
        let i1 = (self.i0 + self.w).max(other.i0 + other.w);
        let j1 = (self.j0 + self.h).max(other.j0 + other.h);
        CellRect {
            i0,
            j0,
            w: i1 - i0,
            h: j1 - j0,
        }
    }

    /// Whether the rectangle lies inside a grid of `nx` x `ny` cells.
    #[must_use]
    pub fn fits(&self, nx: u32, ny: u32) -> bool {
        u64::from(self.i0) + u64::from(self.w) <= u64::from(nx)
            && u64::from(self.j0) + u64::from(self.h) <= u64::from(ny)
    }
}

/// The heightmap.
#[derive(Clone, Debug, PartialEq)]
pub struct Stock {
    bounds: StockBox,
    cell: Mm,
    nx: u32,
    ny: u32,
    top: Um,
    bottom: Um,
    heights: Vec<Um>,
}

fn cells_along(length: f64, cell: f64) -> u64 {
    // A box that is a whole number of cells (up to the slack) gets exactly that many.
    // invariant: the caller checked that `length` and `cell` are positive and finite; `as` saturates.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = (length / cell - SIZE_TOLERANCE).ceil().max(1.0) as u64;
    count
}

/// The cells `bounds` makes along X and Y at `cell` mm (the box is not checked).
#[must_use]
pub fn cell_counts(bounds: &StockBox, cell: Mm) -> (u64, u64) {
    (
        cells_along(bounds.x1.0 - bounds.x0.0, cell.0),
        cells_along(bounds.y1.0 - bounds.y0.0, cell.0),
    )
}

impl Stock {
    /// A flat stock filling `bounds` with cells of `cell` mm.
    ///
    /// # Errors
    /// [`StockError`] naming the value that is out of range.
    pub fn new(bounds: StockBox, cell: Mm) -> Result<Stock, StockError> {
        Stock::with_cell_limit(bounds, cell, CELL_MAX)
    }

    /// Like [`Stock::new`], but the cell may be as coarse as [`JOB_CELL_MAX`] (the cell a job's block gets).
    ///
    /// # Errors
    /// [`StockError`] naming the value that is out of range.
    pub fn new_coarse(bounds: StockBox, cell: Mm) -> Result<Stock, StockError> {
        Stock::with_cell_limit(bounds, cell, JOB_CELL_MAX)
    }

    fn with_cell_limit(bounds: StockBox, cell: Mm, cell_max: f64) -> Result<Stock, StockError> {
        let StockBox {
            x0,
            y0,
            x1,
            y1,
            top_z,
            bottom_z,
        } = bounds;
        if !(cell.0 >= CELL_MIN - SIZE_TOLERANCE && cell.0 <= cell_max + SIZE_TOLERANCE) {
            return Err(StockError::Cell(cell));
        }
        let finite = |v: Mm| v.0.is_finite();
        if !(finite(x0) && finite(x1) && x1.0 > x0.0) {
            return Err(StockError::Width { x0, x1 });
        }
        if !(finite(y0) && finite(y1) && y1.0 > y0.0) {
            return Err(StockError::Depth { y0, y1 });
        }
        let (top, bottom) = (Um::from_mm(top_z), Um::from_mm(bottom_z));
        if !(finite(top_z) && finite(bottom_z) && top > bottom) {
            return Err(StockError::Thickness { top_z, bottom_z });
        }
        let (nx, ny) = (
            cells_along(x1.0 - x0.0, cell.0),
            cells_along(y1.0 - y0.0, cell.0),
        );
        if nx.saturating_mul(ny) > MAX_CELLS {
            return Err(StockError::TooManyCells { nx, ny });
        }
        // invariant: both counts are at most MAX_CELLS, far inside u32 and usize.
        let (nx, ny) = (
            u32::try_from(nx).unwrap_or(u32::MAX),
            u32::try_from(ny).unwrap_or(u32::MAX),
        );
        Ok(Stock {
            bounds,
            cell,
            nx,
            ny,
            top,
            bottom,
            heights: vec![top; nx as usize * ny as usize],
        })
    }

    /// The box the stock was made for.
    #[must_use]
    pub fn bounds(&self) -> StockBox {
        self.bounds
    }

    /// The cell size.
    #[must_use]
    pub fn cell(&self) -> Mm {
        self.cell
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

    /// The height of the uncut top.
    #[must_use]
    pub fn top(&self) -> Um {
        self.top
    }

    /// The height of the bottom; no cell goes below it.
    #[must_use]
    pub fn bottom(&self) -> Um {
        self.bottom
    }

    /// Every height, row-major (row j holds cells i = 0 .. nx).
    #[must_use]
    pub fn heights(&self) -> &[Um] {
        &self.heights
    }

    /// The whole grid as a rectangle.
    #[must_use]
    pub fn full(&self) -> CellRect {
        CellRect {
            i0: 0,
            j0: 0,
            w: self.nx,
            h: self.ny,
        }
    }

    fn index(&self, i: u32, j: u32) -> usize {
        j as usize * self.nx as usize + i as usize
    }

    /// The height of cell (i, j), if the grid has it.
    #[must_use]
    pub fn height(&self, i: u32, j: u32) -> Option<Um> {
        (i < self.nx && j < self.ny).then(|| self.heights[self.index(i, j)])
    }

    /// The centre of cell (i, j) (it need not be inside the grid).
    #[must_use]
    pub fn cell_centre(&self, i: u32, j: u32) -> (Mm, Mm) {
        let c = self.cell.0;
        (
            Mm(self.bounds.x0.0 + (f64::from(i) + 0.5) * c),
            Mm(self.bounds.y0.0 + (f64::from(j) + 0.5) * c),
        )
    }

    /// The heights of a rectangle, row-major, or `None` if it does not fit the grid.
    #[must_use]
    pub fn cells(&self, rect: CellRect) -> Option<Vec<Um>> {
        if !rect.fits(self.nx, self.ny) {
            return None;
        }
        let mut out = Vec::with_capacity(rect.w as usize * rect.h as usize);
        for j in rect.j0..rect.j0 + rect.h {
            let start = self.index(rect.i0, j);
            out.extend_from_slice(&self.heights[start..start + rect.w as usize]);
        }
        Some(out)
    }

    /// The material taken away: the sum over the cells of `cell^2 * (top - height)`.
    #[must_use]
    pub fn removed_volume(&self) -> Mm3 {
        let micrometres: i64 = self
            .heights
            .iter()
            .map(|h| i64::from(self.top.0) - i64::from(h.0))
            .sum();
        // A sum of at most 4e6 cells of under 2^31 um each stays below 2^53.
        #[allow(clippy::cast_precision_loss)]
        let millimetres = micrometres as f64 / 1000.0;
        Mm3(millimetres * self.cell.0 * self.cell.0)
    }

    /// The lowest cell (the first in row-major order among equals) and its height.
    #[must_use]
    pub fn deepest(&self) -> (u32, u32, Um) {
        let (index, height) = self
            .heights
            .iter()
            .enumerate()
            .min_by_key(|(index, h)| (**h, *index))
            .map_or((0, self.top), |(index, h)| (index, *h));
        let nx = self.nx as usize;
        // invariant: index < nx * ny, both u32.
        let (i, j) = (
            u32::try_from(index % nx).unwrap_or(0),
            u32::try_from(index / nx).unwrap_or(0),
        );
        (i, j, height)
    }

    /// Lowers every cell the tool touches while its tip moves straight from `from` to `to` to the lowest tool
    /// surface over its centre (never below the bottom, never up). Returns the cells that changed.
    pub fn remove(&mut self, tool: &Tool, from: [Mm; 3], to: [Mm; 3]) -> CellRect {
        let segment = Segment::new(from.map(|v| v.0), to.map(|v| v.0));
        if segment.lowest_z() >= self.top.to_mm().0 {
            return CellRect::EMPTY;
        }
        let reach = tool.radius().0 + SIZE_TOLERANCE;
        let Some((i_lo, j_lo, i_hi, j_hi)) = self.reach(&segment, reach) else {
            return CellRect::EMPTY;
        };
        let mut changed = CellRect::EMPTY;
        for j in j_lo..=j_hi {
            for i in i_lo..=i_hi {
                let (x, y) = self.cell_centre(i, j);
                let Some(z) = lowest_surface(tool, &segment, x.0, y.0) else {
                    continue;
                };
                let index = self.index(i, j);
                let new = Um::from_mm(Mm(z)).max(self.bottom);
                if new < self.heights[index] {
                    self.heights[index] = new;
                    changed = changed.union(CellRect {
                        i0: i,
                        j0: j,
                        w: 1,
                        h: 1,
                    });
                }
            }
        }
        changed
    }

    /// The cell index ranges (inclusive) whose centres may lie within `radius` of the segment's horizontal path.
    fn reach(&self, segment: &Segment, radius: f64) -> Option<(u32, u32, u32, u32)> {
        let [xmin, ymin, xmax, ymax] = segment.xy_bounds();
        let c = self.cell.0;
        let first = |v: f64, origin: f64| ((v - radius - origin) / c - 0.5).ceil();
        let last = |v: f64, origin: f64| ((v + radius - origin) / c - 0.5).floor();
        let range = |lo: f64, hi: f64, n: u32| -> Option<(u32, u32)> {
            let lo = lo.max(0.0);
            let hi = hi.min(f64::from(n) - 1.0);
            // invariant: both are whole numbers within 0 .. n after the clamps; `as` saturates.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            (lo <= hi).then_some((lo as u32, hi as u32))
        };
        let (i_lo, i_hi) = range(
            first(xmin, self.bounds.x0.0),
            last(xmax, self.bounds.x0.0),
            self.nx,
        )?;
        let (j_lo, j_hi) = range(
            first(ymin, self.bounds.y0.0),
            last(ymax, self.bounds.y0.0),
            self.ny,
        )?;
        Some((i_lo, j_lo, i_hi, j_hi))
    }

    /// Sets the heights of a rectangle (row-major); used to rebuild a stock from a stream.
    ///
    /// Returns `false` and changes nothing when the rectangle does not fit or `heights` has another length.
    pub fn set_cells(&mut self, rect: CellRect, heights: &[Um]) -> bool {
        if !rect.fits(self.nx, self.ny) || heights.len() != rect.w as usize * rect.h as usize {
            return false;
        }
        for (row, j) in (rect.j0..rect.j0 + rect.h).enumerate() {
            let start = self.index(rect.i0, j);
            let source = &heights[row * rect.w as usize..(row + 1) * rect.w as usize];
            self.heights[start..start + rect.w as usize].copy_from_slice(source);
        }
        true
    }
}
