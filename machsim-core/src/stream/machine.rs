//! Facts about the machine, announced in `Hello`.

use serde::{Deserialize, Serialize};

use crate::stock::{Stock, StockBox};
use crate::switch::Switch;
use crate::{Axis, LaserSpec, Machine, MachineKind, Mm};

/// The travel of one axis.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AxisTravel {
    /// Lowest position.
    pub min: Mm,
    /// Highest position.
    pub max: Mm,
}

/// What the client needs to know about the machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MachineInfo {
    /// The machine's name.
    pub name: String,
    /// Travel per axis in the order X, Y, Z, ...
    pub axes: Vec<AxisTravel>,
    /// Mill or laser (spec qrdr).
    #[serde(default)]
    pub kind: MachineKind,
    /// The laser head; `null` for a mill.
    #[serde(default)]
    pub laser: Option<LaserSpec>,
    /// The machine has no Z of its own (a laser without `[axis.z]`): the Z travel in `axes` is not one.
    #[serde(default)]
    pub phantom_z: bool,
    /// The table under the travel (spec mr92 part B); `top_z` is `null` for a laser.
    pub table: crate::table::Table,
    /// The limit and home switches, X before Y before Z, `min` before `max` (spec anjs part A1); absent without any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub switches: Vec<Switch>,
}

impl From<&Machine> for MachineInfo {
    fn from(machine: &Machine) -> Self {
        let axes = (0..machine.axis_count())
            .filter_map(|index| u8::try_from(index).ok())
            .filter_map(|index| machine.axis(Axis(index)))
            .map(|axis| AxisTravel {
                min: axis.travel_min,
                max: axis.travel_max,
            })
            .collect();
        MachineInfo {
            name: machine.name().to_owned(),
            axes,
            kind: if machine.laser().is_some() {
                MachineKind::Laser
            } else {
                MachineKind::Mill
            },
            laser: machine.laser().cloned(),
            phantom_z: machine.is_phantom(Axis(2)),
            table: machine.table(),
            switches: machine.switches().to_vec(),
        }
    }
}

/// The stock grid of a run: box, cell size and cell counts.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StockInfo {
    /// Lowest X.
    pub x0: Mm,
    /// Lowest Y.
    pub y0: Mm,
    /// Highest X.
    pub x1: Mm,
    /// Highest Y.
    pub y1: Mm,
    /// The uncut top.
    pub top_z: Mm,
    /// The bottom.
    pub bottom_z: Mm,
    /// Cell size.
    pub cell: Mm,
    /// Cells along X.
    pub nx: u32,
    /// Cells along Y.
    pub ny: u32,
}

impl From<&Stock> for StockInfo {
    fn from(stock: &Stock) -> Self {
        let bounds = stock.bounds();
        StockInfo {
            x0: bounds.x0,
            y0: bounds.y0,
            x1: bounds.x1,
            y1: bounds.y1,
            top_z: bounds.top_z,
            bottom_z: bounds.bottom_z,
            cell: stock.cell(),
            nx: stock.nx(),
            ny: stock.ny(),
        }
    }
}

impl StockInfo {
    /// A flat stock of this grid, or `None` when the values do not make the announced grid.
    #[must_use]
    pub fn flat_stock(&self) -> Option<Stock> {
        let bounds = StockBox {
            x0: self.x0,
            y0: self.y0,
            x1: self.x1,
            y1: self.y1,
            top_z: self.top_z,
            bottom_z: self.bottom_z,
        };
        Stock::new(bounds, self.cell)
            .ok()
            .filter(|stock| stock.nx() == self.nx && stock.ny() == self.ny)
    }
}
