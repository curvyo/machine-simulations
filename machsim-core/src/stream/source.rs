//! Where a run comes from.

use serde::{Deserialize, Serialize};

/// Where the run comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// A finished event file; play, pause, speed and seek work.
    Recorded,
    /// A firmware process that is running now; it can only be watched.
    Live,
    /// A server that waits for `Open` (spec s9ke part B): no run.
    None,
}
