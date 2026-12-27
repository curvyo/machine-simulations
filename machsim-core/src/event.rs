//! The events a tapped firmware emits, as the core sees them.

use crate::homing::FirmwareState;
use crate::pin::PinMask;
use crate::switch::End;
use crate::{Axis, AxisMask, Ns, SpindleS, ToolNumber};

/// One thing the firmware did at a simulated instant.
#[derive(Clone, Debug, PartialEq, Eq)]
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
        /// S as the firmware applies it (rpm on a mill, power on a laser).
        s: SpindleS,
    },
    /// The power changed while the output state did not (spec qrdr, the tap's `Q` event): the stepper started a segment at
    /// another S (laser mode, `M4` scaling by speed, an override), or the beam went off at the end of a move.
    Power {
        /// When the segment started.
        at: Ns,
        /// S as the firmware applies it.
        s: SpindleS,
        /// The PWM duty a 1 MHz timer would get for it.
        duty: u32,
        /// The PWM period in the same timer counts.
        period: u32,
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
    /// The tool the probe model measures with changed before the firmware made it current (spec zr2q part A-i, the tap's `U`
    /// event): the core's tool change touches off with the tool it changes to. It moves nothing and is not the tool in the
    /// spindle: [`FirmwareEvent::ToolChanged`] is.
    Mounted {
        /// When.
        at: Ns,
        /// The tool the probe model uses from now on.
        tool: ToolNumber,
    },
    /// The probe input changed (spec n030): a pad touched or left.
    Probe {
        /// When it changed.
        at: Ns,
        /// The input is triggered.
        triggered: bool,
    },
    /// The block the firmware starts to step belongs to this program line (spec 8s5x); 0 means no line.
    Line {
        /// When the first step of the block follows.
        at: Ns,
        /// The 1-based program line, or 0.
        line: u32,
    },
    /// The firmware raised alarm `code` (spec kthx, the tap's `A` event). It changes no position.
    Alarm {
        /// When it was raised.
        at: Ns,
        /// The alarm code (`ALARM:<code>`).
        code: u32,
    },
    /// The inputs the firmware sees changed (spec anjs, the tap's `N` event): the axes whose limit input is active and, from
    /// part B, the control inputs (door, e-stop, reset, hold, start) that are. It moves nothing; the machine's own switch
    /// levels come from the thresholds and the steps.
    Inputs {
        /// When the level changed (the step that crossed a threshold, or the moment a scenario pressed an input).
        at: Ns,
        /// The axes whose limit input is active now.
        limits: AxisMask,
        /// The control inputs that are active now.
        controls: PinMask,
    },
    /// The firmware changed its state (spec anjs part A1, the tap's `R` event).
    State {
        /// When.
        at: Ns,
        /// The state it is in now.
        state: FirmwareState,
    },
    /// A homing cycle ended (spec anjs part A1, the tap's `H` event).
    Homed {
        /// When.
        at: Ns,
        /// The axes of the cycle.
        axes: AxisMask,
        /// The cycle succeeded.
        ok: bool,
    },
    /// A shut-off switch was pressed and took the power from the motors (spec anjs part A2, Frage 7d31, the tap's `O` event):
    /// this step was the machine's last. The controller stays on and the firmware goes on believing it moves.
    PowerCut {
        /// When (the tick of the step that pressed the switch).
        at: Ns,
        /// The axis of the switch.
        axis: Axis,
        /// Its end.
        end: End,
    },
    /// The simulator reached fault point `n` of the inputs file (spec kthx part D, the tap's `F` event). It changes
    /// nothing in the machine.
    FaultPoint {
        /// When it was reached or acknowledged.
        at: Ns,
        /// The fault point's number.
        n: u32,
    },
    /// A `[MSG:...]` line the firmware wrote to the sender (spec zr2q part A-iii, the tap's `W` event): its text between `[MSG:`
    /// and `]`, an empty `[MSG:]` as an empty text. It changes nothing in the machine. The tap writes it only while the firmware's
    /// tool change is `$341` 1 to 3 or an ATC (a macro), in the order of the wire; its tick is that of the event before it and
    /// only keeps the file in order.
    Message {
        /// The tick of the event before it.
        at: Ns,
        /// The text; at most [`crate::MESSAGE_MAX_BYTES`] bytes, no control character.
        text: String,
    },
    /// The core starts (`idle`) or stops waiting for the sender or a tool-change acknowledgement.
    /// Simulated time spent between the two depends on the host, not on the machine; callers that
    /// need a reproducible stream rebase it (spec yq50 part B). It does not change the machine.
    Idle {
        /// When the wait began or ended.
        at: Ns,
        /// The wait begins (`true`) or ends (`false`).
        idle: bool,
    },
}

impl FirmwareEvent {
    /// The instant of the event.
    #[must_use]
    pub fn at(&self) -> Ns {
        match *self {
            FirmwareEvent::Step { at, .. }
            | FirmwareEvent::Spindle { at, .. }
            | FirmwareEvent::Power { at, .. }
            | FirmwareEvent::Coolant { at, .. }
            | FirmwareEvent::ToolChanged { at, .. }
            | FirmwareEvent::Mounted { at, .. }
            | FirmwareEvent::Probe { at, .. }
            | FirmwareEvent::Line { at, .. }
            | FirmwareEvent::Alarm { at, .. }
            | FirmwareEvent::Inputs { at, .. }
            | FirmwareEvent::State { at, .. }
            | FirmwareEvent::Homed { at, .. }
            | FirmwareEvent::PowerCut { at, .. }
            | FirmwareEvent::FaultPoint { at, .. }
            | FirmwareEvent::Message { at, .. }
            | FirmwareEvent::Idle { at, .. } => at,
        }
    }

    /// The same event at another instant.
    #[must_use]
    pub(crate) fn at_time(&self, t: Ns) -> FirmwareEvent {
        let mut event = self.clone();
        match &mut event {
            FirmwareEvent::Step { at, .. }
            | FirmwareEvent::Spindle { at, .. }
            | FirmwareEvent::Power { at, .. }
            | FirmwareEvent::Coolant { at, .. }
            | FirmwareEvent::ToolChanged { at, .. }
            | FirmwareEvent::Mounted { at, .. }
            | FirmwareEvent::Probe { at, .. }
            | FirmwareEvent::Line { at, .. }
            | FirmwareEvent::Alarm { at, .. }
            | FirmwareEvent::Inputs { at, .. }
            | FirmwareEvent::State { at, .. }
            | FirmwareEvent::Homed { at, .. }
            | FirmwareEvent::PowerCut { at, .. }
            | FirmwareEvent::FaultPoint { at, .. }
            | FirmwareEvent::Message { at, .. }
            | FirmwareEvent::Idle { at, .. } => *at = t,
        }
        event
    }
}
