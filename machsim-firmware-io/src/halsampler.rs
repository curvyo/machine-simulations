//! Turns the text that `halsampler -t` prints for the machsim LinuxCNC config into the event file.

use std::fmt::Write as _;

/// Why a `halsampler` text could not be converted.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SamplerError {
    /// `halsampler` printed `overrun`: the sampler's FIFO was full and samples are lost, so the steps are too.
    #[error("halsampler line {line}: sampler overrun, samples were lost")]
    Overrun {
        /// 1-based line number.
        line: usize,
    },
    /// A line is not a sample row of the machsim config.
    #[error("halsampler line {line}: {reason}")]
    BadLine {
        /// 1-based line number.
        line: usize,
        /// What is wrong.
        reason: &'static str,
    },
}

/// The pins of one row: tag, ten bits, spindle speed, tool number, in-position (`machsim-3axis.hal`).
const COLUMNS: usize = 14;
/// The tick rate of the event file, which the grblHAL tap also uses.
const TICKS_PER_SECOND: u128 = 16_000_000;

/// What one row says, minus the tag.
#[derive(Clone, Copy, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
struct Row {
    step: [bool; 3],
    dir: [bool; 3],
    spindle_on: bool,
    spindle_reverse: bool,
    flood: bool,
    mist: bool,
    rpm: u64,
    tool: i64,
    idle: bool,
}

impl Row {
    /// The state before the first sample: everything off, tool 0, nothing moving.
    const START: Row = Row {
        step: [false; 3],
        dir: [false; 3],
        spindle_on: false,
        spindle_reverse: false,
        flood: false,
        mist: false,
        rpm: 0,
        tool: 0,
        idle: true,
    };
}

/// Converts `halsampler -t` output row by row, so that a run does not have to hold its text in memory.
pub struct Converter {
    base_period_ns: u64,
    previous: Row,
    line: usize,
}

impl Converter {
    /// A converter for a sampler that runs once per `base_period_ns`; the state before the first row is "idle,
    /// everything off, tool 0".
    #[must_use]
    pub fn new(base_period_ns: u64) -> Converter {
        Converter {
            base_period_ns,
            previous: Row::START,
            line: 0,
        }
    }

    /// Appends the events of one `halsampler` line (none when nothing changed, or the line is blank) to `out`.
    ///
    /// # Errors
    /// An `overrun` line or a row that does not have the config's columns.
    pub fn push_line(&mut self, line: &str, out: &mut String) -> Result<(), SamplerError> {
        self.line += 1;
        let line = line.trim();
        if line.is_empty() {
            return Ok(());
        }
        if line == "overrun" {
            return Err(SamplerError::Overrun { line: self.line });
        }
        let (sample, row) = parse_row(line, self.line)?;
        let tick =
            u128::from(sample) * u128::from(self.base_period_ns) * TICKS_PER_SECOND / 1_000_000_000;
        write_changes(out, tick, &self.previous, &row);
        self.previous = row;
        Ok(())
    }
}

/// Converts the whole text of `halsampler -t` (one row per base period) to event lines, one per change.
///
/// A step is a rising edge of a `stepgen.N.step` bit, its direction the `dir` bit of the same row (set = negative); the
/// time of a row is its sample index times `base_period_ns`, in the 16 MHz ticks of the event file. The in-position pin
/// becomes the idle markers `I 1` and `I 0`.
///
/// # Errors
/// An `overrun` line or a row that does not have the config's columns.
pub fn halsampler_to_events(text: &str, base_period_ns: u64) -> Result<String, SamplerError> {
    let mut out = String::new();
    let mut converter = Converter::new(base_period_ns);
    for line in text.lines() {
        converter.push_line(line, &mut out)?;
    }
    Ok(out)
}

fn write_changes(out: &mut String, tick: u128, before: &Row, now: &Row) {
    // invariant: writing to a String cannot fail.
    if now.idle != before.idle {
        let _ = writeln!(out, "{tick} I {}", u8::from(now.idle));
    }
    if now.tool != before.tool {
        let _ = writeln!(out, "{tick} T {}", now.tool);
    }
    if (now.spindle_on, now.spindle_reverse, now.rpm)
        != (before.spindle_on, before.spindle_reverse, before.rpm)
    {
        let _ = writeln!(
            out,
            "{tick} M {} {} {}",
            u8::from(now.spindle_on),
            u8::from(now.spindle_reverse),
            now.rpm
        );
    }
    if (now.flood, now.mist) != (before.flood, before.mist) {
        let _ = writeln!(
            out,
            "{tick} C {} {}",
            u8::from(now.flood),
            u8::from(now.mist)
        );
    }
    let mut stepped = 0_u8;
    let mut negative = 0_u8;
    for axis in 0..3 {
        if now.step[axis] && !before.step[axis] {
            stepped |= 1 << axis;
            if now.dir[axis] {
                negative |= 1 << axis;
            }
        }
    }
    if stepped != 0 {
        let _ = writeln!(out, "{tick} S {stepped} {negative}");
    }
}

fn parse_row(line: &str, number: usize) -> Result<(u64, Row), SamplerError> {
    let error = |reason| SamplerError::BadLine {
        line: number,
        reason,
    };
    let fields: Vec<&str> = line.split_whitespace().collect();
    if fields.len() != COLUMNS {
        return Err(error(
            "not 14 columns (tag, 10 bits, speed, tool, in-position)",
        ));
    }
    let sample = fields[0]
        .parse()
        .map_err(|_| error("sample index is not a number"))?;
    let bit = |column: usize| match fields[column] {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(error("a bit column is not 0 or 1")),
    };
    let speed: f64 = fields[11]
        .parse()
        .map_err(|_| error("spindle speed is not a number"))?;
    if !speed.is_finite() {
        return Err(error("spindle speed is not finite"));
    }
    // invariant: the speed is finite and clamped to the range of u32 before the cast.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rpm = speed.abs().round().min(f64::from(u32::MAX)) as u64;
    Ok((
        sample,
        Row {
            step: [bit(1)?, bit(3)?, bit(5)?],
            dir: [bit(2)?, bit(4)?, bit(6)?],
            spindle_on: bit(7)?,
            spindle_reverse: bit(8)?,
            flood: bit(9)?,
            mist: bit(10)?,
            rpm,
            tool: fields[12]
                .parse()
                .map_err(|_| error("tool number is not a number"))?,
            idle: bit(13)?,
        },
    ))
}
