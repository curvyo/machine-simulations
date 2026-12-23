//! The messages a client sends to the server.

use serde::{Deserialize, Serialize};

use super::LibraryValues;
use super::{ControllerId, Pace, SenderRequest, SpeedFactor};
use crate::changer::Slot;
use crate::job::JobValues;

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
        /// The job file to load (spec hzak); its machine, tools and material are used.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        job: Option<String>,
    },
    /// Read the current configuration files again.
    Reload,
    /// Use these job values (spec hzak); the server answers with the effect: a restart or a `Job`.
    SetJob {
        /// The whole job; its name and whether it is unsaved are the server's.
        job: JobValues,
    },
    /// Write the job as `jobs/<name>.toml` and make that its name.
    SaveJob {
        /// `a-z`, `0-9`, `-`, `_`, 1 to 64 characters, starting with a letter or digit.
        name: String,
    },
    /// Write the setup of the run as `<config>/scenarios/<name>.toml` (spec 2vw2, part C); the answer is `SetupSaved`.
    SaveSetup {
        /// The job name rules: `a-z`, `0-9`, `-`, `_`, 1 to 64 characters, starting with a letter or digit.
        name: String,
        /// Overwrite a file that is already there; without it the server answers `Error save` ending in
        /// [`SETUP_EXISTS`](super::SETUP_EXISTS) and leaves the file as it is.
        #[serde(default)]
        replace: bool,
    },
    /// Start a new, unsaved job from the current files.
    NewJob,
    /// Use these tool library values (spec a9j7); the server answers with the effect: a restart, a `Library` or `Error tools`.
    SetTools {
        /// The whole library; its file name and whether it is unsaved are the server's.
        library: LibraryValues,
    },
    /// Start a new, unsaved library of one tool (spec a9j7).
    NewTools,
    /// Write the library as `<config>/tools/<name>.toml` and make that its name; the answer is `Library`.
    SaveTools {
        /// The job name rules: `a-z`, `0-9`, `-`, `_`, 1 to 64 characters, starting with a letter or digit.
        name: String,
        /// Overwrite a file that is already there; without it the server answers `Error save` ending in
        /// [`SETUP_EXISTS`](super::SETUP_EXISTS) and leaves the file as it is.
        #[serde(default)]
        replace: bool,
        /// Remember the library for the machine as well (spec a9j7 part B): the library file is written first, then the
        /// machine's memory file.
        #[serde(default)]
        use_for_machine: bool,
    },
    /// Remember the library in use for the machine of the run (spec a9j7 part B); the answer is `MachineTools`.
    UseTools,
    /// Forget what the machine remembers: its memory file is deleted (spec a9j7 part B); the answer is `MachineTools`.
    ForgetTools,
    /// Use this assignment of tools to the magazine slots (spec a9j7 part C); the server answers with the effect.
    SetSlots {
        /// The whole assignment: every slot of the magazine with its tool.
        slots: Vec<Slot>,
    },
    /// Start a live run that waits in Setup (spec hzak, part B).
    Start,
    /// Stop a live run (spec hzak, part B).
    Stop,
    /// Go on after a hold, optionally mounting another tool (spec hzak, part C).
    Continue {
        /// The tool to mount instead of the programmed one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<u32>,
    },
    /// Say which tool is mounted at a hold of the sender source; the sender presses cycle start (spec 2vw2, part A).
    Mount {
        /// The tool that is in the spindle after the hold.
        tool: u32,
    },
    /// Replace the run: the machine, the controller and what plays (spec s9ke part B). Exactly one of `program` (needs
    /// `controller`), `recording` and `sender` (needs `controller`).
    Open {
        /// A machine file's name or `db:<id>`.
        machine: String,
        /// The controller of a live run.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        controller: Option<ControllerId>,
        /// A name in `programs/` or an absolute path.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        program: Option<String>,
        /// A name in `programs/` or an absolute path.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recording: Option<String>,
        /// Nothing plays: a sender connects (spec 2vw2).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sender: Option<SenderRequest>,
        /// Real time or fast; missing: real time.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pace: Option<Pace>,
        /// A job file; missing: the current job values are kept.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        job: Option<String>,
        /// A tool library for this run only (spec a9j7 part B); missing: the precedence of the setup decides.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tools: Option<String>,
    },
}
