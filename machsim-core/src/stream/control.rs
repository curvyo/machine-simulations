//! The controls a run source accepts.

use serde::{Deserialize, Serialize};

/// A control message a source accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Control {
    /// Start or continue.
    Play,
    /// Stop the clock.
    Pause,
    /// Change the speed factor.
    Speed,
    /// Jump to a simulated time.
    Seek,
}
