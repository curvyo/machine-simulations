//! What `Hello` says about the run's setup and what the server can run (spec s9ke part B): the run, the controllers, the
//! programs, and the request `Open` makes of them.

use serde::{Deserialize, Serialize};

use super::Source;

/// A controller the server can run a program on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControllerId {
    /// The grblHAL simulator.
    Grblhal,
    /// LinuxCNC in sim mode.
    Linuxcnc,
    /// FluidNC's POSIX build.
    Fluidnc,
    /// g2core's host simulator.
    G2core,
}

/// How fast a controller runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaceKind {
    /// Real time or as fast as possible, the customer's choice.
    Free,
    /// Only as fast as possible.
    FastOnly,
    /// Only in real time.
    RealTimeOnly,
}

impl ControllerId {
    /// The four controllers in the order the picker lists them.
    pub const ALL: [ControllerId; 4] = [
        ControllerId::Grblhal,
        ControllerId::Linuxcnc,
        ControllerId::Fluidnc,
        ControllerId::G2core,
    ];

    /// The word of `--controller` and of the stream.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            ControllerId::Grblhal => "grblhal",
            ControllerId::Linuxcnc => "linuxcnc",
            ControllerId::Fluidnc => "fluidnc",
            ControllerId::G2core => "g2core",
        }
    }

    /// The name as the customer reads it.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            ControllerId::Grblhal => "grblHAL",
            ControllerId::Linuxcnc => "LinuxCNC",
            ControllerId::Fluidnc => "FluidNC",
            ControllerId::G2core => "g2core",
        }
    }

    /// How fast this controller runs.
    #[must_use]
    pub fn pace(self) -> PaceKind {
        match self {
            ControllerId::Grblhal => PaceKind::Free,
            ControllerId::Linuxcnc => PaceKind::RealTimeOnly,
            ControllerId::Fluidnc | ControllerId::G2core => PaceKind::FastOnly,
        }
    }

    /// Holds, work zero, the tool setter and the touch plate work (grblHAL only).
    #[must_use]
    pub fn setup(self) -> bool {
        self == ControllerId::Grblhal
    }

    /// An outside sender can connect to this controller (spec 2vw2).
    #[must_use]
    pub fn sender(self) -> bool {
        matches!(self, ControllerId::Grblhal | ControllerId::Fluidnc)
    }
}

/// How fast a run goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pace {
    /// The simulated clock follows the wall clock.
    #[default]
    RealTime,
    /// As fast as possible.
    Fast,
}

/// Where the outside sender of a sender run connects, as asked for (spec 2vw2).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderRequest {
    /// The TCP address as typed (`5000`, `127.0.0.1:0`); `null` is `127.0.0.1` with a free port.
    #[serde(default)]
    pub tcp: Option<String>,
    /// A pty as well.
    #[serde(default)]
    pub pty: bool,
    /// A non-loopback address is allowed.
    #[serde(default)]
    pub open_to_network: bool,
}

/// What the run was opened with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunInfo {
    /// Recorded or live.
    pub source: Source,
    /// The controller; `null` for a recording.
    pub controller: Option<ControllerId>,
    /// The program, as given in `Open` or on the command line.
    pub program: Option<String>,
    /// The recording, as given.
    pub recording: Option<String>,
    /// How fast it goes.
    pub pace: Pace,
    /// The sender request of a sender run.
    #[serde(default)]
    pub sender: Option<SenderRequest>,
}

/// One controller of `Hello.controllers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControllerInfo {
    /// Which.
    pub name: ControllerId,
    /// The server finds its program now.
    pub available: bool,
    /// When not available: the path searched and the build script.
    pub reason: Option<String>,
    /// How fast it runs.
    pub pace: PaceKind,
    /// Holds, work zero, the tool setter and the touch plate work.
    pub setup: bool,
    /// An outside sender can connect.
    pub sender: bool,
}

impl ControllerInfo {
    /// The entry of `name` with the answer of the lookup: its program, or why it is missing.
    #[must_use]
    pub fn of(name: ControllerId, lookup: Result<(), String>) -> ControllerInfo {
        ControllerInfo {
            name,
            available: lookup.is_ok(),
            reason: lookup.err(),
            pace: name.pace(),
            setup: name.setup(),
            sender: name.sender(),
        }
    }
}

/// The files of `<config>/programs/`, sorted, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Programs {
    /// G-code: `*.nc`, `*.ngc`, `*.gcode`, `*.tap`.
    #[serde(default)]
    pub gcode: Vec<String>,
    /// Recordings: `*.events.txt`, `*.events.txt.gz`.
    #[serde(default)]
    pub recordings: Vec<String>,
}

impl Programs {
    /// Sorts a folder's file names into the two lists; other names are not listed.
    #[must_use]
    pub fn of_names(names: impl IntoIterator<Item = String>) -> Programs {
        let mut programs = Programs::default();
        for name in names {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".events.txt") || lower.ends_with(".events.txt.gz") {
                programs.recordings.push(name);
            } else if [".nc", ".ngc", ".gcode", ".tap"]
                .iter()
                .any(|end| lower.ends_with(end))
            {
                programs.gcode.push(name);
            }
        }
        programs.gcode.sort();
        programs.recordings.sort();
        programs
    }
}
