//! What `Hello` says about the program; the lines themselves follow in `Program` messages.

use serde::{Deserialize, Serialize};

/// The most lines one `Program` message carries (spec 8s5x), so that a long program is never one huge JSON line.
pub const PROGRAM_CHUNK: usize = 500;

/// The program of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramInfo {
    /// How many lines the `Program` messages bring.
    pub lines: u32,
}
