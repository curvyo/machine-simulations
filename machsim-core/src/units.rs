//! Unit newtypes and the conversion from firmware clock ticks to simulated nanoseconds.

/// The most axes a step event can address (grblHAL: eight).
pub const MAX_AXES: u8 = 8;

/// Simulated time since the firmware process started, in nanoseconds.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Ns(pub u64);

/// A count of the firmware's own clock ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ticks(pub u64);

/// A signed number of motor steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Steps(pub i64);

/// A length in millimetres.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub struct Mm(pub f64);

/// A feed rate as the firmware reports it (millimetres per minute, inches per minute with `$13=1`; not converted).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub struct FeedRate(pub f64);

/// A spindle speed as the firmware reports it in a status line (revolutions per minute, fractions kept).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub struct SpindleSpeed(pub f64);

/// A volume in cubic millimetres.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Mm3(pub f64);

/// A height in whole micrometres (the stock's resolution); serialised as a plain integer.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Um(pub i32);

/// An angle in degrees.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub struct Degrees(pub f64);

/// Motor steps per millimetre of axis travel.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct StepsPerMm(pub f64);

/// Spindle speed in revolutions per minute.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Rpm(pub u32);

/// A tool number as the G-code names it (`T2`).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct ToolNumber(pub u32);

/// An axis index: X = 0, Y = 1, Z = 2, A = 3 and so on.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Axis(pub u8);

/// A set of axes, bit i = axis i.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AxisMask(pub u8);

/// A firmware clock rate in ticks per second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockRate(u32);

impl ClockRate {
    /// The simulated 16 MHz clock of grblHAL Simulator (62.5 ns per tick).
    pub const GRBLHAL_SIM: ClockRate = ClockRate(16_000_000);

    /// A clock of `hz` ticks per second; zero is raised to one so that conversion never divides by zero.
    #[must_use]
    pub fn from_hz(hz: u32) -> Self {
        ClockRate(hz.max(1))
    }

    /// Ticks per second.
    #[must_use]
    pub fn hz(self) -> u32 {
        self.0
    }
}

impl Ticks {
    /// Nanoseconds since tick 0: integer division of the absolute tick, so rounding never
    /// accumulates; saturates at `u64::MAX` instead of wrapping.
    #[must_use]
    pub fn to_ns(self, clock: ClockRate) -> Ns {
        let ns = u128::from(self.0) * 1_000_000_000 / u128::from(clock.0);
        Ns(u64::try_from(ns).unwrap_or(u64::MAX))
    }
}

impl Steps {
    /// The length these steps cover at `per_mm` steps per millimetre.
    #[must_use]
    pub fn to_mm(self, per_mm: StepsPerMm) -> Mm {
        // Step counts stay far below 2^53, so the conversion is exact.
        #[allow(clippy::cast_precision_loss)]
        let steps = self.0 as f64;
        Mm(steps / per_mm.0)
    }
}

impl AxisMask {
    /// Whether `axis` is in the set.
    #[must_use]
    pub fn contains(self, axis: Axis) -> bool {
        axis.0 < MAX_AXES && self.0 >> axis.0 & 1 == 1
    }

    /// The axes in the set, lowest first.
    pub fn axes(self) -> impl Iterator<Item = Axis> {
        (0..MAX_AXES)
            .map(Axis)
            .filter(move |&axis| self.contains(axis))
    }
}

impl Um {
    /// The nearest whole micrometre of `mm`, saturating at the `i32` range (about +-2 km).
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn from_mm(mm: Mm) -> Um {
        // `as` saturates and maps NaN to 0; heights stay far inside the range.
        Um((mm.0 * 1000.0).round() as i32)
    }

    /// The height in millimetres.
    #[must_use]
    pub fn to_mm(self) -> Mm {
        Mm(f64::from(self.0) / 1000.0)
    }
}
