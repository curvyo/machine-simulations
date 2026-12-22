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
    /// `SetJob` or `NewJob` carried values that are not allowed; the old job stays (spec hzak).
    Job,
    /// `SetTools` or `NewTools` carried values that are not allowed; the old library stays (spec a9j7).
    Tools,
    /// `SaveJob` could not write the file: the name breaks the rule or the folder is not writable.
    Save,
    /// The job cannot change while a live run is running (spec hzak, part B).
    Running,
    /// `Continue` came while nothing was held (spec hzak, part C).
    NotHeld,
    /// `Open` was refused; nothing changed (spec s9ke part B).
    Open,
}
