//! The messages a client sends to the server.

use serde::{Deserialize, Serialize};

use super::SpeedFactor;

/// A message from the client to the server.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ClientMessage {
    /// Start or continue the clock.
    Play,
    /// Stop the clock.
    Pause,
    /// Set the speed.
    Speed {
        /// The factor or `"max"`.
        factor: SpeedFactor,
    },
    /// Jump to a simulated time; negative values are refused by the server.
    Seek {
        /// Target time in nanoseconds.
        at_ns: i64,
    },
    /// Jump to the moment the program line starts to move (recorded runs with line markers only; spec 8s5x). A line
    /// without motion jumps to the next line that moves.
    SeekLine {
        /// The 1-based line; negative values and numbers beyond any program are `bad_message`.
        line: i64,
    },
    /// Use other configuration files (names as in `Hello.available`); a missing field keeps the current one.
    Configure {
        /// The machine file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
        /// The tool library.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tools: Option<String>,
        /// The material.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material: Option<String>,
    },
    /// Read the current configuration files again.
    Reload,
}
