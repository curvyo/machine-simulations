//! A laser head's power: S to watts through the machine's curve, and the lines that put grblHAL in laser mode (spec qrdr).

use serde::{Deserialize, Serialize};

use crate::{JPerMm2, Mm, MmPerJPerMm2, SScale, SpindleS, Watts};

/// The largest optical power a machine file may state (W).
pub const POWER_W_MAX: f64 = 500.0;
/// The range of `s_max`.
pub const S_MAX_RANGE: (f64, f64) = (1.0, 100_000.0);
/// The number of points a `curve` may have.
pub const CURVE_POINTS: (usize, usize) = (2, 64);

/// One point of a power curve: the S and the optical watts it gives. In files and on the wire it is the pair `[S, W]`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "[f64; 2]", into = "[f64; 2]")]
pub struct CurvePoint {
    /// S on the firmware's scale.
    pub s: SScale,
    /// The optical power at that S.
    pub w: Watts,
}

impl From<[f64; 2]> for CurvePoint {
    fn from([s, w]: [f64; 2]) -> Self {
        CurvePoint {
            s: SScale(s),
            w: Watts(w),
        }
    }
}

impl From<CurvePoint> for [f64; 2] {
    fn from(point: CurvePoint) -> Self {
        [point.s.0, point.w.0]
    }
}

/// What the machine file's `[laser]` says; the head of a laser machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LaserSpec {
    /// Optical power at `s_max`.
    pub power_w: Watts,
    /// The S that means full power (`$30`).
    pub s_max: SScale,
    /// S ascending from 0 to `s_max`, W not decreasing from 0 to `power_w`; `None` is linear.
    #[serde(default)]
    pub curve: Option<Vec<CurvePoint>>,
    /// M8 (flood) is air assist.
    #[serde(default)]
    pub air_assist: bool,
    /// The machine file left `s_max` out and the simulator filled it in; the app tags it `assumed`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub s_max_assumed: bool,
    /// The machine file left `air_assist` out and the simulator filled it in; the app tags it `assumed`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub air_assist_assumed: bool,
}

impl LaserSpec {
    /// The optical power of `s`: the curve between its points, or linear; S above `s_max` counts as `s_max`.
    #[must_use]
    pub fn watts(&self, s: SpindleS) -> Watts {
        let s = s.as_f64().clamp(0.0, self.s_max.0);
        let Some(curve) = &self.curve else {
            return Watts(self.power_w.0 * s / self.s_max.0);
        };
        let upper = curve.partition_point(|point| point.s.0 < s);
        let watts = match (
            upper.checked_sub(1).and_then(|i| curve.get(i)),
            curve.get(upper),
        ) {
            (Some(low), Some(high)) if high.s.0 > low.s.0 => {
                low.w.0 + (high.w.0 - low.w.0) * (s - low.s.0) / (high.s.0 - low.s.0)
            }
            (_, Some(point)) | (Some(point), None) => point.w.0,
            (None, None) => 0.0,
        };
        Watts(watts)
    }

    /// S as a share of `s_max`, 0 to 1.
    #[must_use]
    pub fn fraction(&self, s: SpindleS) -> f64 {
        (s.as_f64() / self.s_max.0).clamp(0.0, 1.0)
    }

    /// The lines that make grblHAL a laser: laser mode, S of full power, S of no power.
    #[must_use]
    pub fn setup_lines(&self) -> Vec<String> {
        vec![
            "$32=1".to_owned(),
            format!("$30={}", self.s_max.0),
            "$31=0".to_owned(),
        ]
    }

    /// Whether the beam is on: the output on and S above 0.
    #[must_use]
    pub fn beam_on(on: bool, s: SpindleS) -> bool {
        on && s.0 > 0
    }
}

/// What kind of machine a file or a run describes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MachineKind {
    /// A mill (the default).
    #[default]
    Mill,
    /// A laser cutter.
    Laser,
}

impl MachineKind {
    /// The word of the machine file.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            MachineKind::Mill => "mill",
            MachineKind::Laser => "laser",
        }
    }
}

/// The kerf range of a material file (mm).
pub const KERF_RANGE: (f64, f64) = (0.01, 2.0);
/// The largest `depth_per_dose` (mm per J/mm²).
pub const DEPTH_PER_DOSE_MAX: f64 = 10.0;

/// How a sheet of material answers the beam: the material file's `[laser]` table (spec qrdr part C).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterialLaser {
    /// The width of the beam on the sheet (a top-hat of this width), mm.
    pub kerf: Mm,
    /// The dose from which a mark shows; below it nothing does.
    pub mark: JPerMm2,
    /// The dose from which the mark has its full colour.
    pub dark: JPerMm2,
    /// `#rrggbb` of a fully marked cell.
    pub mark_color: String,
    /// The dose from which material is removed; `None`: the material is only marked, never removed.
    #[serde(default)]
    pub ablate: Option<JPerMm2>,
    /// Depth removed per dose above `ablate`; set exactly when `ablate` is.
    #[serde(default)]
    pub depth_per_dose: Option<MmPerJPerMm2>,
}

impl MaterialLaser {
    /// The depth a dose removes (0 below `ablate` and for a material that is only marked).
    #[must_use]
    pub fn depth(&self, dose: JPerMm2) -> Mm {
        match (self.ablate, self.depth_per_dose) {
            (Some(ablate), Some(per)) if dose.0 > ablate.0 => Mm((dose.0 - ablate.0) * per.0),
            _ => Mm(0.0),
        }
    }

    /// The dose at which a sheet of `thickness` is cut through; `None` for a material that is never removed.
    #[must_use]
    pub fn cut_dose(&self, thickness: Mm) -> Option<JPerMm2> {
        match (self.ablate, self.depth_per_dose) {
            (Some(ablate), Some(per)) => Some(JPerMm2(ablate.0 + thickness.0 / per.0)),
            _ => None,
        }
    }
}
