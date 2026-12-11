//! The events a tapped firmware emits, as the core sees them.

use crate::{AxisMask, Ns, Rpm, ToolNumber};

/// One thing the firmware did at a simulated instant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirmwareEvent {
    /// One step pulse on every axis in `axes`, all at the same instant (one stepper interrupt).
    /// `negative` holds the direction of those axes only; other axes are never in it.
    Step {
        /// When the pulse happened.
        at: Ns,
        /// Axes that stepped; never empty.
        axes: AxisMask,
        /// The subset of `axes` that moved in the negative direction.
        negative: AxisMask,
    },
    /// The spindle output changed.
    Spindle {
        /// When it changed.
        at: Ns,
        /// Spindle running.
        on: bool,
        /// Counter-clockwise (M4).
        ccw: bool,
        /// Programmed speed as the driver received it.
        rpm: Rpm,
    },
    /// The coolant outputs changed.
    Coolant {
        /// When they changed.
        at: Ns,
        /// Flood coolant (M8) on.
        flood: bool,
        /// Mist coolant (M7) on.
        mist: bool,
    },
    /// The firmware made `tool` current (M6 completed).
    ToolChanged {
        /// When the tool changed.
        at: Ns,
        /// The new tool.
        tool: ToolNumber,
    },
}

impl FirmwareEvent {
    /// The instant of the event.
    #[must_use]
    pub fn at(&self) -> Ns {
        match *self {
            FirmwareEvent::Step { at, .. }
            | FirmwareEvent::Spindle { at, .. }
            | FirmwareEvent::Coolant { at, .. }
            | FirmwareEvent::ToolChanged { at, .. } => at,
        }
    }
}
