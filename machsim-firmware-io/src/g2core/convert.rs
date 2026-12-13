//! Turns a g2core-sim run (its `--steps` file and `--out` recording) into the event file.
//!
//! Clock: g2core's DDA tick is 400 kHz, the event file's 16 MHz (x40, exact). Tick 0 is g2core's own tick 0, so the
//! start-up of the firmware (160 000 ticks) is plain time before the first record, as the opening `I 1` says.
//!
//! Where each event comes from:
//! - Steps (`S`): the `--steps` lines `<tick> <motor> <direction>` of motors 0 to 2, pulses of one tick in one line;
//!   direction 1 is negative. Unchanged: nothing is added or removed (one extra pulse per positive move and pulses one
//!   tick apart at block changes are g2core's own, see `tests/fixtures/README.md`).
//! - Spindle (`M`): the `out` records of `setup.gcode`'s outputs. Pin 4 is the enable (low while the spindle runs), pin 5
//!   the direction (high is clockwise, `M3`) and pin 6 the PWM duty, which the setup maps to `S` / 24 000 (`p1csl`..`p1cph`),
//!   so rpm is the duty times 24 000. Records of one tick make one state, and every change of the state is a line,
//!   so g2core's own speed ramp (5 rpm per millisecond) is kept as it was written.
//! - Coolant (`C`) and tool (`T`): g2core's host build has no coolant output and no tool record, but the `cmd` record of
//!   every synchronous command carries the `N` word of its program line. The launcher numbers each line with its
//!   physical number, so the program text says what the command was (`M6`, `M7`, `M8`, `M9`, `M2`/`M30`). A command is
//!   prepared a little before it runs, so its time is held back behind a dwell and behind the spindle ramp before it.
//! - Idle (`I`): `0 I 1` at the start, and a busy stretch around a dwell that comes before the first step. A dwell
//!   record is written when the item before the dwell is loaded, so a dwell starts at the end of the dwell or spindle
//!   ramp before it, not at its record's tick.
//! - Rejections: the status of g2core's reply to each program line (the first replies are the start-up messages and the
//!   setup lines).
//!
//! The recording has no program line for a block (the `seg` records carry none), so there are no `L` lines.

use std::fmt::Write as _;

use super::program::{Effect, effects};
use super::recording::{Record, parse};
use super::status;
use crate::Error;
use crate::sender::program_block;

/// Event ticks per DDA tick: 16 MHz over 400 kHz.
const SCALE: u64 = 40;
/// DDA ticks per millisecond.
const TICKS_PER_MS: u32 = 400;
/// The pins of `firmware-configs/g2core/setup.gcode`'s board: spindle enable, direction and PWM duty.
const ENABLE: u64 = 4;
const DIRECTION: u64 = 5;
const PWM: u64 = 6;
/// The rpm that duty 1.0 stands for (`p1csh` and `spsm` in `setup.gcode`).
const MAX_RPM: f64 = 24_000.0;
/// A spindle ramp starts at most this many DDA ticks after the command that asked for it, and its records are at most
/// this far apart (g2core writes one every millisecond).
const RAMP_START: u64 = 2_000;
const RAMP_GAP: u64 = 1_000;

/// A line of the steps file or the recording that could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ConvertError {
    /// A bad `--steps` line.
    #[error("g2core steps file line {line}: {reason}")]
    Steps {
        /// 1-based line number.
        line: usize,
        /// What is wrong.
        reason: &'static str,
    },
    /// A bad recording line.
    #[error("g2core recording line {line}: {reason}")]
    Recording {
        /// 1-based line number.
        line: usize,
        /// What is wrong.
        reason: &'static str,
    },
}

impl ConvertError {
    pub(super) fn recording(line: usize, reason: &'static str) -> ConvertError {
        ConvertError::Recording { line, reason }
    }
}

/// A program line that g2core answered with an error status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejection {
    /// 1-based physical line of the program.
    pub line: usize,
    /// The line as written in the program.
    pub text: String,
    /// g2core's status code.
    pub status: u8,
}

impl Rejection {
    /// One line for the console: the number, the text and g2core's message.
    #[must_use]
    pub fn describe(&self) -> String {
        let message = status::message(self.status).map_or_else(
            || format!("status {}", self.status),
            |text| format!("{text} (status {})", self.status),
        );
        format!(
            "g2core rejected line {} `{}`: {message}",
            self.line, self.text
        )
    }
}

/// The event file of a run and the program lines g2core rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Converted {
    /// The event file text: the program block first.
    pub events: String,
    /// The rejected lines in program order.
    pub rejections: Vec<Rejection>,
    /// How many lines of the program g2core was sent (blank lines are not).
    pub sent: usize,
}

/// One tick of step pulses: the motors that stepped and the ones that went negative.
struct StepGroup {
    tick: u64,
    bits: u8,
    negative: u8,
}

/// Converts a g2core-sim run of `program` with `setup` to the event file.
///
/// # Errors
/// A program line the sender cannot take, or a line of `steps` or `recording` that cannot be read.
pub fn g2core_to_events(
    program: &str,
    setup: &str,
    steps: &str,
    recording: &str,
) -> Result<Converted, Error> {
    let sent: Vec<usize> = super::lines(program)?
        .iter()
        .enumerate()
        .filter_map(|(index, line)| line.as_ref().map(|_| index + 1))
        .collect();
    let groups = step_groups(steps)?;
    let first_step = groups.first().map(|group| group.tick);
    let setup_lines = setup.lines().filter(|line| !line.trim().is_empty()).count();
    let mut scan = Scan::new(program, first_step);
    for (index, line) in recording.lines().enumerate() {
        scan.push(parse(line, index + 1)?);
    }
    let (mut aux, statuses) = scan.finish();
    aux.sort_by_key(|&(tick, _)| tick);
    let rejections = rejections(
        program,
        &sent,
        statuses.get(setup_lines..).unwrap_or_default(),
    );
    let mut events = program_block(program);
    events.push_str("0 I 1\n");
    merge(&mut events, &aux, &groups);
    Ok(Converted {
        events,
        rejections,
        sent: sent.len(),
    })
}

/// The program lines whose reply was an error: the n-th reply after the setup answers the n-th line sent.
fn rejections(program: &str, sent: &[usize], statuses: &[u8]) -> Vec<Rejection> {
    let lines: Vec<&str> = program.lines().collect();
    sent.iter()
        .zip(statuses)
        .filter(|&(_, &status)| status != 0 && status != 3)
        .map(|(&line, &status)| Rejection {
            line,
            text: lines
                .get(line - 1)
                .map_or_else(String::new, |text| text.trim().to_owned()),
            status,
        })
        .collect()
}

/// The `--steps` file as step groups in tick order (motors 3 and up are not read).
fn step_groups(steps: &str) -> Result<Vec<StepGroup>, ConvertError> {
    let mut pulses: Vec<(u64, u8, bool)> = Vec::new();
    for (index, line) in steps.lines().enumerate() {
        let error = |reason| ConvertError::Steps {
            line: index + 1,
            reason,
        };
        let mut fields = line.split_whitespace();
        let mut next = |reason| -> Result<u64, ConvertError> {
            fields
                .next()
                .and_then(|text| text.parse().ok())
                .ok_or(error(reason))
        };
        let tick = next("tick is missing or not a number")?;
        let motor = next("motor is missing or not a number")?;
        let direction = next("direction is missing or not a number")?;
        if direction > 1 || fields.next().is_some() {
            return Err(error("direction is not 0 or 1, or there are extra fields"));
        }
        if let Ok(motor @ 0..=2) = u8::try_from(motor) {
            pulses.push((tick, motor, direction == 1));
        }
    }
    pulses.sort_by_key(|&(tick, motor, _)| (tick, motor));
    let mut groups: Vec<StepGroup> = Vec::new();
    for (tick, motor, negative) in pulses {
        match groups.last_mut() {
            Some(group) if group.tick == tick => {
                group.bits |= 1 << motor;
                group.negative |= u8::from(negative) << motor;
            }
            _ => groups.push(StepGroup {
                tick,
                bits: 1 << motor,
                negative: u8::from(negative) << motor,
            }),
        }
    }
    Ok(groups)
}

/// Writes the aux lines (spindle, coolant, tool, idle markers) and the step groups in tick order, aux first on a tie.
fn merge(out: &mut String, aux: &[(u64, String)], groups: &[StepGroup]) {
    let mut aux = aux.iter().peekable();
    for group in groups {
        let tick = group.tick.saturating_mul(SCALE);
        while let Some((at, line)) = aux.next_if(|(at, _)| *at <= tick) {
            let _ = writeln!(out, "{at} {line}");
        }
        let _ = writeln!(out, "{tick} S {} {}", group.bits, group.negative);
    }
    for (at, line) in aux {
        let _ = writeln!(out, "{at} {line}");
    }
}

/// The spindle as the output pins say it: enable, direction and duty, and the last state written as a line.
struct Spindle {
    enable_level: f64,
    direction_level: f64,
    duty: f64,
    written: (bool, bool, u64),
    tick: Option<u64>,
}

/// One pass over the recording: spindle lines from the pins, coolant and tool lines from the commands.
struct Scan {
    effects: Vec<Effect>,
    done: Vec<bool>,
    first_step: Option<u64>,
    pwm_ticks: Vec<u64>,
    /// The tick of the first command of every program line that sets the spindle: where one ramp ends and the next begins.
    spindle_starts: Vec<u64>,
    records: Vec<Record>,
    statuses: Vec<u8>,
    aux: Vec<(u64, String)>,
    spindle: Spindle,
    hold: u64,
    coolant: (bool, bool),
}

impl Scan {
    fn new(program: &str, first_step: Option<u64>) -> Scan {
        let effects = effects(program);
        Scan {
            done: vec![false; effects.len()],
            effects,
            first_step,
            pwm_ticks: Vec::new(),
            spindle_starts: Vec::new(),
            records: Vec::new(),
            statuses: Vec::new(),
            aux: Vec::new(),
            spindle: Spindle {
                enable_level: 1.0,
                direction_level: 0.0,
                duty: 0.0,
                written: (false, false, 0),
                tick: None,
            },
            hold: 0,
            coolant: (false, false),
        }
    }

    /// Keeps the records that matter; they are walked in `finish`, when the ramps of the whole run are known.
    fn push(&mut self, record: Record) {
        match record {
            Record::Out { tick, pin: PWM, .. } => self.pwm_ticks.push(tick),
            Record::Reply { status, startup } => {
                if !startup {
                    self.statuses.push(status);
                }
                return;
            }
            Record::Other => return,
            _ => {}
        }
        self.records.push(record);
    }

    fn finish(mut self) -> (Vec<(u64, String)>, Vec<u8>) {
        self.spindle_starts = self.find_spindle_starts();
        for record in std::mem::take(&mut self.records) {
            match record {
                Record::Out { tick, pin, value } => self.pin(tick, pin, value),
                Record::Cmd { tick, line } => self.command(tick, line),
                Record::Dwell { tick, ms } => self.dwell(tick, ms),
                _ => {}
            }
        }
        self.flush_spindle();
        (self.aux, self.statuses)
    }

    fn find_spindle_starts(&self) -> Vec<u64> {
        let mut seen = vec![false; self.effects.len()];
        let mut starts = Vec::new();
        for record in &self.records {
            if let Record::Cmd { tick, line } = *record
                && let Some(index) = usize::try_from(line)
                    .ok()
                    .and_then(|line| line.checked_sub(1))
                && self.effects.get(index).is_some_and(|effect| effect.spindle)
                && !std::mem::replace(&mut seen[index], true)
            {
                starts.push(tick);
            }
        }
        starts
    }

    fn pin(&mut self, tick: u64, pin: u64, value: f64) {
        if self.spindle.tick.is_some_and(|at| at != tick) {
            self.flush_spindle();
        }
        match pin {
            ENABLE => self.spindle.enable_level = value,
            DIRECTION => self.spindle.direction_level = value,
            PWM => self.spindle.duty = value,
            _ => return,
        }
        self.spindle.tick = Some(tick);
    }

    /// Writes an `M` line when the spindle state at the tick of the pin records is not the one written last.
    fn flush_spindle(&mut self) {
        let Some(tick) = self.spindle.tick.take() else {
            return;
        };
        let on = self.spindle.enable_level < 0.5;
        let ccw = on && self.spindle.direction_level < 0.5;
        let rpm = if on {
            // invariant: the duty is a finite number in 0..=1 times 24 000, so the rounded value fits.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let rpm = (self.spindle.duty * MAX_RPM).round().max(0.0) as u64;
            rpm
        } else {
            0
        };
        if (on, ccw, rpm) != self.spindle.written {
            self.spindle.written = (on, ccw, rpm);
            self.aux.push((
                tick.saturating_mul(SCALE),
                format!("M {} {} {rpm}", u8::from(on), u8::from(ccw)),
            ));
        }
    }

    /// A dwell record is written when the item before the dwell is loaded, so the dwell itself starts when that item
    /// (an earlier dwell, a spindle ramp) is over: not before `hold`.
    fn dwell(&mut self, tick: u64, ms: f64) {
        // invariant: g2core writes a finite, non-negative float; anything else becomes 0 and the cast saturates.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let ticks = (ms * f64::from(TICKS_PER_MS)).round().max(0.0) as u64;
        let start = tick.max(self.hold);
        let end = start.saturating_add(ticks);
        self.hold = end;
        // Before the first step a dwell is busy time inside the opening idle stretch, so that rebasing keeps it.
        if self.first_step.is_none_or(|first| start < first) {
            self.aux
                .push((start.saturating_mul(SCALE), "I 0".to_owned()));
            self.aux.push((end.saturating_mul(SCALE), "I 1".to_owned()));
        }
    }

    fn command(&mut self, tick: u64, line: u64) {
        let Some(index) = usize::try_from(line)
            .ok()
            .and_then(|line| line.checked_sub(1))
        else {
            return;
        };
        let Some(effect) = self.effects.get(index).copied() else {
            return;
        };
        if std::mem::replace(&mut self.done[index], true) {
            return;
        }
        let at = tick.max(self.hold);
        let event_tick = at.saturating_mul(SCALE);
        if let Some(tool) = effect.tool {
            self.aux.push((event_tick, format!("T {tool}")));
        }
        let (flood, mist) = (
            effect.flood.unwrap_or(self.coolant.0),
            effect.mist.unwrap_or(self.coolant.1),
        );
        if (flood, mist) != self.coolant {
            self.coolant = (flood, mist);
            self.aux.push((
                event_tick,
                format!("C {} {}", u8::from(flood), u8::from(mist)),
            ));
        }
        if effect.spindle {
            self.hold = self.hold.max(self.ramp_end(at, tick));
        }
    }

    /// The tick of the last record of the PWM ramp that starts right after `tick` (the command was prepared at `own`),
    /// or `tick` when none does. The ramp ends before the first command of the next spindle line.
    fn ramp_end(&self, tick: u64, own: u64) -> u64 {
        let first = self.pwm_ticks.partition_point(|&at| at < tick);
        let cut = self.spindle_starts[self.spindle_starts.partition_point(|&start| start <= own)..]
            .first()
            .copied()
            .unwrap_or(u64::MAX);
        let mut end = tick;
        let mut previous = None;
        for &at in &self.pwm_ticks[first..] {
            let limit = previous.map_or(RAMP_START, |_| RAMP_GAP);
            if at - previous.unwrap_or(tick) > limit || at >= cut {
                break;
            }
            previous = Some(at);
            end = at;
        }
        end
    }
}

#[cfg(test)]
mod tests;
