//! The warnings the stream carries, by code.

use serde::{Deserialize, Serialize};

/// What a warning is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningCode {
    /// A magazine slot holds a tool the loaded library does not contain.
    UnknownSlotTool,
    /// The program changed to a tool that is in no magazine slot.
    NotInMagazine,
    /// The program changed to a tool the library does not contain.
    UnknownTool,
    /// The machine has a touch plate but the run has no stock to lay it on; the plate is left out.
    PlateWithoutStock,
    /// The stock's footprint leaves the travel on at least one axis (spec hzak).
    StockOutsideTravel,
    /// A laser without a Z axis stepped Z (spec qrdr); the steps are not shown. Once per run.
    ZWithoutAxis,
    /// The program changed the tool on a laser (spec qrdr). Once per run.
    ToolChangeOnLaser,
    /// Power while nothing moves, or motion that ended with the beam lit (spec qrdr part D).
    BeamOnStill,
    /// The beam burned at a position outside the sheet (spec qrdr part D).
    BeamOutsideSheet,
    /// A cell was cut through while air assist was off (spec qrdr part D).
    CutWithoutAir,
    /// The dose map's cell is coarser than the material's kerf (spec qrdr part C).
    CellCoarserThanKerf,
    /// The tool tip went below the table top while over the table (spec mr92 part B). Once per episode.
    ToolInTable,
    /// The stock's bottom is below the table top (spec mr92 part B).
    StockInTable,
    /// A homing cycle drives an axis that has no switch in the machine model (spec anjs part A1). Once per axis and cycle.
    HomingWithoutSwitch,
    /// The controller simulates no switches: a catalog machine's assumed ones were left out (spec anjs part A1).
    SwitchesNotSimulated,
    /// The machine's memory file names a library that does not exist; the machine opens without it (spec a9j7 part B).
    RememberedToolsMissing,
    /// The machine's memory file cannot be read; it is ignored (spec a9j7 part B).
    RememberedFileInvalid,
    /// The machine's memory file names a magazine slot the machine does not have; that entry is ignored (spec a9j7 part C).
    RememberedSlotUnknown,
}

impl From<crate::dose::LaserWarningKind> for WarningCode {
    fn from(kind: crate::dose::LaserWarningKind) -> Self {
        use crate::dose::LaserWarningKind as Kind;
        match kind {
            Kind::BeamOnStill => WarningCode::BeamOnStill,
            Kind::BeamOutsideSheet => WarningCode::BeamOutsideSheet,
            Kind::CutWithoutAir => WarningCode::CutWithoutAir,
        }
    }
}

/// A warning about the configuration, sent in `Hello`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarningLine {
    /// What kind.
    pub code: WarningCode,
    /// For people.
    pub text: String,
}
