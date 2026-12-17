//! Unit newtypes and the conversion from firmware clock ticks to simulated nanoseconds.

/// An optical power in watts.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct Watts(pub f64);

/// An energy per area in J/mm² (the dose of a sheet cell, spec qrdr part C).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct JPerMm2(pub f64);

/// An energy in joules.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct Joules(pub f64);

/// How deep a dose removes material: mm per J/mm² above the ablation threshold.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct MmPerJPerMm2(pub f64);

/// S on the firmware's own scale as a decimal number (`$30` and the S of a power curve), never watts.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct SScale(pub f64);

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

/// An area in square millimetres.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct Mm2(pub f64);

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

/// The spindle's S as the firmware applies it: an integer count of thousandths (`12000.000` is `SpindleS(12_000_000)`), so
/// that equal text gives equal values on every host (spec qrdr, ADR dnm7). On a mill S is rpm, on a laser it is power.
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
pub struct SpindleS(pub u32);

/// Why a text is not an S value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not an S value (digits with at most three decimals)")]
pub struct SpindleSError(pub String);

impl SpindleS {
    /// S of a whole number (`whole(12_000)` is `12000.000`); saturates at the largest value.
    #[must_use]
    pub fn whole(s: u32) -> SpindleS {
        SpindleS(s.saturating_mul(1000))
    }

    /// S rounded to a whole number (what a mill shows as rpm).
    #[must_use]
    pub fn rounded(self) -> u32 {
        self.0 / 1000 + u32::from(self.0 % 1000 >= 500)
    }

    /// S as a float (for the power curve and drawing; never for events).
    #[must_use]
    pub fn as_f64(self) -> f64 {
        f64::from(self.0) / 1000.0
    }

    /// Reads `12000`, `12000.5` or `12000.000`: no sign, no exponent, up to three decimals, read without a float.
    ///
    /// # Errors
    /// [`SpindleSError`] for anything else, a fourth decimal and a value above 4 294 967.295 included.
    pub fn parse(text: &str) -> Result<SpindleS, SpindleSError> {
        let bad = || SpindleSError(text.to_owned());
        let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
        let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
        if whole.is_empty() || !digits(whole) || !digits(fraction) || fraction.len() > 3 {
            return Err(bad());
        }
        let whole: u32 = whole.parse().map_err(|_| bad())?;
        let fraction: u32 = format!("{fraction:0<3}").parse().map_err(|_| bad())?;
        whole
            .checked_mul(1000)
            .and_then(|w| w.checked_add(fraction))
            .map(SpindleS)
            .ok_or_else(bad)
    }
}

impl std::fmt::Display for SpindleS {
    /// `12000`, `0.5`, `250.125`: up to three decimals, trailing zeros dropped.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (whole, fraction) = (self.0 / 1000, self.0 % 1000);
        if fraction == 0 {
            write!(f, "{whole}")
        } else {
            let text = format!("{fraction:03}");
            write!(f, "{whole}.{}", text.trim_end_matches('0'))
        }
    }
}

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
