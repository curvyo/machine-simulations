//! Starts a tapped firmware simulator as a child process and bridges senders to it (ADR 0nvx, spec yq50).
//!
//! The firmware is only ever a separate process (ADR ad4v): this crate spawns it, keeps one TCP
//! connection to it for the whole run, offers 127.0.0.1 TCP and pty front ends that speak the
//! firmware's own protocol unchanged, and turns the event file's idle markers into a reproducible
//! stream.
#![forbid(unsafe_code)]

mod activity;
mod broker;
mod error;
mod fluidnc;
mod g2core;
mod halsampler;
mod hold;
mod launch;
mod linuxcnc;
mod macros;
mod ports;
mod process;
mod progress;
mod pty;
mod query;
mod rebase;
mod sender;
mod watch;

pub use activity::{Connected, Item, Via};
pub use error::Error;
pub use fluidnc::{FluidNcConfig, TapConverter, TapError, fluidnc_tap_to_events, locate_fluidnc};
pub use g2core::{
    ConvertError, Converted, G2CoreConfig, Rejection, g2core_to_events, locate_g2core, run_g2core,
};
pub use halsampler::{Converter, SamplerError, halsampler_to_events};
pub use hold::{HoldGate, HoldInfo, HoldKind};
pub use linuxcnc::{BASE_PERIOD_NS, LinuxCnc, LinuxCncConfig, Outcome, locate_linuxcnc};
pub use macros::macro_folder;
pub use ports::{OFF, Ports, PortsConfig, checked_address, listen_address, network_warning};
pub use process::{Config, Simulator, StopOutcome, locate};
pub use query::{Prober, Replies};
pub use rebase::{RebaseError, rebase_idle, rebase_idle_marked};
pub use sender::{
    MAX_LINE_BYTES, MAX_LINES, TOOL_ACK, ToolEnd, number_lines, program_block, send_program,
    send_program_held, send_program_held_with, send_program_with, send_program_without_hold,
};
pub use watch::{Event, HoldChange, HoldDetector, Watch};
