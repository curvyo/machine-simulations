//! The state of a live run and the reasons it holds (spec hzak).

use serde::{Deserialize, Serialize};

/// Where a live run stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LiveState {
    /// No firmware process yet; the job can be edited.
    Setup,
    /// The firmware runs the program.
    Running,
    /// Waiting for `Continue`.
    Held,
    /// The program ended; the job can be edited.
    Ended,
}

/// Why a run waits for `Continue`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldReason {
    /// A manual tool change (`M6`).
    ToolChange,
    /// A program pause (`M0`).
    ProgramPause,
    /// The outside sender pressed `!` (spec 2vw2, part A).
    FeedHold,
}
