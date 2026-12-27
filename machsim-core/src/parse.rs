//! Parser of the firmware tap's event file, one event per line.
//!
//! Lines: `<tick> S <step_bits> <dir_bits>`, `<tick> M <on> <ccw> <S>`, `<tick> Q <S> <duty> <period>` (power change, spec qrdr; S with up to three decimals), `<tick> C <flood> <mist>`,
//! `<tick> T <tool>`, `<tick> U <tool>` (the tool the probe model measures with, spec zr2q part A-i), `<tick> I <0|1>` (idle marker, spec yq50), `<tick> P <0|1>` (probe input, spec n030),
//! `<tick> L <line>` (program line, spec 8s5x), `<tick> A <code>` (alarm raised), `<tick> F <n>` (fault point,
//! spec kthx), `<tick> N <letters>` (the inputs that are active, as `Pn:` prints them: `X`, `Y`, `Z` for limits, then
//! `R`, `H`, `S`, `D`, `E` for reset, hold, start, door and e-stop (spec anjs part B), or `-`),
//! `<tick> R <state>` (the firmware's state), `<tick> H <axes> <0|1>` (a homing cycle ended; spec anjs part A1) and
//! `<tick> O <x|y|z> <min|max>` (a shut-off switch took the power from the motors; part A2; files without these parse
//! as before), `<tick> W <text>` (a `[MSG:...]` line the firmware wrote, spec zr2q part A-iii; the text is everything after the
//! single space behind `W`, at most [`MESSAGE_MAX_BYTES`] bytes, no control character; a file without such lines parses as before); a set direction bit
//! means negative. `0 G <n> <text>` is line `n` of the program the run was made from: the block of such lines (1 up,
//! no gap) stands at tick 0 before every other event. Blank lines are ignored. [`parse_event_file_cut_short`] reads the file of a run that
//! ended and takes a last line that has no end of line and stops short as the end of a cut-short run: left out and named.

use std::borrow::Cow;
use std::str::{FromStr, SplitWhitespace};

use crate::homing::FirmwareState;
use crate::pin::PinMask;
use crate::switch::End;
use crate::{Axis, AxisMask, ClockRate, FirmwareEvent, Ns, Program, SpindleS, Ticks, ToolNumber};

/// The most bytes of text a `W` line may hold (spec zr2q part A-iii): the tap cuts a longer message here, never inside a
/// character, and the parser refuses a longer text.
pub const MESSAGE_MAX_BYTES: usize = 200;

/// The text of an event file's bytes: bytes that are not UTF-8 become U+FFFD, so that a firmware's text, or a file made by hand,
/// never stops a reader. The tap writes only valid UTF-8, so a file it wrote comes back unchanged (and without a copy).
#[must_use]
pub fn decode_event_bytes(bytes: &[u8]) -> Cow<'_, str> {
    String::from_utf8_lossy(bytes)
}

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
    /// The tag is not `S`, `M`, `Q`, `C`, `T`, `U`, `I`, `P`, `L`, `A`, `F`, `N`, `R`, `H`, `O`, `W` or `G`.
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
    /// A power-cut event whose axis is not `x`, `y` or `z`, or whose end is not `min` or `max`.
    #[error("power cut `{0}` is not `<x|y|z> <min|max>`")]
    BadSwitch(String),
    /// A firmware state the core does not know.
    #[error("unknown firmware state `{0}`")]
    UnknownState(String),
    /// Axis letters that are not `X`, `Y`, `Z` in order, or `-`.
    #[error("axes `{0}` are not letters X, Y, Z (then R, H, S, D, E for an input event) or `-`")]
    BadAxes(String),
    /// A step event without any axis.
    #[error("step mask is 0")]
    EmptyStepMask,
    /// A program line (`G`) that is not the next number (the block runs 1, 2, 3 ... without a gap).
    #[error("program line {found} where {expected} is next")]
    ProgramLineNumber {
        /// The number the block needs next.
        expected: u32,
        /// The number found.
        found: u32,
    },
    /// A program line after an event of another kind, or at a tick other than 0.
    #[error("program lines (`G`) belong at tick 0 before every other event")]
    ProgramPlace,
    /// The text of a `W` line is longer than [`MESSAGE_MAX_BYTES`] bytes.
    #[error("message text of {bytes} bytes is longer than the {MESSAGE_MAX_BYTES} the tap writes")]
    MessageTooLong {
        /// Its length in bytes.
        bytes: usize,
    },
    /// The text of a `W` line holds a control character (a line end, a tab, an escape, a C1 control, U+2028 or U+2029).
    #[error("message text has the control character U+{code:04X}")]
    MessageControl {
        /// The first control character's code point.
        code: u32,
    },
    /// The tick is smaller than the one of the line before.
    #[error("tick {tick} is before the previous tick {previous}")]
    TickWentBack {
        /// This line's tick.
        tick: u64,
        /// The tick of the previous event line.
        previous: u64,
    },
}

impl ParseErrorKind {
    /// Whether a valid line cut short can fail this way: it ends before a field, or inside the name of a state or switch.
    fn is_truncation(&self) -> bool {
        matches!(
            self,
            ParseErrorKind::MissingField(_)
                | ParseErrorKind::UnknownState(_)
                | ParseErrorKind::BadSwitch(_)
        )
    }
}

/// A parsed event file: the events and the program block, if the file has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventFile {
    /// The program the run was made from (`G` lines), if the file embeds it.
    pub program: Option<Program>,
    /// The events, in file order.
    pub events: Vec<FirmwareEvent>,
    /// The 1-based number of the last line when it had no end of line and stops short (before a field, or inside a state
    /// or switch name): the firmware was stopped in the middle of writing it (a cut-short run). The line is left out and everything before it is in `events`.
    pub cut: Option<usize>,
}

/// Parses an event file; events keep the order of the file (equal ticks stay in file order).
///
/// # Errors
/// The first bad line, with its number; later lines are not looked at.
pub fn parse_events(text: &str, clock: ClockRate) -> Result<Vec<FirmwareEvent>, ParseError> {
    parse_event_file(text, clock).map(|file| file.events)
}

/// [`parse_events`] that also returns the program block (`0 G <n> <text>` lines).
///
/// # Errors
/// The first bad line, with its number; later lines are not looked at.
pub fn parse_event_file(text: &str, clock: ClockRate) -> Result<EventFile, ParseError> {
    read_event_file(text, clock, false)
}

/// [`parse_event_file`] for the file of a run that has ended (a recorded file, a file the firmware wrote to its end): a
/// last line without its end of line that stops short (before a field, or inside a state or switch name) is where the
/// firmware was stopped, not a bad file. It is left out, its number is in [`EventFile::cut`], and everything before it is
/// kept. Any other bad line, the last one included, is an error as in [`parse_event_file`].
///
/// # Errors
/// The first bad line that is not such a cut, with its number.
pub fn parse_event_file_cut_short(text: &str, clock: ClockRate) -> Result<EventFile, ParseError> {
    read_event_file(text, clock, true)
}

fn read_event_file(text: &str, clock: ClockRate, cut_short: bool) -> Result<EventFile, ParseError> {
    let mut state = Reading {
        events: Vec::new(),
        program: Vec::new(),
        previous: None,
    };
    let mut cut = None;
    let last = text.lines().count();
    let unterminated = cut_short && !text.is_empty() && !text.ends_with('\n');
    for (index, raw) in text.lines().enumerate() {
        if raw.trim().is_empty() {
            continue;
        }
        if let Err(kind) = state.read(raw, clock) {
            // A last line without its end that stops short of a field is where the firmware was stopped, not a bad file.
            if unterminated && index + 1 == last && kind.is_truncation() {
                cut = Some(index + 1);
                break;
            }
            return Err(ParseError {
                line: index + 1,
                kind,
            });
        }
    }
    Ok(EventFile {
        program: (!state.program.is_empty()).then(|| Program::new(state.program)),
        events: state.events,
        cut,
    })
}

/// What the lines read so far have given.
struct Reading {
    events: Vec<FirmwareEvent>,
    program: Vec<String>,
    previous: Option<u64>,
}

impl Reading {
    /// Reads one non-blank line; nothing is changed when it fails.
    fn read(&mut self, raw: &str, clock: ClockRate) -> Result<(), ParseErrorKind> {
        if let Some((tick, rest)) = program_line(raw) {
            let misplaced = tick != "0" || !self.events.is_empty();
            let text = parse_program_line(rest, self.program.len(), misplaced)?;
            self.program.push(text);
            return Ok(());
        }
        let (tick, event) = parse_line(raw, clock)?;
        if let Some(previous) = self.previous
            && tick < previous
        {
            return Err(ParseErrorKind::TickWentBack { tick, previous });
        }
        self.previous = Some(tick);
        self.events.push(event);
        Ok(())
    }
}

/// The part of `text` up to its last end of line, and the 1-based number of the line after it when that has text: a line
/// the firmware is still writing, or where it was stopped. Blank text after the last end of line is no line.
#[must_use]
pub fn whole_lines(text: &str) -> (&str, Option<usize>) {
    let end = text.rfind('\n').map_or(0, |end| end + 1);
    let (whole, rest) = text.split_at(end);
    let line = (!rest.trim().is_empty()).then(|| whole.matches('\n').count() + 1);
    (whole, line)
}

/// The tick text and the part after the tag of a `<tick> G <n> <text>` line; `None` for other lines.
fn program_line(raw: &str) -> Option<(&str, &str)> {
    let (tick, rest) = raw.trim_start().split_once(char::is_whitespace)?;
    let rest = rest.trim_start();
    let after = rest.strip_prefix('G')?;
    // `G` must be a whole word: the tag, not the start of another one.
    if !after.is_empty() && !after.starts_with(char::is_whitespace) {
        return None;
    }
    Some((tick, after))
}

/// One program line: `<n> <text>` where the text is everything after the single space behind `n`.
fn parse_program_line(rest: &str, have: usize, misplaced: bool) -> Result<String, ParseErrorKind> {
    if misplaced {
        return Err(ParseErrorKind::ProgramPlace);
    }
    let rest = rest.trim_start();
    let (number, text) = rest.split_once(' ').unwrap_or((rest, ""));
    if number.is_empty() {
        return Err(ParseErrorKind::MissingField("program line number"));
    }
    let found: u32 = number.parse().map_err(|_| ParseErrorKind::BadNumber {
        field: "program line number",
        text: number.to_owned(),
    })?;
    let expected = u32::try_from(have + 1).unwrap_or(u32::MAX);
    if found != expected {
        return Err(ParseErrorKind::ProgramLineNumber { expected, found });
    }
    Ok(text.to_owned())
}

/// The tick text and the text of a `<tick> W <text>` line; `None` for other lines. The text is what follows the tag after
/// one space, kept exactly (spaces at its ends too); a line without the space has an empty text.
fn message_line(raw: &str) -> Option<(&str, &str)> {
    let (tick, rest) = raw.trim_start().split_once(char::is_whitespace)?;
    let after = rest.trim_start().strip_prefix('W')?;
    // `W` must be a whole word: the tag, not the start of another one.
    if !after.is_empty() && !after.starts_with(char::is_whitespace) {
        return None;
    }
    Some((tick, after.strip_prefix(' ').unwrap_or(after)))
}

/// The event of a `W` line's text, when it is within the bounds of [`MESSAGE_MAX_BYTES`] and has no control character.
fn message_event(at: Ns, text: &str) -> Result<FirmwareEvent, ParseErrorKind> {
    if text.len() > MESSAGE_MAX_BYTES {
        return Err(ParseErrorKind::MessageTooLong { bytes: text.len() });
    }
    if let Some(bad) = text
        .chars()
        .find(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err(ParseErrorKind::MessageControl { code: bad as u32 });
    }
    Ok(FirmwareEvent::Message {
        at,
        text: text.to_owned(),
    })
}

fn parse_line(line: &str, clock: ClockRate) -> Result<(u64, FirmwareEvent), ParseErrorKind> {
    if let Some((tick_text, text)) = message_line(line) {
        let tick: u64 = tick_text.parse().map_err(|_| ParseErrorKind::BadNumber {
            field: "tick",
            text: tick_text.to_owned(),
        })?;
        return Ok((tick, message_event(Ticks(tick).to_ns(clock), text)?));
    }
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
            s: spindle_s(&mut fields, "rpm")?,
        },
        "Q" => FirmwareEvent::Power {
            at,
            s: spindle_s(&mut fields, "S")?,
            duty: number(&mut fields, "duty")?,
            period: number(&mut fields, "period")?,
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
        "U" => FirmwareEvent::Mounted {
            at,
            tool: ToolNumber(number(&mut fields, "tool")?),
        },
        "P" => FirmwareEvent::Probe {
            at,
            triggered: flag(&mut fields, "triggered")?,
        },
        "L" => FirmwareEvent::Line {
            at,
            line: number(&mut fields, "line")?,
        },
        "A" => FirmwareEvent::Alarm {
            at,
            code: number(&mut fields, "alarm code")?,
        },
        "F" => FirmwareEvent::FaultPoint {
            at,
            n: number(&mut fields, "fault point")?,
        },
        "N" => {
            let (limits, controls) = input_letters(&mut fields)?;
            FirmwareEvent::Inputs {
                at,
                limits,
                controls,
            }
        }
        "R" => {
            let text = fields.next().ok_or(ParseErrorKind::MissingField("state"))?;
            FirmwareEvent::State {
                at,
                state: FirmwareState::parse(text)
                    .ok_or_else(|| ParseErrorKind::UnknownState(text.to_owned()))?,
            }
        }
        "H" => FirmwareEvent::Homed {
            at,
            axes: axis_letters(&mut fields, "axes")?,
            ok: flag(&mut fields, "success")?,
        },
        "O" => power_cut(at, &mut fields)?,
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

/// `<x|y|z> <min|max>` of an `O` event: the shut-off switch that took the power from the motors.
fn power_cut(at: Ns, fields: &mut SplitWhitespace<'_>) -> Result<FirmwareEvent, ParseErrorKind> {
    let axis = fields.next().ok_or(ParseErrorKind::MissingField("axis"))?;
    let end = fields.next().ok_or(ParseErrorKind::MissingField("end"))?;
    let bad = || ParseErrorKind::BadSwitch(format!("{axis} {end}"));
    Ok(FirmwareEvent::PowerCut {
        at,
        axis: Axis(match axis {
            "x" => 0,
            "y" => 1,
            "z" => 2,
            _ => return Err(bad()),
        }),
        end: match end {
            "min" => End::Min,
            "max" => End::Max,
            _ => return Err(bad()),
        },
    })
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

/// S as the firmware writes it: up to three decimals, read without a float (`12000` and `12000.000` are equal).
fn spindle_s(
    fields: &mut SplitWhitespace<'_>,
    field: &'static str,
) -> Result<SpindleS, ParseErrorKind> {
    let text = fields.next().ok_or(ParseErrorKind::MissingField(field))?;
    SpindleS::parse(text).map_err(|_| ParseErrorKind::BadNumber {
        field,
        text: text.to_owned(),
    })
}

/// The letters of an `N` event as `Pn:` prints them: the axes X, Y, Z, then the control inputs R, H, S, D, E, each in that
/// order and without repeats, or `-` for none.
fn input_letters(fields: &mut SplitWhitespace<'_>) -> Result<(AxisMask, PinMask), ParseErrorKind> {
    let text = fields.next().ok_or(ParseErrorKind::MissingField("axes"))?;
    if text == "-" {
        return Ok((AxisMask(0), PinMask(0)));
    }
    let split = text
        .find(|letter| !matches!(letter, 'X' | 'Y' | 'Z'))
        .unwrap_or(text.len());
    let (axes, pins) = text.split_at(split);
    let mut axes_fields = axes.split_whitespace();
    let limits = if axes.is_empty() {
        AxisMask(0)
    } else {
        axis_letters(&mut axes_fields, "axes")?
    };
    let controls =
        PinMask::from_letters(pins).ok_or_else(|| ParseErrorKind::BadAxes(text.to_owned()))?;
    Ok((limits, controls))
}

/// Axis letters in the order X, Y, Z (no repeats), or `-` for none.
fn axis_letters(
    fields: &mut SplitWhitespace<'_>,
    field: &'static str,
) -> Result<AxisMask, ParseErrorKind> {
    let text = fields.next().ok_or(ParseErrorKind::MissingField(field))?;
    if text == "-" {
        return Ok(AxisMask(0));
    }
    let mut mask = 0_u8;
    let mut last = None;
    for letter in text.chars() {
        let bit = match letter {
            'X' => 0_u8,
            'Y' => 1,
            'Z' => 2,
            _ => return Err(ParseErrorKind::BadAxes(text.to_owned())),
        };
        if last.is_some_and(|last| last >= bit) {
            return Err(ParseErrorKind::BadAxes(text.to_owned()));
        }
        last = Some(bit);
        mask |= 1 << bit;
    }
    Ok(AxisMask(mask))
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
