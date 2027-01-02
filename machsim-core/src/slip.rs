//! The rule that decides when an axis stalls, from the times of the firmware's steps on that axis (spec ds2m, dated notes 6 to 8).
//!
//! Integers only: time in ns, position in 2^-20 steps, so every platform takes the same decisions. The thresholds are rounded
//! once, when the axis is made.

use std::collections::VecDeque;

use crate::{Axis, Ns};

/// One step in the position counts this much.
const ONE_STEP: i64 = 1 << 20;
/// The window of the rate: 20 ms.
const WINDOW_NS: u64 = 20_000_000;
/// A gap between two steps of an axis longer than this (100 ms) is a standstill.
const STANDSTILL_NS: u64 = 100_000_000;
/// The nearness mark: 90 % of a limit.
const NEAR: f64 = 0.9;
/// The most steps one stall may lose.
pub const LOST_MAX: u32 = 100_000;
/// What a stall loses when the machine file does not say: two electrical cycles up, one down (spec ds2m, note 14).
pub const LOST_PLUS_DEFAULT: u32 = 128;
/// See [`LOST_PLUS_DEFAULT`].
pub const LOST_MINUS_DEFAULT: u32 = 64;

/// What one axis of a machine does when it is driven too fast: the limits and the steps a stall loses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StallLimits {
    /// The axis stalls above this rate (mm/min); `None` for no limit.
    pub max_rate: Option<f64>,
    /// The axis stalls above this acceleration (mm/s²); `None` for no limit.
    pub max_accel: Option<f64>,
    /// Steps lost by a stall while the axis moves towards plus.
    pub lost_plus: u32,
    /// Steps lost by a stall while it moves towards minus.
    pub lost_minus: u32,
}

/// Which of the two limits a warning is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlipCause {
    /// The rate.
    Rate,
    /// The acceleration.
    Accel,
}

impl SlipCause {
    /// The word the dump uses.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            SlipCause::Rate => "rate",
            SlipCause::Accel => "accel",
        }
    }
}

/// What happened at a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlipKind {
    /// The reading reached 90 % of the limit (once per stretch and cause).
    Near,
    /// The axis stalled and the head slipped by this many steps (signed, against the motion).
    Lost(i64),
}

/// A nearness or a stall, found at one step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slip {
    /// The run time of the step.
    pub at: Ns,
    /// The axis.
    pub axis: Axis,
    /// What happened.
    pub kind: SlipKind,
    /// Which limit.
    pub cause: SlipCause,
    /// The reading at the step (mm/min or mm/s²).
    pub value: f64,
    /// The limit (mm/min or mm/s²).
    pub limit: f64,
}

/// The rate limit in 2^-20 steps over the 20 ms window.
#[derive(Clone, Debug, PartialEq)]
struct RateLimit {
    stall: i64,
    near: i64,
    limit: f64,
}

/// The acceleration limit in 2^-20 steps of the second difference over the window `t_ns`.
#[derive(Clone, Debug, PartialEq)]
struct AccelLimit {
    t_ns: u64,
    stall: i64,
    near: i64,
    limit: f64,
}

/// Rounds a non-negative finite value to an integer; the limits are bounded by the machine file's ranges.
#[allow(clippy::cast_possible_truncation)]
fn round_i64(value: f64) -> i64 {
    value.round() as i64
}

/// The steps of the last 2T, the current stretch and the flags of what was said in it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AxisSlip {
    axis: Axis,
    steps_per_mm: f64,
    rate: Option<RateLimit>,
    accel: Option<AccelLimit>,
    lost_plus: i64,
    lost_minus: i64,
    /// (time, count after the step) of the steps since the last standstill, oldest first.
    history: VecDeque<(u64, i64)>,
    /// Steps popped from the front of `history`, so that cursors stay valid.
    popped: usize,
    /// Absolute indexes of the steps at or before `t - 20 ms`, `t - T` and `t - 2T`.
    cursors: [usize; 3],
    count: i64,
    /// The count before the first step of `history`: what `P` is before that step.
    origin: i64,
    last: Option<(u64, bool)>,
    /// An idle marker came since the last step: the next step starts over.
    still: bool,
    stretch_at: u64,
    stretch_count: i64,
    said: Said,
}

/// What was already said in the current stretch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Said {
    stalled: bool,
    near_rate: bool,
    near_accel: bool,
}

impl AxisSlip {
    /// The estimator of one axis; `None` when `limits` has neither limit.
    pub(crate) fn new(axis: Axis, steps_per_mm: f64, limits: StallLimits) -> Option<AxisSlip> {
        if limits.max_rate.is_none() && limits.max_accel.is_none() {
            return None;
        }
        let rate = limits.max_rate.map(|limit| {
            let window_steps = limit * steps_per_mm / 3000.0;
            #[allow(clippy::cast_precision_loss)]
            let one = ONE_STEP as f64;
            RateLimit {
                stall: round_i64(window_steps * one),
                near: round_i64(window_steps * NEAR * one),
                limit,
            }
        });
        let accel = limits.max_accel.map(|limit| {
            let window = (1.0 / (steps_per_mm * limit * 0.02)).sqrt().max(0.02);
            let t_ns = round_i64(window * 1e9).unsigned_abs();
            #[allow(clippy::cast_precision_loss)]
            let (one, secs) = (ONE_STEP as f64, t_ns as f64 / 1e9);
            let full = limit * steps_per_mm * secs * secs * one;
            AccelLimit {
                t_ns,
                stall: round_i64(full) + ONE_STEP,
                near: round_i64(full * NEAR) + ONE_STEP,
                limit,
            }
        });
        Some(AxisSlip {
            axis,
            steps_per_mm,
            rate,
            accel,
            lost_plus: i64::from(limits.lost_plus),
            lost_minus: i64::from(limits.lost_minus),
            history: VecDeque::new(),
            popped: 0,
            cursors: [0; 3],
            count: 0,
            origin: 0,
            last: None,
            still: false,
            stretch_at: 0,
            stretch_count: 0,
            said: Said::default(),
        })
    }

    /// The machine stood still (an idle marker): the next step starts a new stretch with no history.
    pub(crate) fn idle(&mut self) {
        self.still = true;
    }

    /// Judges one step at `at` (`negative`: towards minus), appends what it finds to `out` and returns the change of the lost
    /// offset in steps.
    pub(crate) fn step(&mut self, at: Ns, negative: bool, out: &mut Vec<Slip>) -> i64 {
        let t = at.0;
        let standstill = self.still
            || self
                .last
                .is_some_and(|(last, _)| t.saturating_sub(last) > STANDSTILL_NS);
        if standstill {
            self.history.clear();
            self.popped = 0;
            self.cursors = [0; 3];
            self.origin = self.count;
            self.still = false;
        }
        let starts = self.last.is_none_or(|(_, was)| was != negative);
        self.last = Some((t, negative));
        self.count += if negative { -1 } else { 1 };
        self.history.push_back((t, self.count));
        if standstill || starts {
            self.stretch_at = t;
            self.stretch_count = self.count;
            self.said = Said::default();
        }
        let rate = self.rate_reading(t);
        let accel = self.accel_reading(t);
        self.prune();
        self.judge(at, negative, rate, accel, out)
    }

    /// `|P(t) - P(t - 20 ms)|` in 2^-20 steps, the window not reaching before the stretch's first step.
    fn rate_reading(&mut self, t: u64) -> Option<i64> {
        self.rate.as_ref()?;
        let now = self.count * ONE_STEP;
        let before = match t.checked_sub(WINDOW_NS) {
            Some(tau) if tau >= self.stretch_at => self.position_at(0, tau),
            _ => self.stretch_count * ONE_STEP,
        };
        Some((now - before).abs())
    }

    /// `|P(t) - 2 P(t - T) + P(t - 2T)|` in 2^-20 steps, the history not reaching across a standstill.
    fn accel_reading(&mut self, t: u64) -> Option<i64> {
        let t_ns = self.accel.as_ref()?.t_ns;
        let now = self.count * ONE_STEP;
        let one = self.position_at(1, t.saturating_sub(t_ns));
        let two = self.position_at(2, t.saturating_sub(2 * t_ns));
        Some((now - 2 * one + two).abs())
    }

    /// `P(tau)` for a cursor that only moves forward: linear between two steps, the count before the first step before it.
    fn position_at(&mut self, cursor: usize, tau: u64) -> i64 {
        let mut index = self.cursors[cursor].saturating_sub(self.popped);
        while let Some(next) = self.history.get(index + 1)
            && next.0 <= tau
        {
            index += 1;
        }
        self.cursors[cursor] = index + self.popped;
        let (from_at, from) = self.history[index];
        if index == 0 && self.popped == 0 && tau < from_at {
            return self.origin * ONE_STEP;
        }
        let Some(&(to_at, to)) = self.history.get(index + 1) else {
            return from * ONE_STEP;
        };
        if tau <= from_at || to_at <= from_at {
            return from * ONE_STEP;
        }
        from * ONE_STEP
            + (to - from) * ONE_STEP * i64::try_from(tau - from_at).unwrap_or(i64::MAX)
                / i64::try_from(to_at - from_at).unwrap_or(i64::MAX)
    }

    /// Drops the steps no cursor will need again.
    fn prune(&mut self) {
        let oldest = [
            self.rate.as_ref().map(|_| self.cursors[0]),
            self.accel.as_ref().map(|_| self.cursors[2]),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(0);
        while self.popped < oldest && self.history.len() > 1 {
            self.history.pop_front();
            self.popped += 1;
        }
    }

    fn judge(
        &mut self,
        at: Ns,
        negative: bool,
        rate: Option<i64>,
        accel: Option<i64>,
        out: &mut Vec<Slip>,
    ) -> i64 {
        let mut found = |kind, cause, value, limit| {
            out.push(Slip {
                at,
                axis: self.axis,
                kind,
                cause,
                value,
                limit,
            });
        };
        let (mut rate_over, mut accel_over) = (None, None);
        if let (Some(d), Some(limit)) = (rate, &self.rate) {
            let value = self.rate_value(d);
            if d >= limit.near && !self.said.near_rate {
                self.said.near_rate = true;
                found(SlipKind::Near, SlipCause::Rate, value, limit.limit);
            }
            if d > limit.stall {
                rate_over = Some((value, limit.limit));
            }
        }
        if let (Some(d), Some(limit)) = (accel, &self.accel) {
            let value = self.accel_value(d, limit.t_ns);
            if d >= limit.near && !self.said.near_accel {
                self.said.near_accel = true;
                found(SlipKind::Near, SlipCause::Accel, value, limit.limit);
            }
            if d > limit.stall {
                accel_over = Some((value, limit.limit));
            }
        }
        let over = rate_over
            .map(|(value, limit)| (SlipCause::Rate, value, limit))
            .or_else(|| accel_over.map(|(value, limit)| (SlipCause::Accel, value, limit)));
        match over {
            Some((cause, value, limit)) if !self.said.stalled => {
                self.said.stalled = true;
                let steps = if negative {
                    self.lost_minus
                } else {
                    -self.lost_plus
                };
                found(SlipKind::Lost(steps), cause, value, limit);
                steps
            }
            _ => 0,
        }
    }

    /// A rate reading in mm/min.
    #[allow(clippy::cast_precision_loss)]
    fn rate_value(&self, d: i64) -> f64 {
        d as f64 / ONE_STEP as f64 / self.steps_per_mm * 3000.0
    }

    /// An acceleration reading in mm/s², one step of resolution off.
    #[allow(clippy::cast_precision_loss)]
    fn accel_value(&self, d: i64, t_ns: u64) -> f64 {
        let t = t_ns as f64 / 1e9;
        (d - ONE_STEP).max(0) as f64 / ONE_STEP as f64 / self.steps_per_mm / (t * t)
    }
}
