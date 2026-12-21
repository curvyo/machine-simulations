//! The values the folded stream is made of: the link state, what `Hello` told, a running change, a hold, a warning.

use machsim_core::dose::SheetInfo;
use machsim_core::probe::Probes;
use machsim_core::stream::{
    Available, ChangerInfo, ConfigNames, Control, HoldReason, MaterialInfo, SenderPeer, Source,
    ToolInfo,
};
use machsim_core::{LaserSpec, Ns, ToolNumber};

/// Where the link to the server stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connection {
    /// No server at the socket yet.
    Waiting,
    /// Connected; `Hello` follows or has come.
    Connected,
    /// The server went away or closed the stream.
    Disconnected,
    /// The server speaks another stream format; nothing more is interpreted.
    Unsupported {
        /// The server's `format_version`.
        found: u32,
        /// What this app speaks.
        supported: u32,
    },
}

/// What `Hello` told: source, machine and the controls the source accepts.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    /// Recorded or live.
    pub source: Source,
    /// The machine's name.
    pub machine: String,
    /// Travel per axis (min, max) in mm, X first.
    pub travel: Vec<(f64, f64)>,
    /// The table under the travel (spec mr92 part B).
    pub table: machsim_core::table::Table,
    /// The laser head; `None` for a mill (spec qrdr).
    pub laser: Option<LaserSpec>,
    /// The machine has no Z of its own: the Z travel in `travel` is not one.
    pub phantom_z: bool,
    /// The laser's sheet and its dose cell; `None` for a mill or a laser run without a material (spec qrdr part C).
    pub sheet: Option<SheetInfo>,
    /// The laser values (`optical_power_w`, `s_max`, `air_assist`) a database entry did not state: the simulator's own.
    pub laser_assumed: Vec<String>,
    /// Length of a recorded run.
    pub duration: Option<Ns>,
    /// Control messages the source accepts.
    pub controls: Vec<Control>,
    /// The server's tool table.
    pub tools: Vec<ToolInfo>,
    /// The configuration files in use.
    pub config: ConfigNames,
    /// The configuration files there are.
    pub available: Available,
    /// The tool changer.
    pub changer: ChangerInfo,
    /// The material of the stock.
    pub material: Option<MaterialInfo>,
    /// The tool setter and the touch plate.
    pub probes: Probes,
    /// How many program lines `Hello` announced; `None` when the run has no program (spec 8s5x).
    pub program: Option<u32>,
    /// The machine's limit and home switches (spec anjs part A1).
    pub switches: Vec<machsim_core::switch::Switch>,
    /// The switches are the mapping's assumption (a catalog machine), not a machine file's.
    pub switches_assumed: bool,
}

/// A tool change the machine is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeShown {
    /// The tool before.
    pub from: Option<ToolNumber>,
    /// The new tool.
    pub to: ToolNumber,
    /// Its magazine slot.
    pub slot: Option<u32>,
    /// When the new tool is in the spindle.
    pub until: Ns,
}

/// The hold the run waits at (spec hzak, part C): what the server said, until the run goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoldShown {
    /// Why.
    pub reason: HoldReason,
    /// The tool in the spindle.
    pub from: Option<u32>,
    /// The tool the program asks for; `None` at a program pause.
    pub to: Option<u32>,
    /// The tool the mount table puts in.
    pub suggested: Option<u32>,
    /// The program line of the `M6` or `M0`.
    pub line: Option<u32>,
}

/// One line of the warnings list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarningShown {
    /// Simulated time (0 for the configuration's warnings).
    pub at: Ns,
    /// The text.
    pub text: String,
}

/// Where an outside sender connects to, and whether one does (spec 2vw2, part A): `Hello.sender` and the `Sender` messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SenderShown {
    /// The bound TCP address.
    pub tcp: Option<String>,
    /// The pty device.
    pub pty: Option<String>,
    /// The TCP port is open to the network.
    pub network: bool,
    /// Who is connected.
    pub connected: Option<SenderPeer>,
}

/// One row of the Received log: a line (or realtime byte) the sender sent and the answer, if it was not `ok`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceivedRow {
    /// Its number per power-on.
    pub n: u32,
    /// The line as received.
    pub text: String,
    /// The firmware's answer when it was not `ok`.
    pub answer: Option<String>,
}
