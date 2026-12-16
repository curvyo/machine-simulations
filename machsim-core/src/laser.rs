//! A laser head's power: S to watts through the machine's curve, and the lines that put grblHAL in laser mode (spec qrdr).

use serde::{Deserialize, Serialize};

use crate::SpindleS;

/// The largest optical power a machine file may state (W).
pub const POWER_W_MAX: f64 = 500.0;
/// The range of `s_max`.
pub const S_MAX_RANGE: (f64, f64) = (1.0, 100_000.0);
/// The number of points a `curve` may have.
pub const CURVE_POINTS: (usize, usize) = (2, 64);

/// What the machine file's `[laser]` says; the head of a laser machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LaserSpec {
    /// Optical watts at `s_max`.
    pub power_w: f64,
    /// The S that means full power (`$30`).
    pub s_max: f64,
    /// Pairs `[S, W]`, S ascending from 0 to `s_max`, W not decreasing from 0 to `power_w`; `None` is linear.
    #[serde(default)]
    pub curve: Option<Vec<[f64; 2]>>,
    /// M8 (flood) is air assist.
    #[serde(default)]
    pub air_assist: bool,
}

impl LaserSpec {
    /// The optical watts of `s`: the curve between its points, or linear; S above `s_max` counts as `s_max`.
    #[must_use]
    pub fn watts(&self, s: SpindleS) -> f64 {
        let s = s.as_f64().clamp(0.0, self.s_max);
        let Some(curve) = &self.curve else {
            return self.power_w * s / self.s_max;
        };
        let upper = curve.partition_point(|point| point[0] < s);
        match (
            upper.checked_sub(1).and_then(|i| curve.get(i)),
            curve.get(upper),
        ) {
            (Some(&[s0, w0]), Some(&[s1, w1])) if s1 > s0 => w0 + (w1 - w0) * (s - s0) / (s1 - s0),
            (_, Some(&[_, w])) | (Some(&[_, w]), None) => w,
            (None, None) => 0.0,
        }
    }

    /// S as a share of `s_max`, 0 to 1.
    #[must_use]
    pub fn fraction(&self, s: SpindleS) -> f64 {
        (s.as_f64() / self.s_max).clamp(0.0, 1.0)
    }

    /// The lines that make grblHAL a laser: laser mode, S of full power, S of no power.
    #[must_use]
    pub fn setup_lines(&self) -> Vec<String> {
        vec![
            "$32=1".to_owned(),
            format!("$30={}", self.s_max),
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
