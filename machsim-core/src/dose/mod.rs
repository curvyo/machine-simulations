//! The laser's dose map: what a sheet of material keeps of the beam's energy (spec qrdr part C, ADR dnm7 M-A).
//!
//! Pure: events in, cell values, a power meter and warnings out. Only time between two step-clock events counts (ADR dnm7),
//! so the same events give the same dose map however they are played, seeked or replayed.

mod colour;
mod map;
mod meter;
mod run;
mod sheet;
mod strip;
mod warning;

pub use colour::{CellLook, look};
pub use map::{Deposit, DoseMap, MAX_DOSE_CELLS};
pub use meter::{Meter, MeterRow, Rect};
pub use run::LaserRun;
pub use sheet::{LaserSheet, SheetInfo};
pub use warning::{LaserWarning, LaserWarningKind};
