//! Reads the replies of grblHAL to `?`, `$$`, `$#` and `$G` into the values the state dump holds.

use std::collections::BTreeMap;

use serde::{Serialize, Serializer};

use crate::{FeedRate, Mm, SpindleSpeed};

/// A reply value rounded to the 0.001 mm the dump promises; never a negative zero.
fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0 + 0.0
}

fn numbers(text: &str) -> Option<Vec<f64>> {
    text.split(',')
        .map(|part| part.trim().parse::<f64>().ok().map(round3))
        .collect()
}

/// Lengths as the firmware printed them: mm, or inches when it was set to report them (`$13=1`).
fn lengths(text: &str) -> Option<Vec<Mm>> {
    numbers(text).map(|values| values.into_iter().map(Mm).collect())
}

/// The last `?` reply: raw, and the parts the dump shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Status {
    /// The line as the firmware printed it, without its line end.
    pub raw: String,
    /// The state word, e.g. `Idle`, `Alarm`, `Door:1`.
    pub state: String,
    /// `MPos:`, if the report has it (in the unit the firmware reports in).
    pub mpos: Option<Vec<Mm>>,
    /// `WPos:`, if the report has it.
    pub wpos: Option<Vec<Mm>>,
    /// `WCO:`, if the report has it.
    pub wco: Option<Vec<Mm>>,
    /// The input pins that are active (`Pn:`), empty when none.
    pub pins: String,
    /// The programmed feed rate of `FS:` or `F:`.
    pub feed: Option<FeedRate>,
    /// The spindle speed of `FS:`.
    pub speed: Option<SpindleSpeed>,
}

/// Reads a status report line (`<Idle|MPos:0.000,0.000,0.000|FS:0,0>`); `None` when it is not one.
#[must_use]
pub fn parse_status(line: &str) -> Option<Status> {
    let inner = line.trim().strip_prefix('<')?.strip_suffix('>')?;
    let mut fields = inner.split('|');
    let state = fields.next()?.to_owned();
    let mut status = Status {
        raw: line.trim().to_owned(),
        state,
        mpos: None,
        wpos: None,
        wco: None,
        pins: String::new(),
        feed: None,
        speed: None,
    };
    for field in fields {
        let Some((key, value)) = field.split_once(':') else {
            continue;
        };
        match key {
            "MPos" => status.mpos = lengths(value),
            "WPos" => status.wpos = lengths(value),
            "WCO" => status.wco = lengths(value),
            "Pn" => value.clone_into(&mut status.pins),
            "FS" => {
                let parts = numbers(value).unwrap_or_default();
                status.feed = parts.first().copied().map(FeedRate);
                status.speed = parts.get(1).copied().map(SpindleSpeed);
            }
            "F" => {
                status.feed = numbers(value).and_then(|parts| parts.first().copied().map(FeedRate));
            }
            _ => {}
        }
    }
    Some(status)
}

/// The settings of a `$$` reply: number to value text as printed.
#[must_use]
pub fn parse_settings(lines: &[String]) -> BTreeMap<u32, String> {
    lines
        .iter()
        .filter_map(|line| {
            let (number, value) = line.trim().strip_prefix('$')?.split_once('=')?;
            Some((number.parse().ok()?, value.to_owned()))
        })
        .collect()
}

/// A probe result of `$#`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Probe {
    /// Where the probe stopped.
    pub position: Vec<Mm>,
    /// The last probe cycle found contact.
    pub ok: bool,
}

/// One entry of `$#`.
#[derive(Clone, Debug, PartialEq)]
pub enum Offset {
    /// Coordinates (`G54`, `G28`, `TLO`, ...).
    Coordinates(Vec<Mm>),
    /// `PRB`.
    Probe(Probe),
}

impl Serialize for Offset {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Offset::Coordinates(values) => values.serialize(serializer),
            Offset::Probe(probe) => probe.serialize(serializer),
        }
    }
}

/// The `$#` entries by name in the order the firmware printed them.
#[derive(Clone, Debug, PartialEq)]
pub struct Offsets(pub Vec<(String, Offset)>);

impl Serialize for Offsets {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (name, offset) in &self.0 {
            map.serialize_entry(name, offset)?;
        }
        map.end()
    }
}

/// Reads the lines of a `$#` reply (`[G54:0.000,0.000,0.000]`, `[PRB:0.000,0.000,0.000:1]`); other lines are left out.
#[must_use]
pub fn parse_offsets(lines: &[String]) -> Offsets {
    let entries = lines.iter().filter_map(|line| {
        let inner = line.trim().strip_prefix('[')?.strip_suffix(']')?;
        let (name, value) = inner.split_once(':')?;
        if name == "PRB" {
            let (position, flag) = value.rsplit_once(':')?;
            let probe = Probe {
                position: lengths(position)?,
                ok: flag == "1",
            };
            return Some((name.to_owned(), Offset::Probe(probe)));
        }
        Some((name.to_owned(), Offset::Coordinates(lengths(value)?)))
    });
    Offsets(entries.collect())
}

/// The tool number of the `T` word of a `$G` reply (`[GC:G0 G54 ... M5 M9 T2 F0 S0.]`).
#[must_use]
pub fn parser_tool(line: &str) -> Option<u32> {
    line.trim()
        .strip_prefix("[GC:")?
        .split_whitespace()
        .find_map(|word| word.strip_prefix('T')?.parse().ok())
}
