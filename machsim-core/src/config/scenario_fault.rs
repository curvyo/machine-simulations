//! The `[[fault]]` tables of a scenario file read to checked faults (spec kthx part B).

use serde::Deserialize;
use toml::{Spanned, Value};

use super::{ConfigError, Source};
use crate::fault::{
    Fault, FaultKind, GARBLE_BYTE_MAX, Garble, ID_MAX, LINE_MAX, Trigger, valid_id,
};

/// One `[[fault]]` table with every key a kind may have; which keys fit which kind is checked after the read, so that
/// the message can name the kind.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawFault {
    id: Option<Spanned<Value>>,
    kind: Option<Spanned<Value>>,
    line: Option<Spanned<Value>>,
    time: Option<Spanned<Value>>,
    position: Option<Spanned<Value>>,
    code: Option<Spanned<Value>>,
    bytes: Option<Spanned<Value>>,
    mode: Option<Spanned<Value>>,
    byte: Option<Spanned<Value>>,
    bit: Option<Spanned<Value>>,
    delay: Option<Spanned<Value>>,
}

/// The keys each kind owns besides `id`, `kind` and the trigger.
fn own_keys(kind: &str) -> &'static [&'static str] {
    match kind {
        "error" => &["code"],
        "drop" => &["bytes"],
        "garble" => &["mode", "byte", "bit"],
        _ => &[],
    }
}

/// Reads and checks every `[[fault]]` table: kinds, triggers, ranges, unique ids and lines.
pub(super) fn faults_of(
    source: &Source<'_>,
    tables: &[Spanned<RawFault>],
) -> Result<Vec<Fault>, ConfigError> {
    let mut faults: Vec<Fault> = Vec::with_capacity(tables.len());
    for (index, table) in tables.iter().enumerate() {
        let fault = fault_of(source, index, table)?;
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
        let Trigger::Line(line) = fault.trigger;
        if let Some(twin) = faults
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
        faults.push(fault);
    }
    Ok(faults)
}

fn fault_of(
    source: &Source<'_>,
    index: usize,
    table: &Spanned<RawFault>,
) -> Result<Fault, ConfigError> {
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
    if kind == "delay" {
        return Err(source.error(
            &kind_value.span(),
            "`kind` \"delay\" needs the simulated clock of spec kthx part D, which is not built",
        ));
    }
    if !FaultKind::NAMES.contains(&kind) {
        return Err(source.error(
            &kind_value.span(),
            format!("`kind` \"{}\" is not one of {kinds}", kind.escape_debug()),
        ));
    }
    let trigger = trigger_of(source, table)?;
    let id = match &raw.id {
        None => format!("fault-{index}"),
        Some(value) => id_of(source, value)?,
    };
    foreign_keys(source, raw, kind)?;
    let kind = kind_of(source, table, kind)?;
    Ok(Fault { id, kind, trigger })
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

/// Exactly one trigger; `time` and `position` belong to part D.
fn trigger_of(source: &Source<'_>, table: &Spanned<RawFault>) -> Result<Trigger, ConfigError> {
    let raw = table.get_ref();
    let given: Vec<(&str, &Spanned<Value>)> = [
        ("line", raw.line.as_ref()),
        ("time", raw.time.as_ref()),
        ("position", raw.position.as_ref()),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name, value?)))
    .collect();
    let mut given = given;
    given.sort_by_key(|(_, value)| value.span().start);
    let (name, value) = match given.as_slice() {
        [] => {
            return Err(source.error(
                &table.span(),
                format!("a `[[fault]]` needs one trigger: `line` (1 to {LINE_MAX})"),
            ));
        }
        [(first, _), (second, later), ..] => {
            return Err(source.error(
                &later.span(),
                format!("`{second}` and `{first}` are two triggers; a fault has exactly one"),
            ));
        }
        [one] => *one,
    };
    if name != "line" {
        return Err(source.error(
            &value.span(),
            format!("the trigger `{name}` needs the simulated clock of spec kthx part D, which is not built; use `line`"),
        ));
    }
    let line = whole(source, "line", value, (1, LINE_MAX))?;
    Ok(Trigger::Line(line))
}

/// A key that belongs to another kind (or to part D) is an error at the key.
fn foreign_keys(source: &Source<'_>, raw: &RawFault, kind: &str) -> Result<(), ConfigError> {
    let keys: [(&str, &Option<Spanned<Value>>); 6] = [
        ("code", &raw.code),
        ("bytes", &raw.bytes),
        ("mode", &raw.mode),
        ("byte", &raw.byte),
        ("bit", &raw.bit),
        ("delay", &raw.delay),
    ];
    for (key, value) in keys {
        let Some(value) = value else { continue };
        if !own_keys(kind).contains(&key) {
            let owner = ["error", "drop", "garble"]
                .into_iter()
                .find(|owner| own_keys(owner).contains(&key));
            let message = match owner {
                Some(owner) => {
                    format!("`{key}` is a key of kind \"{owner}\", not of kind \"{kind}\"")
                }
                None => format!("`{key}` needs spec kthx part D, which is not built"),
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
        _ => FaultKind::Reset,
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
