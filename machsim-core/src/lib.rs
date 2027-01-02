//! Deterministic core of the machine simulator: firmware step events in, machine position and cut stock over simulated time out.
//!
//! No filesystem, network, clock, thread or process lives here (ADR 0nvx); callers pass text in,
//! and time is a value (`Ns`). The crate builds for `wasm32-unknown-unknown`.
#![forbid(unsafe_code)]

pub mod alarms;
pub mod catalog;
pub mod changer;
pub mod config;
pub mod cut;
pub mod dose;
pub mod dump;
mod event;
pub mod fault;
pub mod homing;
pub mod job;
pub mod laser;
mod lines;
mod machine;
pub mod mount;
pub mod open;
mod parse;
pub mod pin;
pub mod playback;
pub mod points;
pub mod probe;
mod program;
pub mod recent;
mod run;
pub mod slip;
mod state;
pub mod stock;
pub mod stream;
pub mod switch;
pub mod table;
pub mod table_run;
pub mod tool_change;
mod units;

pub use event::FirmwareEvent;
pub use laser::{CurvePoint, LaserSpec, MachineKind, MaterialLaser};
pub use machine::{AxisConfig, Machine, MachineError};
pub use parse::{
    EventFile, MESSAGE_MAX_BYTES, ParseError, ParseErrorKind, decode_event_bytes, parse_event_file,
    parse_event_file_cut_short, parse_events, whole_lines,
};
pub use program::Program;
pub use run::{Run, RunError};
pub use state::{ApplyError, CoolantState, MachineState, OutOfTravel, SpindleState};
pub use units::{
    Axis, AxisMask, ClockRate, Degrees, FeedRate, JPerMm2, Joules, MAX_AXES, Mm, Mm2, Mm3,
    MmPerJPerMm2, Ns, SScale, SpindleS, SpindleSError, SpindleSpeed, Steps, StepsPerMm, Ticks,
    ToolNumber, Um, Watts,
};
