//! The error codes the server sends to a client.

use serde::{Deserialize, Serialize};

/// Why the server refused or ended something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Another client is connected.
    Busy,
    /// The source does not accept this control.
    Unsupported,
    /// The message or its values are wrong.
    BadMessage,
    /// The source failed (for a live run: the firmware or its event file).
    Failed,
    /// A configuration file is missing or invalid; the old configuration stays.
    Config,
    /// `SeekLine` named a line at or after which nothing moves.
    NoMotion,
}
