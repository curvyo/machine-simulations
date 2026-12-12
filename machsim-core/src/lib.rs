//! Deterministic core of the machine simulator: firmware step events in, machine position over simulated time out.
//!
//! No filesystem, network, clock, thread or process lives here (ADR 0nvx); callers pass text in,
//! and time is a value (`Ns`). The crate builds for `wasm32-unknown-unknown`.
#![forbid(unsafe_code)]

mod event;
mod machine;
mod parse;
pub mod playback;
mod run;
mod state;
pub mod stream;
mod units;

pub use event::FirmwareEvent;
pub use machine::{AxisConfig, Machine, MachineError};
pub use parse::{ParseError, ParseErrorKind, parse_events};
pub use run::{Run, RunError};
pub use state::{ApplyError, CoolantState, MachineState, OutOfTravel, SpindleState};
pub use units::{
    Axis, AxisMask, ClockRate, MAX_AXES, Mm, Ns, Rpm, Steps, StepsPerMm, Ticks, ToolNumber,
};
