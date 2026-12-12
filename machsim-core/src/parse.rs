//! Parser of the firmware tap's event file, one event per line.
//!
//! Lines: `<tick> S <step_bits> <dir_bits>`, `<tick> M <on> <ccw> <rpm>`, `<tick> C <flood> <mist>`,
//! `<tick> T <tool>`, `<tick> I <0|1>` (idle marker, spec yq50), `<tick> P <0|1>` (probe input, spec n030; files without these parse as before); a set direction bit
//! means negative. Blank lines are ignored.

use std::str::{FromStr, SplitWhitespace};

use crate::{AxisMask, ClockRate, FirmwareEvent, Rpm, Ticks, ToolNumber};

/// A line of the event file that could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("event file line {line}: {kind}")]
pub struct ParseError {
    /// 1-based line number in the text, blank lines counted.
    pub line: usize,
    /// What is wrong with it.
    pub kind: ParseErrorKind,
}

/// What is wrong with an event line.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ParseErrorKind {
    /// The tag is not `S`, `M`, `C`, `T`, `I` or `P`.
    #[error("unknown event tag `{0}`")]
    UnknownTag(String),
    /// The line ends before this field.
    #[error("missing {0}")]
    MissingField(&'static str),
    /// Text after the last field.
    #[error("unexpected extra field `{0}`")]
    UnexpectedField(String),
    /// A field that must be a number is not.
    #[error("{field} `{text}` is not a number")]
    BadNumber {
        /// Which field.
        field: &'static str,
        /// The text found.
        text: String,
    },
    /// A flag that must be 0 or 1 is not.
    #[error("{field} `{text}` is not 0 or 1")]
    BadFlag {
        /// Which field.
        field: &'static str,
        /// The text found.
        text: String,
    },
    /// A step event without any axis.
    #[error("step mask is 0")]
    EmptyStepMask,
    /// The tick is smaller than the one of the line before.
    #[error("tick {tick} is before the previous tick {previous}")]
    TickWentBack {
        /// This line's tick.
        tick: u64,
        /// The tick of the previous event line.
        previous: u64,
    },
}

/// Parses an event file; events keep the order of the file (equal ticks stay in file order).
///
/// # Errors
/// The first bad line, with its number; later lines are not looked at.
pub fn parse_events(text: &str, clock: ClockRate) -> Result<Vec<FirmwareEvent>, ParseError> {
    let mut events = Vec::new();
    let mut previous: Option<u64> = None;
    for (index, raw) in text.lines().enumerate() {
        if raw.trim().is_empty() {
            continue;
        }
        let error = |kind| ParseError {
            line: index + 1,
            kind,
        };
        let (tick, event) = parse_line(raw, clock).map_err(error)?;
        if let Some(previous) = previous
            && tick < previous
        {
            return Err(error(ParseErrorKind::TickWentBack { tick, previous }));
        }
        previous = Some(tick);
        events.push(event);
    }
    Ok(events)
}

fn parse_line(line: &str, clock: ClockRate) -> Result<(u64, FirmwareEvent), ParseErrorKind> {
    let mut fields = line.split_whitespace();
    let tick: u64 = number(&mut fields, "tick")?;
    let at = Ticks(tick).to_ns(clock);
    let tag = fields.next().ok_or(ParseErrorKind::MissingField("tag"))?;
    let event = match tag {
        "S" => {
            let axes: u8 = number(&mut fields, "step mask")?;
            let dir: u8 = number(&mut fields, "direction mask")?;
            if axes == 0 {
                return Err(ParseErrorKind::EmptyStepMask);
            }
            // The firmware's direction register keeps the bits of axes that did not step.
            FirmwareEvent::Step {
                at,
                axes: AxisMask(axes),
                negative: AxisMask(dir & axes),
            }
        }
        "M" => FirmwareEvent::Spindle {
            at,
            on: flag(&mut fields, "on")?,
            ccw: flag(&mut fields, "ccw")?,
            rpm: Rpm(number(&mut fields, "rpm")?),
        },
        "C" => FirmwareEvent::Coolant {
            at,
            flood: flag(&mut fields, "flood")?,
            mist: flag(&mut fields, "mist")?,
        },
        "T" => FirmwareEvent::ToolChanged {
            at,
            tool: ToolNumber(number(&mut fields, "tool")?),
        },
        "P" => FirmwareEvent::Probe {
            at,
            triggered: flag(&mut fields, "triggered")?,
        },
        "I" => FirmwareEvent::Idle {
            at,
            idle: flag(&mut fields, "idle")?,
        },
        other => return Err(ParseErrorKind::UnknownTag(other.to_owned())),
    };
    if let Some(extra) = fields.next() {
        return Err(ParseErrorKind::UnexpectedField(extra.to_owned()));
    }
    Ok((tick, event))
}

fn number<T: FromStr>(
    fields: &mut SplitWhitespace<'_>,
    field: &'static str,
) -> Result<T, ParseErrorKind> {
    let text = fields.next().ok_or(ParseErrorKind::MissingField(field))?;
    text.parse().map_err(|_| ParseErrorKind::BadNumber {
        field,
        text: text.to_owned(),
    })
}

fn flag(fields: &mut SplitWhitespace<'_>, field: &'static str) -> Result<bool, ParseErrorKind> {
    match fields.next().ok_or(ParseErrorKind::MissingField(field))? {
        "0" => Ok(false),
        "1" => Ok(true),
        text => Err(ParseErrorKind::BadFlag {
            field,
            text: text.to_owned(),
        }),
    }
}
