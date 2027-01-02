//! The playback of one run or live feed, as stream messages.
//!
//! Time is a value: the caller passes the wall time that passed (`advance`) or the events that
//! arrived (`push`); nothing here reads a clock.

mod control;
mod dose;
mod hold;
mod homing;
mod live;
mod run;
mod table;

pub use hold::ToolCheckError;

use crate::catalog::MachineFacts;
use crate::changer::{Change, Changer, Timeline};
use crate::cut::{StockRun, ToolTable};
use crate::job::JobInfo;
use crate::lines;
use crate::mount::ToolPlan;
use crate::probe::Probes;
use crate::stock::Stock;
use crate::stream::{
    Available, ChangerInfo, ConfigNames, FORMAT_VERSION, LiveState, MachineInfo, MaterialInfo,
    PROGRAM_CHUNK, ProgramInfo, ServerMessage, Source, SpeedFactor, StockInfo, ToolInfo,
    WarningLine,
};
use crate::{ApplyError, FirmwareEvent, Machine, MachineState, Ns, Program, Run, Steps};

/// Positions are sampled at most this often in simulated time (10 ms).
const SAMPLE_NS: u64 = 10_000_000;
/// Speed `max` advances this much simulated time per call (1 s).
const MAX_CHUNK_NS: u64 = 1_000_000_000;

/// Why a live feed was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PlaybackError {
    /// An event does not fit the machine.
    #[error(transparent)]
    Apply(#[from] ApplyError),
    /// An event is earlier than the one before it.
    #[error("an event is earlier than the event before it")]
    OutOfOrder,
}

/// Whether the position at the end of a stretch is sent.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    /// Only grid points.
    Skip,
    /// Also the end, when the tool moved since the last `Position`.
    IfChanged,
    /// Also the end, always.
    Always,
}

/// What `Hello` says about the configuration files; the server fills it, the playback only sends it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HelloConfig {
    /// The files in use.
    pub config: ConfigNames,
    /// The files there are.
    pub available: Available,
    /// The material of the stock.
    pub material: Option<MaterialInfo>,
    /// Warnings about the configuration.
    pub warnings: Vec<WarningLine>,
    /// The tool setter and the touch plate.
    pub probes: Probes,
    /// The job (spec hzak).
    pub job: JobInfo,
    /// The facts of a machine from the machine database (spec 95sn).
    pub machine_facts: Option<MachineFacts>,
    /// What the run was opened with (spec s9ke part B).
    pub run: Option<crate::stream::RunInfo>,
    /// The controllers and whether each is built.
    pub controllers: Vec<crate::stream::ControllerInfo>,
    /// The files of `programs/`.
    pub programs: crate::stream::Programs,
    /// The tool library in use (spec a9j7).
    pub library: Option<crate::stream::LibraryInfo>,
    /// What the machine remembers of its tools (spec a9j7 part B).
    pub machine_tools: Option<crate::stream::MachineToolsInfo>,
}

/// A run being played to one client, or a live run being followed.
// Each of the switches (live, playing, ended, and the two that hold `Line` messages back) is a fact of its own.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug)]
pub struct Playback {
    machine: Machine,
    events: Vec<FirmwareEvent>,
    live: bool,
    state: MachineState,
    next: usize,
    now: Ns,
    playing: bool,
    speed: SpeedFactor,
    ended: bool,
    sent: Option<(Vec<Steps>, Vec<i64>)>,
    /// First and last step of a recorded run: the span in which every wall tick sends a `Position`.
    motion: Option<(Ns, Ns)>,
    tools: ToolTable,
    /// The stock as cut up to `now`, if the run has one.
    stock: Option<StockRun>,
    /// The uncut stock, the start of every seek.
    stock_start: Option<StockRun>,
    /// Events before this index are already in `stock`.
    stock_next: usize,
    /// The changer's timeline: the live feed goes through it (a recorded run went through a copy at the start).
    timeline: Timeline,
    /// The changes of the events so far, in time order.
    changes: Vec<Change>,
    /// Changes before this index are announced.
    change_next: usize,
    /// Changes before this index have sent their warnings (once per playback, also across seeks).
    warned: usize,
    /// The laser warnings sent so far (`z_without_axis`, `tool_change_on_laser`): each once per run, not again after a seek.
    laser_warned: [bool; 2],
    /// The laser's dose map, meter and warnings as of `now` (spec qrdr parts C and D); `None` for a mill.
    laser: Option<crate::dose::LaserRun>,
    /// The laser before its first event, the start of every seek.
    laser_start: Option<crate::dose::LaserRun>,
    /// Events before this index are already in `laser`.
    laser_next: usize,
    /// The laser warnings sent so far (not again after a seek).
    dose_warned: usize,
    /// A mill's check of the tool against its table, as of `now` (spec mr92 part B); `None` for a laser.
    table_run: Option<crate::table_run::TableRun>,
    /// The check before its first event, the start of every seek.
    table_start: Option<crate::table_run::TableRun>,
    /// Events before this index are already in `table_run`.
    table_next: usize,
    /// The `tool_in_table` warnings sent so far (not again after a seek).
    table_warned: usize,
    /// The switches, the firmware's state and the homing phases as of `now` (spec anjs part A1).
    homing: crate::homing::HomingRun,
    /// Events before this index are already in `homing`.
    homing_next: usize,
    /// The meter as last sent, and when.
    meter_sent: Option<(Ns, crate::dose::Meter)>,
    /// The firmware time of the last pushed live event (before the changer's delay).
    raw_last: Option<Ns>,
    /// What `Hello` says about the configuration.
    config: HelloConfig,
    /// The program of the run, if it has one (spec 8s5x).
    program: Option<Program>,
    /// `Line` messages are held back (a seek or a late client replays the events up to a time and sends one `Line`).
    quiet_lines: bool,
    /// A late live client was told the history is coming: the first push sends one `Line` for all of it.
    catching_up: bool,
    /// Where a live run stands, as `Hello` tells it (spec hzak, part B).
    live_state: LiveState,
    /// The tool in the spindle at the start and the mounts (spec hzak, part C).
    plan: ToolPlan,
    /// Recorded: the changes that stop the clock, as indices into `changes`; `Continue` is a control.
    holds: hold::Holds,
    /// Live: the server holds the run at `M6` and `M0` and takes `Continue`.
    live_holds: bool,
    /// The ports of the sender source, as `Hello` tells them (spec 2vw2, part A).
    sender: Option<crate::stream::SenderInfo>,
    /// A server that waits for `Open`: `Hello.source` is `none`, no controls (spec s9ke part B).
    idle: bool,
}

fn check(machine: &Machine, events: &[FirmwareEvent]) -> Result<(), ApplyError> {
    for event in events {
        if let FirmwareEvent::Step { at, axes, .. } = *event
            && let Some(axis) = axes.axes().find(|axis| machine.axis(*axis).is_none())
        {
            return Err(ApplyError::UnknownAxis { at, axis });
        }
    }
    Ok(())
}

impl Playback {
    /// Plays a recorded run, paused at 0 at speed 1.
    ///
    /// # Errors
    /// [`ApplyError`] when an event does not fit the machine.
    pub fn recorded(run: &Run) -> Result<Playback, ApplyError> {
        check(run.machine(), run.events())?;
        Ok(
            Playback::new(run.machine().clone(), run.events().to_vec(), false)
                .with_program(run.program().cloned()),
        )
    }

    /// Follows a live run on `machine`; events come in through [`Playback::push`].
    #[must_use]
    pub fn live(machine: Machine) -> Playback {
        Playback::new(machine, Vec::new(), true)
    }

    /// The playback of a server that has no run yet: `Hello` says source `none` and offers no control.
    #[must_use]
    pub fn idle(machine: Machine) -> Playback {
        let mut playback = Playback::new(machine, Vec::new(), false);
        playback.idle = true;
        playback
    }

    fn new(machine: Machine, events: Vec<FirmwareEvent>, live: bool) -> Playback {
        let state = MachineState::new(&machine);
        let table_run = crate::table_run::TableRun::new(&machine, ToolTable::new(), None);
        let homing = crate::homing::HomingRun::new(&machine);
        Playback {
            table_start: table_run.clone(),
            table_run,
            table_next: 0,
            table_warned: 0,
            motion: motion(&events),
            machine,
            events,
            live,
            state,
            next: 0,
            now: Ns(0),
            playing: false,
            speed: SpeedFactor::Factor(1.0),
            ended: false,
            sent: None,
            tools: ToolTable::new(),
            stock: None,
            stock_start: None,
            stock_next: 0,
            timeline: Timeline::default(),
            changes: Vec::new(),
            change_next: 0,
            warned: 0,
            laser_warned: [false; 2],
            laser: None,
            laser_start: None,
            laser_next: 0,
            dose_warned: 0,
            homing,
            homing_next: 0,
            meter_sent: None,
            raw_last: None,
            config: HelloConfig::default(),
            program: None,
            quiet_lines: false,
            catching_up: false,
            live_state: LiveState::Running,
            plan: ToolPlan::default(),
            holds: hold::Holds::default(),
            live_holds: false,
            sender: None,
            idle: false,
        }
    }

    /// The start state of a run: every axis at 0, the start tool in the spindle.
    pub(super) fn fresh_state(&self) -> MachineState {
        MachineState::new(&self.machine).with_tool(self.plan.start)
    }

    /// The same playback with the job's tool plan: the start tool, the mounts and whether a manual change holds the clock
    /// (call after `with_cutting` and before `with_changer`).
    #[must_use]
    pub fn with_tool_plan(mut self, plan: ToolPlan) -> Playback {
        self.state = MachineState::new(&self.machine).with_tool(plan.start);
        let start = plan.start;
        for run in [&mut self.stock, &mut self.stock_start]
            .into_iter()
            .flatten()
        {
            *run = run.clone().with_tool(start);
        }
        self.plan = plan;
        self.reset_table_run();
        self
    }

    /// The same playback of a live run that stops at `M6` and `M0` and takes `Continue` (grblHAL, spec hzak part C).
    #[must_use]
    pub fn with_live_holds(mut self) -> Playback {
        self.live_holds = true;
        self
    }

    /// The same playback of a live run whose source is an outside sender: `Hello.sender`, the controls `Start`, `Stop` and
    /// `Mount` (no `Continue`: cycle start belongs to the sender, spec 2vw2).
    #[must_use]
    pub fn with_sender(mut self, sender: Option<crate::stream::SenderInfo>) -> Playback {
        self.sender = sender;
        self
    }

    /// The same playback of a live run in the given state (`Hello.live`).
    #[must_use]
    pub fn with_live_state(mut self, state: LiveState) -> Playback {
        self.live_state = state;
        self
    }

    /// Sets the state `Hello` tells for a live run.
    pub fn set_live_state(&mut self, state: LiveState) {
        self.live_state = state;
    }

    /// The same playback with a tool changer: every event after a tool change waits for the change time (call after
    /// `with_cutting`, whose tool table tells unknown tools, and before `begin`).
    #[must_use]
    pub fn with_changer(mut self, changer: Changer) -> Playback {
        self.timeline = Timeline::new(changer, &self.tools).with_plan(self.plan.clone());
        if !self.live {
            let (events, waits) = self.timeline.clone().rebase(&self.events);
            self.motion = motion(&events);
            self.events = events;
            self.changes = waits;
            self.holds = hold::Holds::of(&self.plan, self.timeline.changer());
        }
        self
    }

    /// The same playback with what `Hello` says about the configuration files.
    #[must_use]
    pub fn with_config(mut self, config: HelloConfig) -> Playback {
        self.config = config;
        self
    }

    /// The same playback with the program the run was made from (spec 8s5x).
    #[must_use]
    pub fn with_program(mut self, program: Option<Program>) -> Playback {
        self.program = program;
        self
    }

    /// The `Program` messages that follow `Hello`; none for a run without a program.
    #[must_use]
    pub fn program_messages(&self) -> Vec<ServerMessage> {
        let Some(program) = &self.program else {
            return Vec::new();
        };
        program
            .lines()
            .chunks(PROGRAM_CHUNK)
            .enumerate()
            .map(|(index, lines)| ServerMessage::Program {
                // A program has at most 100 000 lines; the sizes here are far below `u32::MAX`.
                first: u32::try_from(index * PROGRAM_CHUNK + 1).unwrap_or(u32::MAX),
                lines: lines.to_vec(),
            })
            .collect()
    }

    /// Whether the client is told the program line: the run has a program or `Line` markers.
    pub(super) fn sends_lines(&self) -> bool {
        self.program.is_some() || lines::has_lines(&self.events)
    }

    /// The `Line` message for the state now.
    pub(super) fn line_message(&self, at: Ns) -> ServerMessage {
        ServerMessage::Line {
            at_ns: at,
            line: self.state.line(),
        }
    }

    /// The speed.
    #[must_use]
    pub fn speed(&self) -> SpeedFactor {
        self.speed
    }

    /// The same playback with a tool table and, unless `None`, a stock that the run cuts (call before `begin`).
    #[must_use]
    pub fn with_cutting(mut self, stock: Option<Stock>, tools: ToolTable) -> Playback {
        let run = stock.map(|stock| StockRun::new(&self.machine, stock, tools.clone()));
        self.stock_start.clone_from(&run);
        self.stock = run;
        self.stock_next = 0;
        self.tools = tools;
        self.reset_table_run();
        self
    }

    /// The stock as cut so far, if the run has one.
    #[must_use]
    pub fn stock(&self) -> Option<&Stock> {
        self.stock.as_ref().map(StockRun::stock)
    }

    /// The `Hello` for this source.
    #[must_use]
    pub fn hello(&self) -> ServerMessage {
        ServerMessage::Hello {
            format_version: FORMAT_VERSION,
            source: if self.idle {
                Source::None
            } else if self.live {
                Source::Live
            } else {
                Source::Recorded
            },
            machine: MachineInfo::from(&self.machine),
            duration_ns: (!self.live && !self.idle).then(|| self.duration()),
            controls: self.controls(),
            stock: self.stock().map(StockInfo::from),
            tools: self
                .tools
                .entries()
                .map(|(number, tool)| {
                    ToolInfo::described(number, &tool, self.tools.details(number))
                })
                .collect(),
            config: self.config.config.clone(),
            available: self.config.available.clone(),
            changer: ChangerInfo::from(self.timeline.changer()),
            material: self.config.material.clone(),
            warnings: self.config.warnings.clone(),
            probes: self.config.probes,
            program: self.program.as_ref().map(|program| ProgramInfo {
                // A program has at most 100 000 lines.
                lines: u32::try_from(program.len()).unwrap_or(u32::MAX),
            }),
            job: self.config.job.clone(),
            live: self.live.then_some(self.live_state),
            machine_facts: self.config.machine_facts.clone(),
            sender: self.sender.clone(),
            run: self.config.run.clone(),
            controllers: self.config.controllers.clone(),
            programs: self.config.programs.clone(),
            sheet: self
                .laser
                .as_ref()
                .and_then(crate::dose::LaserRun::sheet)
                .map(crate::dose::LaserSheet::info),
            library: self.config.library.clone(),
            machine_tools: self.config.machine_tools.clone(),
        }
    }

    /// The job as `Hello` and `Job` tell it.
    #[must_use]
    pub fn job(&self) -> &JobInfo {
        &self.config.job
    }

    /// Replaces the job `Hello` tells (a save, a rename, a change of `confirm`).
    pub fn set_job(&mut self, job: JobInfo, jobs: Vec<String>) {
        self.config.config.job.clone_from(&job.name);
        self.follow_confirm(job.values.confirm);
        self.config.job = job;
        self.config.available.jobs = jobs;
    }

    /// The tool library as `Hello` tells it.
    #[must_use]
    pub fn library(&self) -> Option<&crate::stream::LibraryInfo> {
        self.config.library.as_ref()
    }

    /// Replaces the library `Hello` tells (a save, a change of the title).
    pub fn set_library(&mut self, library: crate::stream::LibraryInfo, tools: Vec<String>) {
        self.config.config.tools.clone_from(&library.name);
        self.config.library = Some(library);
        self.config.available.tools = tools;
    }

    /// Replaces what `Hello` tells of the machine's memory (a `UseTools`, a `ForgetTools`, a save for the machine).
    pub fn set_machine_tools(
        &mut self,
        machine_tools: crate::stream::MachineToolsInfo,
        available: Vec<crate::stream::MachineToolsName>,
    ) {
        self.config.machine_tools = Some(machine_tools);
        self.config.available.machine_tools = available;
    }

    /// The time of the last event of a recorded run; 0 for a live run and an empty one.
    #[must_use]
    pub fn duration(&self) -> Ns {
        self.events.last().map_or(Ns(0), FirmwareEvent::at)
    }

    /// The simulated time the playback has reached.
    #[must_use]
    pub fn now(&self) -> Ns {
        self.now
    }
}

/// The first and last step of `events`: the span in which every wall tick sends a `Position`.
fn motion(events: &[FirmwareEvent]) -> Option<(Ns, Ns)> {
    let mut steps = events
        .iter()
        .filter(|event| matches!(event, FirmwareEvent::Step { .. }))
        .map(FirmwareEvent::at);
    let first = steps.next();
    first.map(|first| (first, steps.next_back().unwrap_or(first)))
}
