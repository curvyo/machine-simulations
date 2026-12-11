//! Starts a tapped firmware simulator as a child process and bridges senders to it (ADR 0nvx, spec yq50).
//!
//! The firmware is only ever a separate process (ADR ad4v): this crate spawns it, keeps one TCP
//! connection to it for the whole run, offers 127.0.0.1 TCP and pty front ends that speak the
//! firmware's own protocol unchanged, and turns the event file's idle markers into a reproducible
//! stream.
#![forbid(unsafe_code)]

mod broker;
mod error;
mod process;
mod pty;
mod rebase;

pub use error::Error;
pub use process::{Config, Simulator, StopOutcome, locate};
pub use rebase::{RebaseError, rebase_idle};
