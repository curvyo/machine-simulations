//! The limit, home and shut-off switches of a machine as step thresholds (spec anjs parts A1 and A2, ADR f8dh).
//!
//! A switch is pressed while its axis stands at or beyond a position. The tapped firmware compares integer step counts
//! after every step, so the thresholds here are whole steps counted from the power-on position (`start`); the app derives
//! the same levels from the same numbers ([`Limit::pressed_at`]).

use serde::{Deserialize, Serialize};

use crate::{Axis, Mm, StepsPerMm};

/// How far (mm) a switch may lie beyond the travel's end: grblHAL's pull-off puts the machine at the travel's end, the
/// switch closes just beyond it (spec anjs, "The switch zone").
pub const SWITCH_ZONE: Mm = Mm(10.0);

/// The switches a catalog mill with `homing = true` is given: X and Y home toward their low end, Z up, 1 mm beyond the
/// travel of spec 95sn, the pull-off of grblHAL's default (`$27=1`). Tagged assumed everywhere.
pub const HOME_SWITCHES: [(Axis, End, Mm); 3] = [
    (Axis(0), End::Min, Mm(-1.0)),
    (Axis(1), End::Min, Mm(-1.0)),
    (Axis(2), End::Max, Mm(1.0)),
];

/// Slack of the step comparison: a switch at a whole number of steps in mm must not move by a float error.
const STEP_SLACK: f64 = 1e-9;

/// Which end of its axis a switch sits at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// The low end: pressed at its position and below.
    Min,
    /// The high end: pressed at its position and above.
    Max,
}

impl End {
    /// `min` or `max`, as the inputs file and the dump write it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            End::Min => "min",
            End::Max => "max",
        }
    }
}

/// What a switch is wired to (spec anjs part A2, Frage 7d31).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A limit or home switch: wired to the firmware's limit input of its axis.
    #[default]
    Limit,
    /// A shut-off switch: it takes the power from the motors and, wired to the same limit input, tells the firmware.
    Stop,
}

/// The contact of a switch.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Contact {
    /// Normally open: the input is active while a switch is pressed.
    #[default]
    No,
    /// Normally closed: the input is active while no switch is pressed.
    Nc,
}

impl Contact {
    /// `no` or `nc`, as the inputs file and the machine file write it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Contact::No => "no",
            Contact::Nc => "nc",
        }
    }
}

/// A limit, home or shut-off switch of the machine model.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Switch {
    /// The axis it stops.
    pub axis: Axis,
    /// The end of the axis.
    pub end: End,
    /// Machine position (mm) at which it is pressed.
    pub at: Mm,
    /// Limit (home) or shut-off.
    pub kind: Kind,
    /// The contact of the axis's limit input.
    pub contact: Contact,
}

/// A switch in steps from the power-on position, as a line of the inputs file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    /// The axis.
    pub axis: Axis,
    /// The end.
    pub end: End,
    /// Pressed when the step counter is at or below (`min`) or at or above (`max`) this.
    pub steps: i64,
    /// Limit (home) or shut-off.
    pub kind: Kind,
    /// The contact of the axis's limit input.
    pub contact: Contact,
}

impl Limit {
    /// A limit switch with a normally open contact.
    #[must_use]
    pub fn open(axis: Axis, end: End, steps: i64) -> Limit {
        Limit {
            axis,
            end,
            steps,
            kind: Kind::Limit,
            contact: Contact::No,
        }
    }

    /// The inputs file line `limit <axis> <min|max> <steps> <no|nc>`, or `stop <axis> <min|max> <steps>` for a shut-off switch.
    #[must_use]
    pub fn line(&self) -> String {
        let (axis, end) = (axis_letter(self.axis), self.end.name());
        match self.kind {
            Kind::Limit => format!("limit {axis} {end} {} {}", self.steps, self.contact.name()),
            Kind::Stop => format!("stop {axis} {end} {}", self.steps),
        }
    }

    /// Whether the switch is pressed with the axis's step counter at `steps`.
    #[must_use]
    pub fn pressed_at(&self, steps: i64) -> bool {
        match self.end {
            End::Min => steps <= self.steps,
            End::Max => steps >= self.steps,
        }
    }
}

impl Switch {
    /// The threshold in steps when the axis powers on at `start` with `per_mm` steps per mm: `floor` for a low switch,
    /// `ceil` for a high one, so that the step that reaches the position presses it.
    #[must_use]
    pub fn limit(&self, start: Mm, per_mm: StepsPerMm) -> Limit {
        let steps = (self.at.0 - start.0) * per_mm.0;
        // Step counts stay far inside the i64 range; `as` saturates.
        #[allow(clippy::cast_possible_truncation)]
        let steps = match self.end {
            End::Min => (steps + STEP_SLACK).floor() as i64,
            End::Max => (steps - STEP_SLACK).ceil() as i64,
        };
        Limit {
            axis: self.axis,
            end: self.end,
            steps,
            kind: self.kind,
            contact: self.contact,
        }
    }

    /// A normally open limit switch (what a catalog machine's assumed home switch is).
    #[must_use]
    pub fn home(axis: Axis, end: End, at: Mm) -> Switch {
        Switch {
            axis,
            end,
            at,
            kind: Kind::Limit,
            contact: Contact::No,
        }
    }
}

/// `x`, `y`, `z` for the first three axes, `axis<n>` beyond.
#[must_use]
pub fn axis_letter(axis: Axis) -> String {
    match axis.0 {
        0 => "x".to_owned(),
        1 => "y".to_owned(),
        2 => "z".to_owned(),
        other => format!("axis{other}"),
    }
}

/// The short name of an axis end for people: `X−`, `Z+` (the readout's Switches row, the marker's tag).
#[must_use]
pub fn end_name(axis: Axis, end: End) -> String {
    let sign = match end {
        End::Min => '\u{2212}',
        End::Max => '+',
    };
    format!("{}{sign}", axis_letter(axis).to_uppercase())
}

/// The text of a switch for people: `Home switch X− at X −1 mm` or `Shut-off switch Y+ at Y 911 mm`; `assumed` adds the tag.
#[must_use]
pub fn describe(switch: &Switch, assumed: bool) -> String {
    let letter = axis_letter(switch.axis).to_uppercase();
    let name_of_end = end_name(switch.axis, switch.end);
    let at = crate::table::number(switch.at.0).replace('-', "\u{2212}");
    let tag = if assumed { " (assumed)" } else { "" };
    let name = match switch.kind {
        Kind::Limit => "Home switch",
        Kind::Stop => "Shut-off switch",
    };
    let contact = match switch.contact {
        Contact::No => "",
        Contact::Nc => ", normally closed",
    };
    format!("{name} {name_of_end} at {letter} {at} mm{contact}{tag}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_round_toward_the_switch() {
        let min = Switch::home(Axis(0), End::Min, Mm(-1.0));
        assert_eq!(min.limit(Mm(150.0), StepsPerMm(250.0)).steps, -37750);
        let max = Switch::home(Axis(2), End::Max, Mm(1.0));
        assert_eq!(max.limit(Mm(-50.0), StepsPerMm(250.0)).steps, 12750);
        // A position between two steps: the low switch needs the step below it, the high one the step above.
        let between = Switch::home(Axis(0), End::Min, Mm(0.001));
        assert_eq!(between.limit(Mm(0.0), StepsPerMm(250.0)).steps, 0);
    }

    #[test]
    fn pressed_at_or_beyond() {
        let low = Limit::open(Axis(0), End::Min, -250);
        assert!(low.pressed_at(-250) && low.pressed_at(-251) && !low.pressed_at(-249));
        let high = Limit::open(Axis(2), End::Max, 250);
        assert!(high.pressed_at(250) && !high.pressed_at(249));
    }
}
