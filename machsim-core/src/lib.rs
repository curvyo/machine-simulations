//! Deterministic core of the machine simulator: firmware step events in, machine position and cut stock over simulated time out.
//!
//! No filesystem, network, clock, thread or process lives here (ADR 0nvx); callers pass text in,
//! and time is a value (`Ns`). The crate builds for `wasm32-unknown-unknown`.
#![forbid(unsafe_code)]

pub mod changer;
pub mod config;
pub mod cut;
mod event;
mod machine;
mod parse;
pub mod playback;
pub mod probe;
mod run;
mod state;
pub mod stock;
pub mod stream;
mod units;

pub use event::FirmwareEvent;
pub use machine::{AxisConfig, Machine, MachineError};
pub use parse::{ParseError, ParseErrorKind, parse_events};
pub use run::{Run, RunError};
pub use state::{ApplyError, CoolantState, MachineState, OutOfTravel, SpindleState};
pub use units::{
    Axis, AxisMask, ClockRate, Degrees, MAX_AXES, Mm, Mm3, Ns, Rpm, Steps, StepsPerMm, Ticks,
    ToolNumber, Um,
};
