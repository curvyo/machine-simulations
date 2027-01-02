//! The machine definition: per axis steps per millimetre and travel limits.

use crate::slip::StallLimits;
use crate::switch::{Kind, Switch};
use crate::table::{Table, TableSpec};
use crate::{Axis, LaserSpec, MAX_AXES, Mm, StepsPerMm};

/// One axis of a machine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisConfig {
    /// Motor steps per millimetre.
    pub steps_per_mm: StepsPerMm,
    /// Lowest allowed position.
    pub travel_min: Mm,
    /// Highest allowed position.
    pub travel_max: Mm,
}

/// A machine definition that cannot work.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MachineError {
    /// No axes, or more than the step events can address.
    #[error("a machine has 1 to 8 axes, not {0}")]
    AxisCount(usize),
    /// Steps per mm must be a positive finite number.
    #[error("axis {0}: steps per mm must be positive and finite")]
    StepsPerMm(usize),
    /// Travel limits must be finite with min not above max.
    #[error("axis {0}: travel must be finite with min <= max")]
    Travel(usize),
}

/// A Cartesian machine: named axes in the order X, Y, Z, A, ...
#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    name: String,
    axes: Vec<AxisConfig>,
    laser: Option<LaserSpec>,
    /// The last axis is only there for the firmware's third axis: a laser without `[axis.z]` (spec qrdr).
    phantom_z: bool,
    /// What the machine states about its table (spec mr92 part B).
    table: TableSpec,
    /// Where each axis stands at power-on (spec anjs part A1); an axis past the end of the list stands at 0.
    starts: Vec<Mm>,
    /// The limit and home switches, X before Y before Z, `min` before `max` (spec anjs part A1).
    switches: Vec<Switch>,
    /// The limits at which each axis stalls (spec ds2m); empty for a machine without any.
    stall_limits: Vec<Option<StallLimits>>,
}

impl Machine {
    /// A machine from its axes.
    ///
    /// # Errors
    /// [`MachineError`] when an axis cannot work.
    pub fn new(name: impl Into<String>, axes: Vec<AxisConfig>) -> Result<Self, MachineError> {
        if axes.is_empty() || axes.len() > usize::from(MAX_AXES) {
            return Err(MachineError::AxisCount(axes.len()));
        }
        for (index, axis) in axes.iter().enumerate() {
            if !(axis.steps_per_mm.0.is_finite() && axis.steps_per_mm.0 > 0.0) {
                return Err(MachineError::StepsPerMm(index));
            }
            let (min, max) = (axis.travel_min.0, axis.travel_max.0);
            if !(min.is_finite() && max.is_finite() && min <= max) {
                return Err(MachineError::Travel(index));
            }
        }
        Ok(Machine {
            name: name.into(),
            axes,
            laser: None,
            phantom_z: false,
            table: TableSpec::default(),
            starts: Vec::new(),
            switches: Vec::new(),
            stall_limits: Vec::new(),
        })
    }

    /// The same machine with what it states about its table.
    #[must_use]
    pub fn with_table(mut self, table: TableSpec) -> Machine {
        self.table = table;
        self
    }

    /// The same machine powering on at `starts` (one position per axis, machine mm; the axes past the list stand at 0).
    #[must_use]
    pub fn with_starts(mut self, starts: Vec<Mm>) -> Machine {
        self.starts = starts;
        self
    }

    /// The same machine with these switches, put in the order X, Y, Z and `min` before `max`.
    #[must_use]
    pub fn with_switches(mut self, mut switches: Vec<Switch>) -> Machine {
        switches.sort_by_key(|switch| (switch.axis, switch.end, switch.kind));
        self.switches = switches;
        self
    }

    /// The same machine whose axes stall at these limits (one entry per axis, X first; spec ds2m). A list without any limit is
    /// the same as none: the machine then builds no estimator at all.
    #[must_use]
    pub fn with_stall_limits(mut self, limits: Vec<Option<StallLimits>>) -> Machine {
        let any = limits
            .iter()
            .flatten()
            .any(|limits| limits.max_rate.is_some() || limits.max_accel.is_some());
        self.stall_limits = if any { limits } else { Vec::new() };
        self
    }

    /// The stall limits of `axis`, if it has any.
    #[must_use]
    pub fn stall_limits(&self, axis: Axis) -> Option<StallLimits> {
        self.stall_limits
            .get(usize::from(axis.0))
            .copied()
            .flatten()
    }

    /// The first key of the machine file that asks for the stall model (`max_rate` or `max_accel`, X before Y before Z):
    /// only grblHAL is measured for it (spec ds2m); `None` for a machine without.
    #[must_use]
    pub fn first_stall_key(&self) -> Option<&'static str> {
        self.stall_limits.iter().flatten().find_map(|limits| {
            limits
                .max_rate
                .map(|_| "max_rate")
                .or(limits.max_accel.map(|_| "max_accel"))
        })
    }

    /// Whether any axis has a stall limit (the dump then has `commanded` and `lost_steps`).
    #[must_use]
    pub fn has_stall_limits(&self) -> bool {
        !self.stall_limits.is_empty()
    }

    /// Where `axis` stands at power-on.
    #[must_use]
    pub fn start(&self, axis: Axis) -> Mm {
        self.starts
            .get(usize::from(axis.0))
            .copied()
            .unwrap_or(Mm(0.0))
    }

    /// The limit and home switches.
    #[must_use]
    pub fn switches(&self) -> &[Switch] {
        &self.switches
    }

    /// Whether the machine has a limit (home) switch, which a homing cycle looks for; a machine with only shut-off
    /// switches has none.
    #[must_use]
    pub fn has_home_switches(&self) -> bool {
        self.switches
            .iter()
            .any(|switch| switch.kind == Kind::Limit)
    }

    /// How far `axis` may go before a step is out of the travel: the travel, widened to a switch beyond its end (spec anjs,
    /// the switch zone: the warning starts past the switch). `None` for an axis the machine lacks.
    #[must_use]
    pub fn reach(&self, axis: Axis) -> Option<(Mm, Mm)> {
        let config = self.axis(axis)?;
        let (mut min, mut max) = (config.travel_min.0, config.travel_max.0);
        for switch in self.switches.iter().filter(|switch| switch.axis == axis) {
            min = min.min(switch.at.0);
            max = max.max(switch.at.0);
        }
        Some((Mm(min), Mm(max)))
    }

    /// The switches as lines of the inputs file: thresholds in steps from the power-on position.
    #[must_use]
    pub fn limits(&self) -> Vec<crate::switch::Limit> {
        self.switches
            .iter()
            .filter_map(|switch| {
                let config = self.axis(switch.axis)?;
                Some(switch.limit(self.start(switch.axis), config.steps_per_mm))
            })
            .collect()
    }

    /// What the machine states about its table (the keys it leaves out are none).
    #[must_use]
    pub fn table_spec(&self) -> &TableSpec {
        &self.table
    }

    /// The table in machine coordinates: a mill's top is its stated one or the lowest Z, a laser's has none.
    #[must_use]
    pub fn table(&self) -> Table {
        let range = |axis: u8| {
            self.axis(Axis(axis)).map_or((Mm(0.0), Mm(0.0)), |axis| {
                (axis.travel_min, axis.travel_max)
            })
        };
        let z = (self.laser.is_none() && self.axis_count() > 2).then(|| range(2));
        self.table.resolve(range(0), range(1), z)
    }

    /// The same machine as a laser with this head.
    #[must_use]
    pub fn with_laser(mut self, laser: LaserSpec) -> Machine {
        self.laser = Some(laser);
        self
    }

    /// The same machine with a Z the firmware has and the machine does not: 250 steps/mm (the simulator's `$102`), no
    /// travel. Z steps count but are never shown; the run warns once (`z_without_axis`).
    #[must_use]
    pub fn with_phantom_z(mut self) -> Machine {
        if self.axes.len() == 2 {
            self.axes.push(AxisConfig {
                steps_per_mm: StepsPerMm(250.0),
                travel_min: Mm(0.0),
                travel_max: Mm(0.0),
            });
            self.phantom_z = true;
        }
        self
    }

    /// The laser head, if the machine is a laser.
    #[must_use]
    pub fn laser(&self) -> Option<&LaserSpec> {
        self.laser.as_ref()
    }

    /// Whether the axis is only the firmware's, not the machine's (a laser without Z).
    #[must_use]
    pub fn is_phantom(&self, axis: Axis) -> bool {
        self.phantom_z && axis.0 == 2
    }

    /// The default machine (Proposal): 250 steps/mm (grblHAL's `$100..$102`), X 0..300, Y 0..200, Z -100..0 mm.
    #[must_use]
    pub fn generic_3axis() -> Self {
        let axis = |min: f64, max: f64| AxisConfig {
            steps_per_mm: StepsPerMm(250.0),
            travel_min: Mm(min),
            travel_max: Mm(max),
        };
        Machine {
            name: "generic-3axis".to_owned(),
            axes: vec![axis(0.0, 300.0), axis(0.0, 200.0), axis(-100.0, 0.0)],
            laser: None,
            phantom_z: false,
            // The built-in stock (20 mm, Z -20..0) lies on it where it always lay (spec mr92).
            table: TableSpec {
                top_z: Some(Mm(-20.0)),
                size: None,
                offset: None,
            },
            starts: Vec::new(),
            switches: Vec::new(),
            stall_limits: Vec::new(),
        }
    }

    /// The machine's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// How many axes the machine has.
    #[must_use]
    pub fn axis_count(&self) -> usize {
        self.axes.len()
    }

    /// One axis, if the machine has it.
    #[must_use]
    pub fn axis(&self, axis: Axis) -> Option<&AxisConfig> {
        self.axes.get(usize::from(axis.0))
    }

    pub(crate) fn axes(&self) -> &[AxisConfig] {
        &self.axes
    }
}
