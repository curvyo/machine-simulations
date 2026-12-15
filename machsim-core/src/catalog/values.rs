//! Small readers of TOML values for the entry reader: numbers, text, choices and the table lookup.

use std::borrow::Cow;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

type Key<'i> = Spanned<Cow<'i, str>>;
type Val<'i> = Spanned<DeValue<'i>>;

/// The entry `name` of `table`, with its key.
pub(super) fn find<'t, 'i>(
    table: &'t DeTable<'i>,
    name: &str,
) -> Option<(&'t Key<'i>, &'t Val<'i>)> {
    table.iter().find(|(key, _)| key.get_ref() == name)
}

/// A TOML number as `f64`.
pub(super) fn number(value: &DeValue<'_>) -> Option<f64> {
    match value {
        // A value past 2^53 is no machine value; the rounding does not matter for the rules below.
        #[allow(clippy::cast_precision_loss)]
        DeValue::Integer(int) => i64::from_str_radix(int.as_str(), int.radix())
            .ok()
            .map(|n| n as f64),
        DeValue::Float(float) => float.as_str().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    }
}

pub(super) fn text(value: &DeValue<'_>) -> Option<String> {
    match value {
        DeValue::String(text) => Some(text.to_string()),
        _ => None,
    }
}

/// `n` numbers in an array.
pub(super) fn numbers<const N: usize>(value: &DeValue<'_>) -> Option<[f64; N]> {
    let DeValue::Array(items) = value else {
        return None;
    };
    let all: Vec<f64> = items
        .iter()
        .map(|item| number(item.get_ref()))
        .collect::<Option<_>>()?;
    all.try_into().ok()
}

pub(super) fn one_of(value: &DeValue<'_>, words: &[&str]) -> Result<String, String> {
    match value {
        DeValue::String(word) if words.contains(&word.as_ref()) => Ok(word.to_string()),
        _ => Err(format!("must be one of {}", words.join(", "))),
    }
}

pub(super) fn above_zero(value: &DeValue<'_>, what: &str) -> Result<f64, String> {
    number(value)
        .filter(|n| *n > 0.0)
        .ok_or_else(|| format!("must be {what} above 0"))
}

pub(super) fn truth(value: &DeValue<'_>) -> Result<bool, String> {
    value
        .as_bool()
        .ok_or_else(|| "must be true or false".to_owned())
}
