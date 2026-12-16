//! The machine definition: per axis steps per millimetre and travel limits.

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
        })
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
