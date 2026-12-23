//! The messages the server sends to a client.

use serde::{Deserialize, Serialize};

use super::{
    Available, ChangerInfo, ConfigNames, Control, ControllerInfo, ErrorCode, LibraryInfo,
    MachineInfo, MachineToolsInfo, MachineToolsName, MaterialInfo, ProgramInfo, Programs, RunInfo,
    SenderInfo, SenderPeer, Source, SpeedFactor, StockInfo, ToolInfo, WarningCode, WarningLine,
};
use super::{HoldReason, LiveState};
use crate::catalog::{CatalogEntry, MachineFacts, SnapshotInfo};
use crate::dose::{Meter, SheetInfo};
use crate::homing::{FirmwareState, Phase};
use crate::job::JobInfo;
use crate::probe::Probes;
use crate::switch::End;
use crate::{Axis, Mm, Ns, SpindleS, ToolNumber, Um, Watts};

/// The end of the `Error save` text that answers `SaveSetup { replace: false }` for a file that exists (spec 2vw2, part C).
pub const SETUP_EXISTS: &str = "the file exists";

/// A message from the server to the client.
// `Hello` is large (format 3 added the configuration); it is sent once per connection and every message is encoded
// and dropped right after it is made, so boxing its fields would only cost readability at every construction site.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ServerMessage {
    /// Always first.
    Hello {
        /// The stream format.
        format_version: u32,
        /// Recorded or live.
        source: Source,
        /// The machine.
        machine: MachineInfo,
        /// Length of a recorded run.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ns: Option<Ns>,
        /// The control messages the source accepts.
        controls: Vec<Control>,
        /// The stock grid; `null` when the server runs without stock.
        stock: Option<StockInfo>,
        /// The tool table; a number without an entry is a flat 6 mm end mill.
        tools: Vec<ToolInfo>,
        /// The configuration files in use.
        config: ConfigNames,
        /// The configuration files there are.
        available: Available,
        /// The tool changer.
        changer: ChangerInfo,
        /// The material of the stock; `null` for the built-in stock.
        material: Option<MaterialInfo>,
        /// Warnings about the configuration (for example `unknown_slot_tool`).
        warnings: Vec<WarningLine>,
        /// The tool setter and the touch plate; both `null` without them.
        #[serde(default)]
        probes: Probes,
        /// The program of the run; `null` when the run has none (spec 8s5x).
        #[serde(default)]
        program: Option<ProgramInfo>,
        /// The job: its name, whether it is unsaved, and its values (spec hzak).
        #[serde(default)]
        job: JobInfo,
        /// Where a live run stands; absent for a recorded run (spec hzak).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        live: Option<LiveState>,
        /// The values of a machine from the machine database with where each comes from; `null` for a machine file
        /// or the built-in machine (spec 95sn).
        #[serde(default)]
        machine_facts: Option<MachineFacts>,
        /// The ports an outside sender connects to; absent unless the run's source is a sender (spec 2vw2).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sender: Option<SenderInfo>,
        /// What the run was opened with; `null` for an idle server (spec s9ke part B).
        #[serde(default)]
        run: Option<RunInfo>,
        /// The controllers and whether the server finds each one's program now.
        #[serde(default)]
        controllers: Vec<ControllerInfo>,
        /// The files of `<config>/programs/`.
        #[serde(default)]
        programs: Programs,
        /// The sheet of a laser run and the dose map's cell; `null` for a mill or a laser without a material (spec qrdr).
        #[serde(default)]
        sheet: Option<SheetInfo>,
        /// The tool library in use: its file, its title and whether it is unsaved; `null` without one (spec a9j7).
        #[serde(default)]
        library: Option<LibraryInfo>,
        /// What the machine remembers of its tools; `null` for a laser (spec a9j7 part B).
        #[serde(default)]
        machine_tools: Option<MachineToolsInfo>,
    },
    /// The machines of the machine database, once per connection right after `Hello` and its `Program` lines
    /// (spec 95sn).
    Catalog {
        /// The pinned copy of the database.
        snapshot: SnapshotInfo,
        /// Every machine, sorted by id.
        entries: Vec<CatalogEntry>,
    },
    /// Lines of the program, at most [`PROGRAM_CHUNK`](super::PROGRAM_CHUNK) per message; all of them follow
    /// `Hello` before `State`.
    Program {
        /// The 1-based number of the first line in `lines`.
        first: u32,
        /// The lines, in order.
        lines: Vec<String>,
    },
    /// The program line the firmware is at from `at_ns` on; 0 for none (spec 8s5x).
    Line {
        /// When.
        at_ns: Ns,
        /// The 1-based line, or 0.
        line: u32,
    },
    /// The tool is at this position (machine coordinates, mm).
    Position {
        /// Simulated time.
        at_ns: Ns,
        /// X.
        x: Mm,
        /// Y.
        y: Mm,
        /// Z.
        z: Mm,
    },
    /// New absolute heights of a rectangle of stock cells (the bounding rectangle of the cells that changed).
    StockDelta {
        /// Simulated time.
        at_ns: Ns,
        /// First column.
        i0: u32,
        /// First row.
        j0: u32,
        /// Columns.
        w: u32,
        /// Rows.
        h: u32,
        /// Heights in micrometres, row-major (`h` rows of `w`).
        heights_um: Vec<Um>,
    },
    /// New absolute doses of a rectangle of the sheet's cells, in µJ/mm² (spec qrdr part C).
    DoseDelta {
        /// Simulated time.
        at_ns: Ns,
        /// First column.
        i0: u32,
        /// First row.
        j0: u32,
        /// Columns.
        w: u32,
        /// Rows.
        h: u32,
        /// Doses, row-major (`h` rows of `w`).
        ujmm2: Vec<u32>,
    },
    /// What the power meter reads at `at_ns` (spec qrdr part C).
    Meter {
        /// Simulated time.
        at_ns: Ns,
        /// The reading.
        meter: Meter,
    },
    /// The client clears its trail and sets every stock cell to `top_z`; the path up to `at_ns` follows.
    Reset {
        /// Simulated time the path runs up to.
        at_ns: Ns,
    },
    /// The spindle output changed.
    Spindle {
        /// When.
        at_ns: Ns,
        /// Running.
        on: bool,
        /// Counter-clockwise.
        ccw: bool,
        /// S as the firmware applies it, in thousandths.
        s: SpindleS,
    },
    /// The power changed while the output state did not (the firmware's `Q` event).
    Power {
        /// When.
        at_ns: Ns,
        /// S as the firmware applies it, in thousandths.
        s: SpindleS,
        /// The watts of that S on a laser machine (its power curve); `null` on a mill.
        watts: Option<Watts>,
    },
    /// The coolant outputs changed.
    Coolant {
        /// When.
        at_ns: Ns,
        /// Flood coolant.
        flood: bool,
        /// Mist coolant.
        mist: bool,
    },
    /// The firmware made a tool current.
    Tool {
        /// When.
        at_ns: Ns,
        /// The tool.
        tool: ToolNumber,
        /// The tool the program asked for, set only when another one is mounted (spec hzak, part C).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        programmed: Option<ToolNumber>,
    },
    /// The probe input changed (spec n030).
    Probe {
        /// When.
        at_ns: Ns,
        /// The input is triggered.
        triggered: bool,
    },
    /// A limit or home switch changed (spec anjs part A1): the machine's position is at or beyond it, or no longer.
    Switch {
        /// When.
        at_ns: Ns,
        /// The axis.
        axis: Axis,
        /// The end of the axis.
        end: End,
        /// Pressed now.
        pressed: bool,
    },
    /// A shut-off switch took the power from the motors (spec anjs part A2, Frage 7d31): the machine stands where it is
    /// from `at_ns` on, the controller stays on and goes on believing it moves.
    PowerCut {
        /// When.
        at_ns: Ns,
        /// The axis of the switch.
        axis: Axis,
        /// Its end.
        end: End,
        /// Where the axis stands (machine mm).
        position: Mm,
    },
    /// The firmware's state changed (spec anjs part A1, the tap's `R` event).
    Firmware {
        /// When.
        at_ns: Ns,
        /// The new state.
        state: FirmwareState,
    },
    /// An axis of a homing cycle is in this phase from `at_ns` on (spec anjs part A1).
    Homing {
        /// When.
        at_ns: Ns,
        /// The axis.
        axis: Axis,
        /// The phase.
        phase: Phase,
    },
    /// A homing cycle ended (spec anjs part A1).
    Homed {
        /// When.
        at_ns: Ns,
        /// The axes of the cycle.
        axes: Vec<Axis>,
        /// The cycle succeeded; the axes are homed.
        ok: bool,
    },
    /// The firmware raised an alarm (spec anjs part A1, the tap's `A` event).
    Alarm {
        /// When.
        at_ns: Ns,
        /// `ALARM:<code>`.
        code: u32,
        /// Our own words for the code.
        text: String,
    },
    /// The machine stops for a tool change; `Tool` follows at `at_ns + duration_ns`.
    ToolChange {
        /// When the wait begins (after a seek or for a late client: now).
        at_ns: Ns,
        /// The tool before, if any.
        from: Option<ToolNumber>,
        /// The new tool.
        to: ToolNumber,
        /// The magazine slot of `to`; `null` for a manual changer or a tool outside the magazine.
        slot: Option<u32>,
        /// How long the wait lasts from `at_ns`.
        duration_ns: Ns,
        /// The tool the program asked for, set only when another one is mounted (spec hzak, part C).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        programmed: Option<ToolNumber>,
    },
    /// Something worth telling; the run goes on.
    Warning {
        /// When.
        at_ns: Ns,
        /// What kind.
        code: WarningCode,
        /// For people.
        text: String,
    },
    /// A step left an axis outside its travel.
    OutOfTravel {
        /// When.
        at_ns: Ns,
        /// Which axis.
        axis: Axis,
        /// Where the axis is after the step.
        position: Mm,
    },
    /// The clock after a control message.
    State {
        /// The clock runs.
        playing: bool,
        /// The speed.
        speed: SpeedFactor,
        /// Simulated time.
        at_ns: Ns,
    },
    /// The run is over.
    Ended {
        /// Simulated time of the end.
        at_ns: Ns,
    },
    /// The job changed without a restart: it was saved or renamed, or only `confirm` changed (spec hzak).
    Job {
        /// The job now.
        job: JobInfo,
        /// The names in `jobs/`, sorted.
        #[serde(default)]
        jobs: Vec<String>,
    },
    /// The tool library changed without a restart: it was saved, or only its title changed (spec a9j7).
    Library {
        /// The library now.
        library: LibraryInfo,
        /// The names in `tools/`, sorted.
        #[serde(default)]
        tools: Vec<String>,
    },
    /// What the machine remembers of its tools changed without a restart: `UseTools`, `ForgetTools` or `SaveTools` with
    /// `use_for_machine` (spec a9j7 part B).
    MachineTools {
        /// The machine's memory now.
        machine_tools: MachineToolsInfo,
        /// The machines that remember a library, sorted.
        #[serde(default)]
        available: Vec<MachineToolsName>,
    },
    /// `SaveSetup` wrote the file (spec 2vw2, part C).
    SetupSaved {
        /// The file, absolute.
        path: String,
        /// The names in `scenarios/`, sorted.
        #[serde(default)]
        scenarios: Vec<String>,
    },
    /// The state of a live run changed (spec hzak, part B).
    LiveState {
        /// When.
        at_ns: Ns,
        /// The new state.
        state: LiveState,
    },
    /// The run waits for `Continue` (spec hzak, part C).
    Hold {
        /// When.
        at_ns: Ns,
        /// Why.
        reason: HoldReason,
        /// The tool in the spindle.
        from: Option<ToolNumber>,
        /// The tool the program asked for; `null` for a program pause.
        to: Option<ToolNumber>,
        /// The tool the mount table puts in; `null` for a program pause.
        suggested: Option<ToolNumber>,
        /// The program line of the `M6` or `M0`, if the server sent it.
        line: Option<u32>,
    },
    /// The sender connected or left (spec 2vw2, part A).
    Sender {
        /// Who is connected now; `null` when nobody is.
        connected: Option<SenderPeer>,
    },
    /// A line the sender sent, or a realtime byte (`~`, `!`, `0x18`, `0xNN`).
    SenderLine {
        /// The 1-based number, counted per power-on across reconnects.
        n: u32,
        /// The line as received, or the realtime byte's text.
        text: String,
    },
    /// The firmware answered line `n` with something other than `ok`.
    SenderAnswer {
        /// The number of the line.
        n: u32,
        /// The answer, for example `error:22`.
        answer: String,
    },
    /// Something was refused or failed.
    Error {
        /// What kind.
        code: ErrorCode,
        /// For people.
        text: String,
    },
}
