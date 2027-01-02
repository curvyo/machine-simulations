//! The machine's state after some events: step counters, position, spindle, coolant and tool.

use crate::{Axis, FirmwareEvent, Machine, Mm, Ns, SpindleS, Steps, ToolNumber};

/// Positions this far outside the travel (mm) still count as inside; far below one step.
const TRAVEL_TOLERANCE: Mm = Mm(1e-6);

/// What the spindle output is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpindleState {
    /// Running.
    pub on: bool,
    /// Counter-clockwise.
    pub ccw: bool,
    /// The S in effect: the one of the latest `M` or `Q` event (rpm on a mill, power on a laser).
    pub s: SpindleS,
}

/// What the coolant outputs are doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoolantState {
    /// Flood coolant on.
    pub flood: bool,
    /// Mist coolant on.
    pub mist: bool,
}

/// An event that cannot be applied to this machine; the state is left unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ApplyError {
    /// A step on an axis the machine does not have.
    #[error("step at {at:?} on axis {axis:?}, which the machine does not have")]
    UnknownAxis {
        /// When.
        at: Ns,
        /// The missing axis.
        axis: Axis,
    },
}

/// A step that left an axis outside its travel; the step was still counted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutOfTravel {
    /// When.
    pub at: Ns,
    /// Which axis.
    pub axis: Axis,
    /// Where the axis is after the step.
    pub position: Mm,
}

/// Everything the core knows about the machine at one instant.
#[derive(Clone, Debug, PartialEq)]
pub struct MachineState {
    machine: Machine,
    steps: Vec<Steps>,
    totals: Vec<u64>,
    spindle: SpindleState,
    coolant: CoolantState,
    tool: Option<ToolNumber>,
    held: Option<ToolNumber>,
    probe: bool,
    line: u32,
}

impl MachineState {
    /// The start state: every axis at its power-on position (0 mm unless the machine says), outputs off, no tool.
    #[must_use]
    pub fn new(machine: &Machine) -> Self {
        let axes = machine.axis_count();
        MachineState {
            machine: machine.clone(),
            steps: vec![Steps(0); axes],
            totals: vec![0; axes],
            spindle: SpindleState::default(),
            coolant: CoolantState::default(),
            tool: None,
            held: None,
            probe: false,
            line: 0,
        }
    }

    /// The same state with `tool` in the spindle (the start tool of a job, spec hzak part C).
    #[must_use]
    pub fn with_tool(mut self, tool: Option<ToolNumber>) -> Self {
        self.tool = tool;
        self.held = tool.filter(|tool| tool.0 != 0);
        self
    }

    /// Applies one event. A step beyond the travel is counted, not clamped, and returned as
    /// one [`OutOfTravel`] per axis that ends outside (also while it stays outside).
    ///
    /// # Errors
    /// [`ApplyError::UnknownAxis`] for a step on a missing axis; nothing is changed then.
    pub fn apply(&mut self, event: &FirmwareEvent) -> Result<Vec<OutOfTravel>, ApplyError> {
        let mut reports = Vec::new();
        match *event {
            FirmwareEvent::Step { at, axes, negative } => {
                if let Some(axis) = axes.axes().find(|axis| self.machine.axis(*axis).is_none()) {
                    return Err(ApplyError::UnknownAxis { at, axis });
                }
                for axis in axes.axes() {
                    let index = usize::from(axis.0);
                    self.steps[index].0 += if negative.contains(axis) { -1 } else { 1 };
                    self.totals[index] += 1;
                    let position = self.axis_position(index);
                    let (min, max) = self.machine.reach(axis).unwrap_or((Mm(0.0), Mm(0.0)));
                    if !self.machine.is_phantom(axis)
                        && (position.0 < min.0 - TRAVEL_TOLERANCE.0
                            || position.0 > max.0 + TRAVEL_TOLERANCE.0)
                    {
                        reports.push(OutOfTravel { at, axis, position });
                    }
                }
            }
            FirmwareEvent::Spindle { on, ccw, s, .. } => self.spindle = SpindleState { on, ccw, s },
            FirmwareEvent::Power { s, .. } => self.spindle.s = s,
            FirmwareEvent::Coolant { flood, mist, .. } => {
                self.coolant = CoolantState { flood, mist }
            }
            FirmwareEvent::ToolChanged { tool, .. } => {
                self.tool = Some(tool);
                // `T0` runs no change (the firmware skips the macro), so the tool that was in the spindle stays there.
                if tool.0 != 0 {
                    self.held = Some(tool);
                }
            }
            FirmwareEvent::Probe { triggered, .. } => self.probe = triggered,
            FirmwareEvent::Line { line, .. } => self.line = line,
            FirmwareEvent::Alarm { .. }
            | FirmwareEvent::Mounted { .. }
            | FirmwareEvent::Inputs { .. }
            | FirmwareEvent::State { .. }
            | FirmwareEvent::Homed { .. }
            | FirmwareEvent::PowerCut { .. }
            | FirmwareEvent::FaultPoint { .. }
            | FirmwareEvent::Message { .. }
            | FirmwareEvent::Idle { .. } => {}
        }
        Ok(reports)
    }

    fn axis_position(&self, index: usize) -> Mm {
        if u8::try_from(index).is_ok_and(|index| self.machine.is_phantom(Axis(index))) {
            return Mm(0.0);
        }
        let travelled = self.steps[index].to_mm(self.machine.axes()[index].steps_per_mm);
        let start = u8::try_from(index).map_or(Mm(0.0), |index| self.machine.start(Axis(index)));
        Mm(start.0 + travelled.0)
    }

    /// The position of every axis in mm (steps divided by steps per mm).
    #[must_use]
    pub fn position(&self) -> Vec<Mm> {
        (0..self.steps.len())
            .map(|index| self.axis_position(index))
            .collect()
    }

    /// Net signed steps per axis since the start.
    #[must_use]
    pub fn steps(&self) -> &[Steps] {
        &self.steps
    }

    /// Step pulses per axis since the start, regardless of direction.
    #[must_use]
    pub fn step_totals(&self) -> &[u64] {
        &self.totals
    }

    /// The spindle output.
    #[must_use]
    pub fn spindle(&self) -> SpindleState {
        self.spindle
    }

    /// The coolant outputs.
    #[must_use]
    pub fn coolant(&self) -> CoolantState {
        self.coolant
    }

    /// The probe input is triggered (spec n030).
    #[must_use]
    pub fn probe(&self) -> bool {
        self.probe
    }

    /// The program line the firmware is at (spec 8s5x); 0 for none.
    #[must_use]
    pub fn line(&self) -> u32 {
        self.line
    }

    /// The current tool, if the firmware has announced one.
    #[must_use]
    pub fn tool(&self) -> Option<ToolNumber> {
        self.tool
    }

    /// The tool the last change put in the spindle: the current tool, except that a `T0` (no change) leaves the one before it.
    #[must_use]
    pub fn held(&self) -> Option<ToolNumber> {
        self.held
    }
}
