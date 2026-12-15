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
    /// Jump to the start of a program line (spec 8s5x).
    SeekLine,
    /// Start a live run that waits in Setup (spec hzak, part B).
    Start,
    /// Stop a live run (spec hzak, part B).
    Stop,
    /// Go on after a hold (spec hzak, part C).
    Continue,
    /// Say which tool is mounted at a hold of the sender source (spec 2vw2, part A).
    Mount,
}
