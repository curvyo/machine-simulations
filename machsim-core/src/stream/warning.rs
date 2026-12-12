//! The warnings the stream carries, by code.

use serde::{Deserialize, Serialize};

/// What a warning is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningCode {
    /// A magazine slot holds a tool the loaded library does not contain.
    UnknownSlotTool,
    /// The program changed to a tool that is in no magazine slot.
    NotInMagazine,
    /// The program changed to a tool the library does not contain.
    UnknownTool,
}

/// A warning about the configuration, sent in `Hello`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarningLine {
    /// What kind.
    pub code: WarningCode,
    /// For people.
    pub text: String,
}
