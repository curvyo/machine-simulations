//! The colour a cell of the sheet is drawn in (spec qrdr criterion 23): a pure function of its dose.

use super::sheet::LaserSheet;
use crate::JPerMm2;

/// What a cell looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellLook {
    /// The top face in this colour.
    Surface([u8; 3]),
    /// Cut through: the bed shows.
    Hole,
}

/// `#rrggbb` as three bytes; the grey of a bad text.
fn rgb(text: &str) -> [u8; 3] {
    let channel = |at: usize| {
        text.get(at..at + 2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            .unwrap_or(128)
    };
    [channel(1), channel(3), channel(5)]
}

/// The look of a cell with `dose` µJ/mm²: the material's colour below `mark`, the linear blend towards `mark_color` up to
/// `dark`, `mark_color` from there, and a hole once the depth reaches the sheet's thickness.
#[must_use]
pub fn look(sheet: &LaserSheet, dose_ujmm2: u32) -> CellLook {
    let laser = sheet.laser();
    let dose = JPerMm2(f64::from(dose_ujmm2) / 1e6);
    if let Some(cut) = sheet.cut_dose()
        && dose.0 >= cut.0
    {
        return CellLook::Hole;
    }
    let (base, mark) = (rgb(sheet.colour()), rgb(&laser.mark_color));
    let share = ((dose.0 - laser.mark.0) / (laser.dark.0 - laser.mark.0)).clamp(0.0, 1.0);
    let blend = |a: u8, b: u8| {
        // invariant: a blend of two bytes is between them, so the rounded value fits a byte.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let value = (f64::from(a) + (f64::from(b) - f64::from(a)) * share).round() as u8;
        value
    };
    CellLook::Surface([
        blend(base[0], mark[0]),
        blend(base[1], mark[1]),
        blend(base[2], mark[2]),
    ])
}
