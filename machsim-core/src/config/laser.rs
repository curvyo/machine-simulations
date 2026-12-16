//! The machine file's `kind` and `[laser]` table (spec qrdr part B).

use serde::Deserialize;
use toml::Spanned;

use super::{ConfigError, Source};
use crate::laser::{CURVE_POINTS, POWER_W_MAX, S_MAX_RANGE};
use crate::{CurvePoint, LaserSpec, MachineKind, SScale, Watts};

/// Two S values within this are the same S (a curve's last point is `s_max`).
const S_TOLERANCE: f64 = 1e-9;
/// The default of `s_max` (grblHAL's `$30` default).
const S_MAX_DEFAULT: f64 = 1000.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawLaser {
    power_w: Spanned<f64>,
    s_max: Option<Spanned<f64>>,
    curve: Option<Spanned<Vec<[f64; 2]>>>,
    air_assist: Option<bool>,
}

/// `kind`: `"mill"` (the default) or `"laser"`.
pub(super) fn kind_of(
    source: &Source<'_>,
    raw: Option<&Spanned<String>>,
) -> Result<MachineKind, ConfigError> {
    match raw.map(|kind| (kind.get_ref().as_str(), kind.span())) {
        None | Some(("mill", _)) => Ok(MachineKind::Mill),
        Some(("laser", _)) => Ok(MachineKind::Laser),
        Some((other, span)) => Err(source.error(
            &span,
            format!("`kind` is \"{other}\"; allowed: \"mill\" or \"laser\""),
        )),
    }
}

/// The head of a laser machine; the table's span names the place of an error about the table as a whole.
pub(super) fn laser_of(source: &Source<'_>, raw: &RawLaser) -> Result<LaserSpec, ConfigError> {
    let power_w = source.positive(&raw.power_w, "power_w", POWER_W_MAX, " W")?;
    let s_max = match &raw.s_max {
        Some(value) => source.within(value, "s_max", S_MAX_RANGE, "")?,
        None => S_MAX_DEFAULT,
    };
    let curve = match &raw.curve {
        Some(curve) => Some(curve_of(source, curve, power_w, s_max)?),
        None => None,
    };
    Ok(LaserSpec {
        s_max_assumed: raw.s_max.is_none(),
        air_assist_assumed: raw.air_assist.is_none(),
        power_w: Watts(power_w),
        s_max: SScale(s_max),
        curve,
        air_assist: raw.air_assist.unwrap_or(false),
    })
}

fn curve_of(
    source: &Source<'_>,
    curve: &Spanned<Vec<[f64; 2]>>,
    power_w: f64,
    s_max: f64,
) -> Result<Vec<CurvePoint>, ConfigError> {
    let points = curve.get_ref();
    let bad = |message: String| source.error(&curve.span(), format!("`curve` {message}"));
    if !(CURVE_POINTS.0..=CURVE_POINTS.1).contains(&points.len()) {
        return Err(bad(format!(
            "has {} points; allowed: {} to {}",
            points.len(),
            CURVE_POINTS.0,
            CURVE_POINTS.1
        )));
    }
    if points.iter().flatten().any(|v| !v.is_finite()) {
        return Err(bad("holds a number that is not finite".to_owned()));
    }
    if points[0][0].abs() > S_TOLERANCE {
        return Err(bad(format!(
            "starts at S {}; the first S must be 0",
            points[0][0]
        )));
    }
    if (points[points.len() - 1][0] - s_max).abs() > S_TOLERANCE {
        return Err(bad(format!(
            "ends at S {}; the last S must be `s_max` ({s_max})",
            points[points.len() - 1][0]
        )));
    }
    for pair in points.windows(2) {
        if pair[1][0] <= pair[0][0] {
            return Err(bad(format!(
                "has S {} after S {}; S must rise strictly",
                pair[1][0], pair[0][0]
            )));
        }
        if pair[1][1] < pair[0][1] {
            return Err(bad(format!(
                "falls from {} W to {} W; W must not decrease",
                pair[0][1], pair[1][1]
            )));
        }
    }
    if points
        .iter()
        .any(|point| point[1] < 0.0 || point[1] > power_w)
    {
        return Err(bad(format!("has a W outside 0 to `power_w` ({power_w} W)")));
    }
    Ok(points.iter().copied().map(CurvePoint::from).collect())
}
