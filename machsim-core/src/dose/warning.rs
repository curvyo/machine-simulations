//! The warnings a laser run raises from its events (spec qrdr part D).

use crate::{Mm, Ns, SpindleS};

/// What a laser warning is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LaserWarningKind {
    /// Power while nothing moves (an `M` event sets S above 0 with the beam on), or motion that ended with the beam lit.
    BeamOnStill,
    /// Counted beam time at a position outside the sheet.
    BeamOutsideSheet,
    /// A cell was cut through while M8 is off on a machine with air assist.
    CutWithoutAir,
}

impl LaserWarningKind {
    /// The word of the dump and of the stream.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            LaserWarningKind::BeamOnStill => "beam_on_still",
            LaserWarningKind::BeamOutsideSheet => "beam_outside_sheet",
            LaserWarningKind::CutWithoutAir => "cut_without_air",
        }
    }
}

/// One warning, at the time of the last step before it and at the position then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaserWarning {
    /// What.
    pub kind: LaserWarningKind,
    /// The time of the last step before it (events of the host's clock never give a time).
    pub at: Ns,
    /// X.
    pub x: Mm,
    /// Y.
    pub y: Mm,
    /// The S in question (`beam_on_still`).
    pub s: Option<SpindleS>,
}

impl LaserWarning {
    /// The text for people.
    #[must_use]
    pub fn text(&self) -> String {
        let (x, y) = (self.x.0, self.y.0);
        match self.kind {
            LaserWarningKind::BeamOnStill => format!(
                "Beam on while not moving at X{x:.3} Y{y:.3}: burns a spot. In laser mode set the power on the G1 line."
            ),
            LaserWarningKind::BeamOutsideSheet => {
                format!("The beam is on outside the sheet at X{x:.3} Y{y:.3}.")
            }
            LaserWarningKind::CutWithoutAir => {
                format!("The sheet is cut through at X{x:.3} Y{y:.3} while air assist (M8) is off.")
            }
        }
    }
}
