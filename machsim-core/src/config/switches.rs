//! Reads the axis keys `start`, `limit_*`, `stop_*`, `limit_contact` of the machine file into a start position per axis, a switch list.

use toml::Spanned;

use super::machine::RawAxis;
use super::{ConfigError, Source};
use crate::switch::{Contact, End, Kind, SWITCH_ZONE, Switch};
use crate::{Axis, AxisConfig, Mm};

/// The power-on position of every axis and the switches of the axes that have `limit_min`, `limit_max`, `stop_min` or
/// `stop_max` (spec anjs parts A1 and A2). A switch may lie up to [`SWITCH_ZONE`] beyond the travel's end; the start stays
/// inside the travel.
pub(super) fn switches_of(
    source: &Source<'_>,
    raw: &[Option<&RawAxis>],
    axes: &[AxisConfig],
) -> Result<(Vec<Mm>, Vec<Switch>), ConfigError> {
    let mut starts = Vec::new();
    let mut switches: Vec<Switch> = Vec::new();
    // The Z of a laser without `[axis.z]` is absent in `raw` and in `axes` alike.
    for (index, (raw, axis)) in raw.iter().flatten().zip(axes).enumerate() {
        // At most three axes.
        let number = Axis(u8::try_from(index).unwrap_or(0));
        let travel = (axis.travel_min.0, axis.travel_max.0);
        let start = match &raw.start {
            Some(start) => source.within(start, "start", travel, " mm")?,
            None => 0.0,
        };
        starts.push(Mm(start));
        axis_switches(source, raw, number, travel, &mut switches)?;
    }
    Ok((starts, switches))
}

/// The limit and shut-off switches of one axis, appended to `switches`.
fn axis_switches(
    source: &Source<'_>,
    raw: &RawAxis,
    number: Axis,
    travel: (f64, f64),
    switches: &mut Vec<Switch>,
) -> Result<(), ConfigError> {
    let zone = (travel.0 - SWITCH_ZONE.0, travel.1 + SWITCH_ZONE.0);
    let contact = match &raw.limit_contact {
        Some(contact) => contact_of(source, contact, raw)?,
        None => Contact::No,
    };
    for (kind, low, high) in [
        (
            Kind::Limit,
            ("limit_min", &raw.limit_min),
            ("limit_max", &raw.limit_max),
        ),
        (
            Kind::Stop,
            ("stop_min", &raw.stop_min),
            ("stop_max", &raw.stop_max),
        ),
    ] {
        let found = [ends_of(source, low, zone)?, ends_of(source, high, zone)?];
        if let ([Some(min), Some(max)], Some(at)) = (found, high.1)
            && max <= min
        {
            return Err(source.error(
                &at.span(),
                format!("`{}` {max} mm must be above `{}` {min} mm", high.0, low.0),
            ));
        }
        for (end, at) in [(End::Min, found[0]), (End::Max, found[1])] {
            let Some(at) = at else { continue };
            if kind == Kind::Stop
                && switches
                    .iter()
                    .any(|other| other.axis == number && other.end == end)
            {
                return Err(shared_end(source, raw, end));
            }
            switches.push(Switch {
                axis: number,
                end,
                at: Mm(at),
                kind,
                contact,
            });
        }
    }
    Ok(())
}

/// The error for a shut-off switch at the end of an axis where a limit switch already is: one marker and one `Switch`
/// message per end of an axis, so the two need different ends.
fn shared_end(source: &Source<'_>, raw: &RawAxis, end: End) -> ConfigError {
    let (key, own_key, own) = if end == End::Min {
        ("stop_min", "limit_min", &raw.stop_min)
    } else {
        ("stop_max", "limit_max", &raw.stop_max)
    };
    let span = own.as_ref().map_or(0..0, Spanned::span);
    source.error(
        &span,
        format!("`{key}` is at the same end of the axis as `{own_key}`; a limit switch and a shut-off switch need different ends"),
    )
}

/// The position of one switch key when it is there and inside the switch zone.
fn ends_of(
    source: &Source<'_>,
    (key, value): (&'static str, &Option<Spanned<f64>>),
    zone: (f64, f64),
) -> Result<Option<f64>, ConfigError> {
    value
        .as_ref()
        .map(|value| source.within(value, key, zone, " mm"))
        .transpose()
}

/// `limit_contact`: `"no"`, or `"nc"` on an axis that has a limit switch to carry it (a shut-off switch has no contact
/// field in the inputs file; it shares the one limit input of its axis).
fn contact_of(
    source: &Source<'_>,
    contact: &Spanned<String>,
    raw: &RawAxis,
) -> Result<Contact, ConfigError> {
    match contact.get_ref().as_str() {
        "no" => Ok(Contact::No),
        "nc" if raw.limit_min.is_some() || raw.limit_max.is_some() => Ok(Contact::Nc),
        "nc" => Err(source.error(
            &contact.span(),
            "`limit_contact` \"nc\" needs `limit_min` or `limit_max` on the axis",
        )),
        other => Err(source.error(
            &contact.span(),
            format!("`limit_contact` is \"{other}\"; allowed: \"no\" or \"nc\""),
        )),
    }
}
