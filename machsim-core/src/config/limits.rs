//! Reads the axis keys `max_rate`, `max_accel`, `lost_plus`, `lost_minus` of the machine file into the limits at which an axis stalls.

use toml::{Spanned, Value};

use super::machine::RawAxis;
use super::{ConfigError, Source};
use crate::slip::{LOST_MAX, LOST_MINUS_DEFAULT, LOST_PLUS_DEFAULT, StallLimits};

/// The largest `max_rate` (mm/min).
const RATE_MAX: f64 = 1_000_000.0;
/// The range of `max_accel` (mm/s²).
const ACCEL: (f64, f64) = (1.0, 1_000_000.0);

/// The stall limits of every axis that has a `max_rate` or a `max_accel`, in the order of `raw` (spec ds2m part A).
pub(super) fn limits_of(
    source: &Source<'_>,
    raw: &[Option<&RawAxis>],
) -> Result<Vec<Option<StallLimits>>, ConfigError> {
    raw.iter()
        .flatten()
        .map(|axis| axis_limits(source, axis))
        .collect()
}

fn axis_limits(source: &Source<'_>, raw: &RawAxis) -> Result<Option<StallLimits>, ConfigError> {
    let max_rate = raw
        .max_rate
        .as_ref()
        .map(|value| number(source, "max_rate", value, (0.0, RATE_MAX), " mm/min"))
        .transpose()?;
    let max_accel = raw
        .max_accel
        .as_ref()
        .map(|value| number(source, "max_accel", value, ACCEL, " mm/s^2"))
        .transpose()?;
    let lost_plus = lost_of(
        source,
        "lost_plus",
        raw.lost_plus.as_ref(),
        LOST_PLUS_DEFAULT,
    )?;
    let lost_minus = lost_of(
        source,
        "lost_minus",
        raw.lost_minus.as_ref(),
        LOST_MINUS_DEFAULT,
    )?;
    if max_rate.is_none() && max_accel.is_none() {
        let loose = [
            ("lost_plus", &raw.lost_plus),
            ("lost_minus", &raw.lost_minus),
        ];
        if let Some((key, Some(value))) = loose.into_iter().find(|(_, value)| value.is_some()) {
            return Err(source.error(
                &value.span(),
                format!("`{key}` needs `max_rate` or `max_accel` on the axis"),
            ));
        }
        return Ok(None);
    }
    Ok(Some(StallLimits {
        max_rate,
        max_accel,
        lost_plus,
        lost_minus,
    }))
}

/// A number in `range`; for `max_rate` the lower end (0) is excluded.
fn number(
    source: &Source<'_>,
    key: &str,
    value: &Spanned<Value>,
    (min, max): (f64, f64),
    unit: &str,
) -> Result<f64, ConfigError> {
    #[allow(clippy::cast_precision_loss)]
    let found = match value.get_ref() {
        Value::Integer(number) => Some(*number as f64),
        Value::Float(number) => Some(*number),
        _ => None,
    };
    let above = |v: f64| if min == 0.0 { v > 0.0 } else { v >= min };
    match found {
        Some(v) if v.is_finite() && above(v) && v <= max => Ok(v),
        Some(v) => Err(source.error(
            &value.span(),
            format!(
                "`{key}` is {v}{unit}; allowed: {} and at most {max}{unit}",
                if min == 0.0 {
                    "above 0".to_owned()
                } else {
                    format!("at least {min}")
                }
            ),
        )),
        None => Err(source.error(
            &value.span(),
            format!("`{key}` is {}; allowed: a number", kind(value.get_ref())),
        )),
    }
}

/// `lost_plus` or `lost_minus`: whole steps, 0 to 100 000; the default when the key is left out.
fn lost_of(
    source: &Source<'_>,
    key: &str,
    value: Option<&Spanned<Value>>,
    default: u32,
) -> Result<u32, ConfigError> {
    let Some(value) = value else {
        return Ok(default);
    };
    match value.get_ref() {
        Value::Integer(steps) => u32::try_from(*steps)
            .ok()
            .filter(|steps| *steps <= LOST_MAX)
            .ok_or_else(|| {
                source.error(
                    &value.span(),
                    format!("`{key}` is {steps}; allowed: 0 to {LOST_MAX}"),
                )
            }),
        other => Err(source.error(
            &value.span(),
            format!(
                "`{key}` is {}; allowed: a whole number of steps, 0 to {LOST_MAX}",
                kind(other)
            ),
        )),
    }
}

/// What a value is, for the message of a key of the wrong type.
fn kind(value: &Value) -> String {
    match value {
        Value::String(text) => format!("\"{text}\""),
        Value::Integer(number) => number.to_string(),
        Value::Float(number) => number.to_string(),
        Value::Boolean(flag) => flag.to_string(),
        Value::Datetime(_) => "a date".to_owned(),
        Value::Array(_) => "a list".to_owned(),
        Value::Table(_) => "a table".to_owned(),
    }
}
