//! The machine's table: the clamping surface under the travel, with its top height (spec mr92 part B).

use serde::{Deserialize, Serialize};

use crate::Mm;

/// How much wider than the travel the table is on every side when the machine states no size (Proposal, spec mr92).
pub const TABLE_MARGIN: Mm = Mm(20.0);

/// The table of a catalog machine is centred on the travel: the database has no key for the offset (Proposal).
pub const TABLE_CENTRED: bool = true;
/// The table top of a catalog mill is the lowest Z the axis reaches: the database has no key for it (Proposal).
pub const TABLE_TOP_AT_TRAVEL_MIN: bool = true;

/// What a machine states about its table; every part may be left out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableSpec {
    /// Machine Z of the table top; none: the lowest Z the axis reaches.
    pub top_z: Option<Mm>,
    /// The clamping surface X and Y; none: the travel plus [`TABLE_MARGIN`] on every side.
    pub size: Option<[Mm; 2]>,
    /// How far the travel's front-left corner lies from the table's front-left corner; none: centred.
    pub offset: Option<[Mm; 2]>,
}

/// The table in machine coordinates, as the stream carries it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Table {
    /// Lowest X.
    pub x0: Mm,
    /// Lowest Y.
    pub y0: Mm,
    /// Highest X.
    pub x1: Mm,
    /// Highest Y.
    pub y1: Mm,
    /// Machine Z of the table top; `null` for a laser, whose bed stays under the sheet.
    pub top_z: Option<Mm>,
}

impl Table {
    /// Whether X and Y lie over the table (its edge counts).
    #[must_use]
    pub fn covers(&self, x: f64, y: f64) -> bool {
        (self.x0.0..=self.x1.0).contains(&x) && (self.y0.0..=self.y1.0).contains(&y)
    }
}

impl TableSpec {
    /// The table of a machine whose X and Y travel are `x` and `y` (min, max) and whose Z travel is `z`
    /// (none for a laser: the table has no top).
    #[must_use]
    pub fn resolve(&self, x: (Mm, Mm), y: (Mm, Mm), z: Option<(Mm, Mm)>) -> Table {
        let travel = [x.1.0 - x.0.0, y.1.0 - y.0.0];
        let size = self.size.map_or(
            [
                travel[0] + 2.0 * TABLE_MARGIN.0,
                travel[1] + 2.0 * TABLE_MARGIN.0,
            ],
            |size| [size[0].0, size[1].0],
        );
        let offset = self.offset.map_or(
            [(size[0] - travel[0]) / 2.0, (size[1] - travel[1]) / 2.0],
            |offset| [offset[0].0, offset[1].0],
        );
        let (x0, y0) = (x.0.0 - offset[0], y.0.0 - offset[1]);
        Table {
            x0: Mm(x0),
            y0: Mm(y0),
            x1: Mm(x0 + size[0]),
            y1: Mm(y0 + size[1]),
            top_z: z.map(|(min, _)| self.top_z.unwrap_or(min)),
        }
    }
}
