//! The `[[fault]]` tables of a scenario file read to checked faults (spec kthx part B).

use serde::Deserialize;
use toml::{Spanned, Value};

use super::scenario::At;
use super::{ConfigError, Source};
use crate::Mm;
use crate::fault::{
    DELAY_MAX_S, DURATION_MAX_S, Fault, FaultKind, GARBLE_BYTE_MAX, Garble, ID_MAX, LINE_MAX,
    Level, POINTS_MAX, Region, TIME_MAX_S, Trigger, ticks_of, valid_id,
};
use crate::pin::Pin;

/// Where the range of each axis of a `position` trigger stands in the file, for the check against the machine's travel
/// that comes when the machine is known.
pub type RangePlaces = [Option<At>; 3];

/// One `[[fault]]` table with every key a kind may have; which keys fit which kind is checked after the read, so that
/// the message can name the kind.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawFault {
    id: Option<Spanned<Value>>,
    kind: Option<Spanned<Value>>,
    line: Option<Spanned<Value>>,
    time: Option<Spanned<Value>>,
    position: Option<Spanned<RawPosition>>,
    code: Option<Spanned<Value>>,
    bytes: Option<Spanned<Value>>,
    mode: Option<Spanned<Value>>,
    byte: Option<Spanned<Value>>,
    bit: Option<Spanned<Value>>,
    delay: Option<Spanned<Value>>,
    pin: Option<Spanned<Value>>,
    level: Option<Spanned<Value>>,
    duration: Option<Spanned<Value>>,
}

/// The `position` table: a range per axis.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawPosition {
    x: Option<Spanned<Value>>,
    y: Option<Spanned<Value>>,
    z: Option<Spanned<Value>>,
}

/// The keys each kind owns besides `id`, `kind` and the trigger.
fn own_keys(kind: &str) -> &'static [&'static str] {
    match kind {
        "error" => &["code"],
        "drop" => &["bytes"],
        "garble" => &["mode", "byte", "bit"],
        "delay" => &["delay"],
        "input" => &["pin", "level", "duration"],
        _ => &[],
    }
}

/// Reads and checks every `[[fault]]` table: kinds, triggers, ranges, unique ids and lines. The places of the ranges of
/// `position` triggers come with the faults, one entry per fault.
pub(super) fn faults_of(
    source: &Source<'_>,
    tables: &[Spanned<RawFault>],
) -> Result<(Vec<Fault>, Vec<RangePlaces>), ConfigError> {
    let mut faults: Vec<Fault> = Vec::with_capacity(tables.len());
    let mut places: Vec<RangePlaces> = Vec::with_capacity(tables.len());
    for (index, table) in tables.iter().enumerate() {
        let (fault, here) = fault_of(source, index, table)?;
        let id_at = table
            .get_ref()
            .id
            .as_ref()
            .map_or(table.span(), Spanned::span);
        if let Some(twin) = faults.iter().find(|other| other.id == fault.id) {
            return Err(source.error(
                &id_at,
                format!(
                    "`id` \"{}\" is used twice; every fault has its own",
                    twin.id
                ),
            ));
        }
        if let Trigger::Line(line) = fault.trigger
            && let Some(twin) = faults
                .iter()
                .find(|other| other.trigger == Trigger::Line(line))
        {
            let line_at = table
                .get_ref()
                .line
                .as_ref()
                .map_or(table.span(), Spanned::span);
            return Err(source.error(
                &line_at,
                format!(
                    "`line` {line} is the line of fault \"{}\" already; one fault per line",
                    twin.id
                ),
            ));
        }
        if fault.needs_tap()
            && faults.iter().filter(|other| other.needs_tap()).count() == POINTS_MAX
        {
            return Err(source.error(
                &table.span(),
                format!("at most {POINTS_MAX} faults may stop the simulated clock (a `time` or `position` trigger, or kind \"delay\" or \"input\")"),
            ));
        }
        faults.push(fault);
        places.push(here);
    }
    Ok((faults, places))
}

fn fault_of(
    source: &Source<'_>,
    index: usize,
    table: &Spanned<RawFault>,
) -> Result<(Fault, RangePlaces), ConfigError> {
    let raw = table.get_ref();
    let kinds = FaultKind::NAMES.join(", ");
    let Some(kind_value) = &raw.kind else {
        return Err(source.error(
            &table.span(),
            format!("a `[[fault]]` needs `kind`, one of {kinds}"),
        ));
    };
    let Some(kind) = kind_value.get_ref().as_str() else {
        return Err(source.error(
            &kind_value.span(),
            format!("`kind` must be a string, one of {kinds}"),
        ));
    };
    if !FaultKind::NAMES.contains(&kind) {
        return Err(source.error(
            &kind_value.span(),
            format!("`kind` \"{}\" is not one of {kinds}", kind.escape_debug()),
        ));
    }
    let (trigger, places) = trigger_of(source, table)?;
    let id = match &raw.id {
        None => format!("fault-{index}"),
        Some(value) => id_of(source, value)?,
    };
    foreign_keys(source, raw, kind)?;
    let kind = kind_of(source, table, kind)?;
    Ok((Fault { id, kind, trigger }, places))
}

fn id_of(source: &Source<'_>, value: &Spanned<Value>) -> Result<String, ConfigError> {
    match value.get_ref().as_str() {
        Some(id) if valid_id(id) => Ok(id.to_owned()),
        _ => Err(source.error(
            &value.span(),
            format!("`id` must be a string of 1 to {ID_MAX} characters from a-z, 0-9 and `-`"),
        )),
    }
}

/// Exactly one trigger, and where the ranges of a `position` trigger stand.
fn trigger_of(
    source: &Source<'_>,
    table: &Spanned<RawFault>,
) -> Result<(Trigger, RangePlaces), ConfigError> {
    let raw = table.get_ref();
    let mut given: Vec<(&str, std::ops::Range<usize>)> = [
        ("line", raw.line.as_ref().map(Spanned::span)),
        ("time", raw.time.as_ref().map(Spanned::span)),
        ("position", raw.position.as_ref().map(Spanned::span)),
    ]
    .into_iter()
    .filter_map(|(name, span)| Some((name, span?)))
    .collect();
    given.sort_by_key(|(_, span)| span.start);
    match given.as_slice() {
        [] => Err(source.error(
            &table.span(),
            format!("a `[[fault]]` needs one trigger: `line` (1 to {LINE_MAX}), `time` (seconds) or `position`"),
        )),
        [(first, _), (second, later), ..] => Err(source.error(
            later,
            format!("`{second}` and `{first}` are two triggers; a fault has exactly one"),
        )),
        [("line", _)] => {
            let value = raw.line.as_ref().map(|value| whole(source, "line", value, (1, LINE_MAX)));
            Ok((Trigger::Line(value.transpose()?.unwrap_or(1)), [None; 3]))
        }
        [("time", _)] => {
            let value = raw.time.as_ref().map(|value| {
                number(source, "time", value, (0.0, TIME_MAX_S), false).map(ticks_of)
            });
            Ok((Trigger::Time(value.transpose()?.unwrap_or(0)), [None; 3]))
        }
        _ => {
            let Some(position) = &raw.position else {
                return Err(source.error(&table.span(), "a `[[fault]]` needs one trigger"));
            };
            let (region, places) = position_of(source, position)?;
            Ok((Trigger::Position(region), places))
        }
    }
}

/// `position = { x = [lo, hi], ... }`: at least one axis, each a pair of numbers with `lo` not above `hi`.
fn position_of(
    source: &Source<'_>,
    table: &Spanned<RawPosition>,
) -> Result<(Region, RangePlaces), ConfigError> {
    let raw = table.get_ref();
    let mut region = Region::default();
    let mut places: RangePlaces = [None; 3];
    for (index, (letter, value)) in [("x", &raw.x), ("y", &raw.y), ("z", &raw.z)]
        .into_iter()
        .enumerate()
    {
        let Some(value) = value else { continue };
        let range = range_of(source, letter, value)?;
        region.axes[index] = Some(range);
        let place = source.error(&value.span(), "");
        places[index] = Some((place.line, place.column));
    }
    if region.axes.iter().all(Option::is_none) {
        return Err(source.error(
            &table.span(),
            "`position` needs a range for at least one of `x`, `y`, `z`",
        ));
    }
    Ok((region, places))
}

fn range_of(
    source: &Source<'_>,
    letter: &str,
    value: &Spanned<Value>,
) -> Result<(Mm, Mm), ConfigError> {
    let shape = || {
        source.error(
            &value.span(),
            format!("`position.{letter}` must be `[lo, hi]`, two numbers in machine mm"),
        )
    };
    let Some([lo, hi]) = value
        .get_ref()
        .as_array()
        .map(Vec::as_slice)
        .and_then(|pair| <&[Value; 2]>::try_from(pair).ok())
    else {
        return Err(shape());
    };
    let number = |value: &Value| {
        value
            .as_float()
            .or_else(|| {
                // Whole numbers are written without a point; far inside the range f64 holds exactly.
                #[allow(clippy::cast_precision_loss)]
                value.as_integer().map(|whole| whole as f64)
            })
            .filter(|number| number.is_finite())
    };
    let (Some(lo), Some(hi)) = (number(lo), number(hi)) else {
        return Err(shape());
    };
    if lo > hi {
        return Err(source.error(
            &value.span(),
            format!("`position.{letter}` is [{lo}, {hi}]: `lo` must not be above `hi`"),
        ));
    }
    Ok((Mm(lo), Mm(hi)))
}

/// A key that belongs to another kind (or to part D) is an error at the key.
fn foreign_keys(source: &Source<'_>, raw: &RawFault, kind: &str) -> Result<(), ConfigError> {
    let keys: [(&str, &Option<Spanned<Value>>); 9] = [
        ("code", &raw.code),
        ("bytes", &raw.bytes),
        ("mode", &raw.mode),
        ("byte", &raw.byte),
        ("bit", &raw.bit),
        ("delay", &raw.delay),
        ("pin", &raw.pin),
        ("level", &raw.level),
        ("duration", &raw.duration),
    ];
    for (key, value) in keys {
        let Some(value) = value else { continue };
        if !own_keys(kind).contains(&key) {
            let owner = ["error", "drop", "garble", "delay", "input"]
                .into_iter()
                .find(|owner| own_keys(owner).contains(&key));
            let message = match owner {
                Some(owner) => {
                    format!("`{key}` is a key of kind \"{owner}\", not of kind \"{kind}\"")
                }
                None => format!("`{key}` is not a key of kind \"{kind}\""),
            };
            return Err(source.error(&value.span(), message));
        }
    }
    Ok(())
}

fn kind_of<'a>(
    source: &Source<'_>,
    table: &'a Spanned<RawFault>,
    kind: &str,
) -> Result<FaultKind, ConfigError> {
    let raw = table.get_ref();
    let need = |value: Option<&'a Spanned<Value>>, key: &str| {
        value.ok_or_else(|| {
            source.error(
                &table.span(),
                format!("kind \"{kind}\" needs the key `{key}`"),
            )
        })
    };
    Ok(match kind {
        "error" => {
            let code = whole(source, "code", need(raw.code.as_ref(), "code")?, (0, 255))?;
            FaultKind::Error {
                code: u8::try_from(code).unwrap_or(u8::MAX),
            }
        }
        "drop" => FaultKind::Drop {
            bytes: match &raw.bytes {
                None => 0,
                Some(value) => usize_of(whole(source, "bytes", value, (0, 4096))?),
            },
        },
        "garble" => FaultKind::Garble(garble_of(source, table)?),
        "stuck" => FaultKind::Stuck,
        "delay" => {
            let seconds = number(
                source,
                "delay",
                need(raw.delay.as_ref(), "delay")?,
                (0.0, DELAY_MAX_S),
                true,
            )?;
            FaultKind::Delay {
                ticks: ticks_of(seconds).max(1),
            }
        }
        "input" => input_of(source, table)?,
        _ => FaultKind::Reset,
    })
}

/// Kind `input` (spec anjs part B): `pin`, `level` and the optional `duration`.
fn input_of<'a>(
    source: &Source<'_>,
    table: &'a Spanned<RawFault>,
) -> Result<FaultKind, ConfigError> {
    let raw = table.get_ref();
    let need = |value: Option<&'a Spanned<Value>>, key: &str| {
        value.ok_or_else(|| {
            source.error(
                &table.span(),
                format!("kind \"input\" needs the key `{key}`"),
            )
        })
    };
    let pin_value = need(raw.pin.as_ref(), "pin")?;
    let pins = Pin::WORDS.join(", ");
    let Some(pin) = pin_value.get_ref().as_str().and_then(Pin::parse) else {
        let shown = pin_value.get_ref().as_str().map_or_else(
            || format!("`pin` must be a string, one of {pins}"),
            |word| format!("`pin` \"{}\" is not one of {pins}", word.escape_debug()),
        );
        return Err(source.error(&pin_value.span(), shown));
    };
    let level_value = need(raw.level.as_ref(), "level")?;
    let level = match (level_value.get_ref().as_str(), pin) {
        (Some("on"), _) => Level::On,
        (Some("off"), _) => Level::Off,
        (Some("auto"), Pin::Probe) => Level::Auto,
        (_, Pin::Probe) => {
            return Err(source.error(
                &level_value.span(),
                "`level` must be \"on\", \"off\" or \"auto\" for the pin \"probe\"",
            ));
        }
        _ => {
            return Err(source.error(&level_value.span(), "`level` must be \"on\" or \"off\""));
        }
    };
    if pin == Pin::Probe
        && let Some(duration) = &raw.duration
    {
        return Err(source.error(
            &duration.span(),
            "`duration` is not a key of the pin \"probe\": a probe forced stays until a fault sets it \"auto\"",
        ));
    }
    let duration = raw
        .duration
        .as_ref()
        .map(|value| number(source, "duration", value, (0.0, DURATION_MAX_S), true))
        .transpose()?
        .map(|seconds| ticks_of(seconds).max(1));
    Ok(FaultKind::Input {
        pin,
        level,
        duration,
    })
}

fn garble_of(source: &Source<'_>, table: &Spanned<RawFault>) -> Result<Garble, ConfigError> {
    let raw = table.get_ref();
    let Some(mode) = &raw.mode else {
        return Err(source.error(
            &table.span(),
            "kind \"garble\" needs the key `mode`, \"flip\" or \"truncate\"",
        ));
    };
    let byte_key = |what: &str| {
        raw.byte.as_ref().ok_or_else(|| {
            source.error(
                &table.span(),
                format!("mode \"{what}\" needs the key `byte`"),
            )
        })
    };
    match mode.get_ref().as_str() {
        Some("flip") => {
            let byte = whole(source, "byte", byte_key("flip")?, (0, GARBLE_BYTE_MAX))?;
            let Some(bit) = &raw.bit else {
                return Err(source.error(&table.span(), "mode \"flip\" needs the key `bit`"));
            };
            let bit = whole(source, "bit", bit, (0, 7))?;
            Ok(Garble::Flip {
                byte: usize_of(byte),
                bit: u8::try_from(bit).unwrap_or(0),
            })
        }
        Some("truncate") => {
            if let Some(bit) = &raw.bit {
                return Err(source.error(
                    &bit.span(),
                    "`bit` is a key of mode \"flip\", not of mode \"truncate\"",
                ));
            }
            let byte = whole(source, "byte", byte_key("truncate")?, (0, GARBLE_BYTE_MAX))?;
            Ok(Garble::Truncate {
                byte: usize_of(byte),
            })
        }
        _ => Err(source.error(&mode.span(), "`mode` must be \"flip\" or \"truncate\"")),
    }
}

/// A TOML integer or float in `min ..= max` (`min` itself is refused when `above_min`), as seconds.
fn number(
    source: &Source<'_>,
    key: &str,
    value: &Spanned<Value>,
    (min, max): (f64, f64),
    above_min: bool,
) -> Result<f64, ConfigError> {
    let parsed = value.get_ref().as_float().or_else(|| {
        // Whole numbers are written without a point; far inside the range f64 holds exactly.
        #[allow(clippy::cast_precision_loss)]
        value.get_ref().as_integer().map(|whole| whole as f64)
    });
    match parsed {
        Some(number)
            if number.is_finite()
                && number <= max
                && (number > min || (!above_min && number >= min)) =>
        {
            Ok(number)
        }
        Some(number) => Err(source.error(
            &value.span(),
            format!(
                "`{key}` is {number}; allowed: {} {min} to {max} seconds",
                if above_min { "above" } else { "from" }
            ),
        )),
        None => Err(source.error(
            &value.span(),
            format!("`{key}` must be a number of seconds"),
        )),
    }
}

fn usize_of(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// A TOML integer in `min ..= max`.
fn whole(
    source: &Source<'_>,
    key: &str,
    value: &Spanned<Value>,
    (min, max): (u64, u64),
) -> Result<u64, ConfigError> {
    let Some(number) = value.get_ref().as_integer() else {
        return Err(source.error(&value.span(), format!("`{key}` must be a whole number")));
    };
    u64::try_from(number)
        .ok()
        .filter(|number| (min..=max).contains(number))
        .ok_or_else(|| {
            source.error(
                &value.span(),
                format!("`{key}` is {number}; allowed: {min} to {max}"),
            )
        })
}
