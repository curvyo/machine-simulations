//! What the app knows about the run: the last messages folded into one value, and the trail.

use std::collections::VecDeque;
use std::path::PathBuf;

use bevy::math::Vec3;
use bevy::prelude::Resource;
use machsim_core::job::JobInfo;
use machsim_core::stream::{
    Control, ErrorCode, LibraryInfo, LibraryValues, LiveState, MachineToolsInfo, ServerMessage,
    Source, SpeedFactor,
};
use machsim_core::{Ns, SpindleS, ToolNumber};

pub use crate::model_types::{
    ChangeShown, Connection, HoldShown, Info, ReceivedRow, SenderShown, WarningShown,
};
use crate::net::NetEvent;
pub use crate::trail::{TRAIL_CAP, Trail};

/// Why the job's fields are disabled while a live run runs (spec hzak criterion 29).
pub const LIVE_JOB_FIXED: &str = "live run running: stop it to change the job";
/// Why the job's fields are disabled without a server.
pub const JOB_DISCONNECTED: &str = "Disconnected";

/// The warnings list keeps at most this many lines; the oldest are dropped.
pub const WARNINGS_CAP: usize = 50;
/// The Received log keeps at most this many rows (spec 2vw2 criterion 21).
pub const RECEIVED_CAP: usize = 1000;

/// The folded stream: connection, what `Hello` said, and the latest value of everything else.
// The latest value of each switch the stream reports is a bool of its own; a bit set would hide what they are.
#[allow(clippy::struct_excessive_bools)]
#[derive(Resource, Debug)]
pub struct Sim {
    /// The socket path, for the status text.
    pub socket: PathBuf,
    /// Link state.
    pub connection: Connection,
    /// `Hello` of the current connection.
    pub info: Option<Info>,
    /// Counts `Hello`s, so that systems notice a new machine.
    pub hello_serial: u32,
    /// The clock runs (recorded runs).
    pub playing: bool,
    /// The playback speed.
    pub speed: SpeedFactor,
    /// Simulated time of the latest message.
    pub at: Ns,
    /// Tool position in mm.
    pub position: Vec3,
    /// Spindle on, counter-clockwise, rpm.
    pub spindle: (bool, bool, SpindleS),
    /// What the laser's power meter reads (spec qrdr part C).
    pub meter: machsim_core::dose::Meter,
    /// Flood and mist coolant.
    pub coolant: (bool, bool),
    /// Current tool number, if announced.
    pub tool: Option<u32>,
    /// The run is over.
    pub ended: bool,
    /// An axis left its travel at the latest report.
    pub out_of_travel: bool,
    /// The latest `Error` text (other than a configuration error).
    pub error: Option<String>,
    /// The latest `Error config` text, until the next `Hello`.
    pub config_error: Option<String>,
    /// The tool change in progress.
    pub change: Option<ChangeShown>,
    /// The probe input is triggered (a tool touches the setter or the plate).
    pub probe: bool,
    /// Warnings, newest first, at most [`WARNINGS_CAP`].
    pub warnings: VecDeque<WarningShown>,
    /// The program lines received so far (spec 8s5x); line `n` is `program[n - 1]`.
    pub program: Vec<String>,
    /// The program line the firmware is at; 0 for none.
    pub line: u32,
    /// A `Line` message came since the last `Hello`.
    pub line_seen: bool,
    /// Counts the `Error no_motion` answers, so that the G-code panel notices a new one.
    pub no_motion: u32,
    /// The job of the run (spec hzak): name, unsaved, values with the defaults filled in.
    pub job: JobInfo,
    /// The names in `jobs/`, sorted.
    pub jobs: Vec<String>,
    /// Counts the `Hello` and `Job` messages, so that the Job panel notices new values.
    pub job_serial: u32,
    /// Counts the `Error job` answers, so that the Job panel takes its edit back.
    pub job_errors: u32,
    /// The latest `Error job` text, until the next `Hello`, `Job` or valid edit.
    pub job_error: Option<String>,
    /// The latest `Error save` text, until the next `Hello` or `Job`.
    pub save_error: Option<String>,
    /// The tool library in use: its file, its title, whether it is unsaved (spec a9j7); `None` without one.
    pub library: Option<LibraryInfo>,
    /// Counts the `Hello` and `Library` messages, so that the Tools tab notices new values.
    pub tools_serial: u32,
    /// Counts the `Error tools` answers, so that the Tools tab takes its edit back.
    pub tools_errors: u32,
    /// The latest `Error tools` text, until the next `Hello`, `Library` or valid edit.
    pub tools_error: Option<String>,
    /// Counts the `Error save` answers.
    pub save_errors: u32,
    /// What the machine remembers of its tools (spec a9j7 part B); `None` for a laser and before `Hello`.
    pub machine_tools: Option<MachineToolsInfo>,
    /// Where a live run stands (spec hzak, part B); `None` for a recorded run and before `Hello`.
    pub live: Option<LiveState>,
    /// The hold the run waits at, if it does (spec hzak, part C).
    pub hold: Option<HoldShown>,
    /// The tool the program asked for, while another one is mounted instead.
    pub programmed: Option<u32>,
    /// The server the app started, if any (spec s9ke part A).
    pub server: crate::server_state::ServerNote,
    /// The binary of the server the app started, for the message about another stream format.
    pub server_bin: Option<PathBuf>,
    /// The sender ports when the run's source is an outside sender (spec 2vw2, part A).
    pub sender: Option<SenderShown>,
    /// What the sender sent, oldest first, at most [`RECEIVED_CAP`] rows.
    pub received: VecDeque<ReceivedRow>,
    /// The switches, the firmware's state and the homing phases (spec anjs part A1).
    pub homing: crate::homing_view::HomingShown,
    /// What the start screen reads: the catalog, the controllers, the programs, how the run was opened (spec s9ke part B).
    pub start: crate::start_data::StartData,
}

impl Sim {
    /// A fresh state that waits for the server at `socket`.
    #[must_use]
    pub fn new(socket: PathBuf) -> Sim {
        Sim {
            socket,
            connection: Connection::Waiting,
            info: None,
            hello_serial: 0,
            playing: false,
            speed: SpeedFactor::Factor(1.0),
            at: Ns(0),
            position: Vec3::ZERO,
            spindle: (false, false, SpindleS(0)),
            meter: machsim_core::dose::Meter::default(),
            coolant: (false, false),
            tool: None,
            ended: false,
            out_of_travel: false,
            error: None,
            config_error: None,
            change: None,
            probe: false,
            warnings: VecDeque::new(),
            program: Vec::new(),
            line: 0,
            line_seen: false,
            no_motion: 0,
            job: JobInfo::default(),
            jobs: Vec::new(),
            job_serial: 0,
            job_errors: 0,
            job_error: None,
            save_error: None,
            library: None,
            tools_serial: 0,
            tools_errors: 0,
            tools_error: None,
            save_errors: 0,
            machine_tools: None,
            live: None,
            hold: None,
            programmed: None,
            server: crate::server_state::ServerNote::Outside,
            server_bin: None,
            sender: None,
            received: VecDeque::new(),
            homing: crate::homing_view::HomingShown::default(),
            start: crate::start_data::StartData::default(),
        }
    }

    /// The tool in the spindle of a live run that waits to start: the job's start tool.
    fn waiting_tool(&self) -> Option<u32> {
        match self.live {
            Some(LiveState::Setup | LiveState::Ended) => self.job.values.start_tool,
            _ => None,
        }
    }

    /// Whether the job can be changed now; else why not (the tooltip of the disabled controls).
    ///
    /// # Errors
    /// The reason: a live run keeps its job, and without a server nothing can be sent.
    pub fn job_editable(&self) -> Result<(), &'static str> {
        match (&self.connection, &self.info) {
            (Connection::Connected, Some(info)) if info.source == Source::Recorded => Ok(()),
            // A live run waits in Setup and, once over, in Ended: the job can change then. A server that does not say
            // where the run stands is taken to be running.
            (Connection::Connected, Some(_))
                if matches!(self.live, Some(LiveState::Setup))
                    || (self.live == Some(LiveState::Ended) && self.sender.is_none()) =>
            {
                Ok(())
            }
            (Connection::Connected, Some(_)) => Err(LIVE_JOB_FIXED),
            _ => Err(JOB_DISCONNECTED),
        }
    }

    /// The tool library as the server holds it: its title and the tools of `Hello`; `None` without a library.
    #[must_use]
    pub fn library_values(&self) -> Option<LibraryValues> {
        let (library, info) = (self.library.as_ref()?, self.info.as_ref()?);
        Some(LibraryValues {
            name: library.title.clone(),
            tools: info.tools.clone(),
        })
    }

    /// Whether the tool library has changes that are not in its file.
    #[must_use]
    pub fn library_dirty(&self) -> bool {
        self.library.as_ref().is_some_and(|library| library.dirty)
    }

    /// Whether the magazine in force differs from what the machine remembers (spec a9j7 part C).
    #[must_use]
    pub fn slots_dirty(&self) -> bool {
        self.machine_tools
            .as_ref()
            .is_some_and(|remembered| remembered.slots_dirty)
    }

    /// Whether the tool library or the magazine has changes that nothing keeps: the requests that replace the setup ask
    /// "Discard changes?" while this is true.
    #[must_use]
    pub fn tools_dirty(&self) -> bool {
        self.library_dirty() || self.slots_dirty()
    }

    /// The gauge length of the current tool in mm: from the spindle's gauge line to its tip; 0 before the first change
    /// and for a tool without one.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn gauge_length(&self) -> f32 {
        let (Some(info), Some(number)) = (&self.info, self.tool) else {
            return 0.0;
        };
        info.tools
            .iter()
            .find(|entry| entry.number == ToolNumber(number))
            .map_or(0.0, |entry| entry.gauge_length.0 as f32)
    }

    /// The tool tip in mm: the machine position (the gauge line) lowered by the gauge length.
    #[must_use]
    pub fn tip(&self) -> Vec3 {
        self.position - Vec3::new(0.0, 0.0, self.gauge_length())
    }

    /// Whether the configuration can change (a recorded run, or a live run that is not running).
    #[must_use]
    pub fn configurable(&self) -> bool {
        self.job_editable().is_ok()
    }

    /// A live run in Setup or Ended can be started; the controller of the sender source is on in Setup, so only Ended.
    #[must_use]
    pub fn startable(&self) -> bool {
        self.supports(Control::Start)
            && match self.sender {
                Some(_) => self.live == Some(LiveState::Ended),
                None => matches!(self.live, Some(LiveState::Setup | LiveState::Ended)),
            }
    }

    /// A live run that runs can be stopped; the sender source's controller can be turned off in Setup too.
    #[must_use]
    pub fn stoppable(&self) -> bool {
        self.supports(Control::Stop)
            && match self.sender {
                Some(_) => matches!(
                    self.live,
                    Some(LiveState::Setup | LiveState::Running | LiveState::Held)
                ),
                None => matches!(self.live, Some(LiveState::Running | LiveState::Held)),
            }
    }

    fn warn(&mut self, at: Ns, text: String) {
        // A seek replays the run's warnings from the start: the ones the list already shows are not shown twice.
        if self
            .warnings
            .iter()
            .any(|shown| shown.at == at && shown.text == text)
        {
            return;
        }
        self.warnings.push_front(WarningShown { at, text });
        self.warnings.truncate(WARNINGS_CAP);
    }

    /// Whether the source accepts this control.
    #[must_use]
    pub fn supports(&self, control: Control) -> bool {
        self.info
            .as_ref()
            .is_some_and(|info| info.controls.contains(&control))
    }

    /// Folds one event of the link into the state and the trail.
    pub fn apply(&mut self, event: NetEvent, trail: &mut Trail) {
        if matches!(self.connection, Connection::Unsupported { .. }) {
            return;
        }
        match event {
            NetEvent::Waiting => self.connection = Connection::Waiting,
            NetEvent::Connected => {
                // The last scene stays on screen while waiting; a new connection starts a new path.
                trail.clear();
                self.connection = Connection::Connected;
                self.error = None;
            }
            NetEvent::Closed => self.connection = Connection::Disconnected,
            NetEvent::Unsupported { found, supported } => {
                self.connection = Connection::Unsupported { found, supported };
            }
            NetEvent::BadLine(text) => self.error = Some(text),
            NetEvent::Message(message) => self.message(message, trail),
        }
    }

    fn message(&mut self, message: ServerMessage, trail: &mut Trail) {
        if self.start.message(&message) {
            return;
        }
        match message {
            hello @ ServerMessage::Hello { .. } => self.hello(hello, trail),
            // The stock is folded by `stock::StockView`.
            // The stock and the dose map are folded by `stock::StockView` and `laser_view::LaserView`.
            ServerMessage::StockDelta { .. } | ServerMessage::DoseDelta { .. } => {}
            library @ (ServerMessage::Library { .. }
            | ServerMessage::MachineTools { .. }
            | ServerMessage::Error {
                code: ErrorCode::Tools | ErrorCode::Save,
                ..
            }) => self.library_message(library),
            clock @ (ServerMessage::Position { .. }
            | ServerMessage::Reset { .. }
            | ServerMessage::OutOfTravel { .. }
            | ServerMessage::State { .. }
            | ServerMessage::Ended { .. }) => self.clock(clock, trail),
            other => self.equipment(other),
        }
    }

    /// Starts over with a `Hello`: the run state is reset and the configuration taken over.
    fn hello(&mut self, message: ServerMessage, trail: &mut Trail) {
        let ServerMessage::Hello {
            source,
            machine,
            duration_ns,
            controls,
            tools,
            config,
            available,
            changer,
            material,
            warnings,
            probes,
            program,
            job,
            live,
            sender,
            run,
            controllers,
            programs,
            machine_facts,
            sheet,
            library,
            machine_tools,
            ..
        } = message
        else {
            // invariant: `message` is a `Hello`, the only caller passes one.
            return;
        };
        trail.clear();
        self.start.hello(run, controllers, programs);
        self.hello_serial += 1;
        self.playing = false;
        self.ended = false;
        self.out_of_travel = false;
        self.at = Ns(0);
        self.config_error = None;
        self.change = None;
        self.probe = false;
        self.spindle = (false, false, SpindleS(0));
        self.coolant = (false, false);
        self.meter = machsim_core::dose::Meter::default();
        // A live run that waits in Setup has the job's start tool in the spindle; a recorded one is told by a `Tool`.
        self.job = job;
        self.live = live;
        self.tool = self.waiting_tool();
        self.programmed = None;
        self.hold = None;
        self.warnings.clear();
        self.jobs.clone_from(&available.jobs);
        self.job_serial += 1;
        self.job_error = None;
        self.save_error = None;
        self.library = library;
        self.machine_tools = machine_tools;
        self.tools_serial += 1;
        self.tools_error = None;
        self.program.clear();
        self.line = 0;
        self.line_seen = false;
        self.received.clear();
        self.homing.clear();
        self.sender = sender.map(|info| SenderShown {
            tcp: info.tcp,
            pty: info.pty,
            network: info.network,
            connected: info.connected,
        });
        for warning in warnings {
            self.warn(Ns(0), warning.text);
        }
        self.info = Some(Info {
            source,
            machine: machine.name,
            travel: machine.axes.iter().map(|a| (a.min.0, a.max.0)).collect(),
            table: machine.table,
            laser: machine.laser,
            sheet,
            phantom_z: machine.phantom_z,
            switches_assumed: machine_facts.as_ref().is_some_and(|facts| {
                facts.facts.iter().any(|row| {
                    row.key == "switch_positions"
                        && row.origin == machsim_core::stream::Origin::Assumed
                })
            }),
            switches: machine.switches,
            laser_assumed: machine_facts
                .into_iter()
                .flat_map(|facts| facts.facts)
                .filter(|row| row.origin == machsim_core::stream::Origin::Assumed)
                .map(|row| row.key)
                .collect(),
            duration: duration_ns,
            controls,
            tools,
            config,
            available,
            changer,
            material,
            probes,
            program: program.map(|program| program.lines),
        });
    }

    /// Folds the messages of the tool library: the library saved or retitled, an edit refused (spec a9j7).
    fn library_message(&mut self, message: ServerMessage) {
        match message {
            ServerMessage::Library { library, tools } => {
                if let Some(info) = &mut self.info {
                    info.config.tools.clone_from(&library.name);
                    info.available.tools = tools;
                }
                self.library = Some(library);
                self.tools_serial += 1;
                self.tools_error = None;
                self.save_error = None;
            }
            ServerMessage::MachineTools {
                machine_tools,
                available,
            } => {
                if let Some(info) = &mut self.info {
                    info.available.machine_tools = available;
                }
                self.machine_tools = Some(machine_tools);
                self.save_error = None;
            }
            ServerMessage::Error {
                code: ErrorCode::Save,
                text,
            } => {
                self.save_error = Some(text);
                self.save_errors += 1;
            }
            ServerMessage::Error { text, .. } => {
                self.tools_error = Some(text);
                self.tools_errors += 1;
            }
            // `message` passes only the messages above.
            _ => {}
        }
    }

    /// Folds the position, clock and run-end messages into the state and the trail.
    #[allow(clippy::cast_possible_truncation)]
    fn clock(&mut self, message: ServerMessage, trail: &mut Trail) {
        match message {
            ServerMessage::Position { at_ns, x, y, z } => {
                self.at = at_ns;
                // Millimetres fit an f32 far below its resolution needs here.
                self.position = Vec3::new(x.0 as f32, y.0 as f32, z.0 as f32);
                trail.push(self.tip());
            }
            ServerMessage::Reset { .. } => {
                trail.clear();
                self.meter = machsim_core::dose::Meter::default();
                self.ended = false;
                // A seek into a wait repeats its `ToolChange` right after, and into a contact its `Probe`.
                self.change = None;
                self.probe = false;
                // The replay from 0 announces the tool again; before its first change there is none, but a live run
                // that is not running has its start tool in the spindle.
                self.tool = self.waiting_tool();
                self.programmed = None;
                self.hold = None;
                // The `Line` that follows the `Reset` says where the run is.
                self.line = 0;
                // A power-on of the sender source (or a late join) starts the Received log over.
                self.received.clear();
                // The replay that follows tells the switches and the phase of its time again.
                self.homing.clear();
            }
            ServerMessage::OutOfTravel { .. } => self.out_of_travel = true,
            ServerMessage::State {
                playing,
                speed,
                at_ns,
            } => {
                self.playing = playing;
                self.speed = speed;
                self.at = at_ns;
                self.ended = false;
                if playing {
                    self.hold = None;
                }
            }
            ServerMessage::Ended { at_ns } => {
                self.at = at_ns;
                self.playing = false;
                self.ended = true;
                self.hold = None;
            }
            // `message` passes only the messages above.
            _ => {}
        }
    }

    /// Folds a message of the switches and of homing.
    fn homing_message(&mut self, message: &ServerMessage) {
        let switches = self
            .info
            .as_ref()
            .map_or(&[][..], |info| &info.switches[..]);
        self.homing.fold(message, switches);
    }

    /// Folds the messages of the sender source: who is connected, the lines it sent, the answers to them.
    fn sender_message(&mut self, message: ServerMessage) {
        match message {
            ServerMessage::Sender { connected } => {
                if let Some(sender) = &mut self.sender {
                    sender.connected = connected;
                }
            }
            ServerMessage::SenderLine { n, text } => {
                self.received.push_back(ReceivedRow {
                    n,
                    text,
                    answer: None,
                });
                while self.received.len() > RECEIVED_CAP {
                    self.received.pop_front();
                }
            }
            ServerMessage::SenderAnswer { n, answer } => {
                if let Some(row) = self.received.iter_mut().rev().find(|row| row.n == n) {
                    row.answer = Some(answer);
                }
            }
            // `equipment` passes only the messages above.
            _ => {}
        }
    }

    /// Folds the spindle, coolant, tool, tool change, warning and error messages into the state.
    fn equipment(&mut self, message: ServerMessage) {
        match message {
            ServerMessage::Spindle { on, ccw, s, .. } => self.spindle = (on, ccw, s),
            ServerMessage::Power { s, .. } => self.spindle.2 = s,
            ServerMessage::Meter { meter, .. } => self.meter = meter,
            ServerMessage::Coolant { flood, mist, .. } => self.coolant = (flood, mist),
            ServerMessage::Tool {
                tool, programmed, ..
            } => {
                self.tool = Some(tool.0);
                self.programmed = programmed.map(|programmed| programmed.0);
                self.change = None;
            }
            ServerMessage::Hold {
                reason,
                from,
                to,
                suggested,
                line,
                ..
            } => {
                self.hold = Some(HoldShown {
                    reason,
                    from: from.map(|tool| tool.0),
                    to: to.map(|tool| tool.0),
                    suggested: suggested.map(|tool| tool.0),
                    line,
                });
            }
            ServerMessage::ToolChange {
                at_ns,
                from,
                to,
                slot,
                duration_ns,
                ..
            } => {
                self.change = Some(ChangeShown {
                    from,
                    to,
                    slot,
                    until: Ns(at_ns.0.saturating_add(duration_ns.0)),
                });
            }
            ServerMessage::Probe { triggered, .. } => self.probe = triggered,
            homing @ (ServerMessage::Switch { .. }
            | ServerMessage::Firmware { .. }
            | ServerMessage::Homing { .. }
            | ServerMessage::Homed { .. }
            | ServerMessage::Alarm { .. }
            | ServerMessage::PowerCut { .. }) => self.homing_message(&homing),
            sender @ (ServerMessage::Sender { .. }
            | ServerMessage::SenderLine { .. }
            | ServerMessage::SenderAnswer { .. }) => self.sender_message(sender),
            ServerMessage::LiveState { state, .. } => {
                self.live = Some(state);
                if state != LiveState::Held {
                    self.hold = None;
                }
            }
            ServerMessage::Program { first, lines } => {
                // `first` is 1-based; a message that does not continue the program replaces what follows it.
                let at = usize::try_from(first).map_or(0, |first| first.saturating_sub(1));
                self.program.truncate(at);
                self.program.extend(lines);
            }
            ServerMessage::Line { line, .. } => {
                self.line = line;
                self.line_seen = true;
            }
            ServerMessage::Error {
                code: ErrorCode::NoMotion,
                ..
            } => self.no_motion += 1,
            ServerMessage::Warning { at_ns, text, .. } => self.warn(at_ns, text),
            ServerMessage::Error {
                code: ErrorCode::Config,
                text,
            } => self.config_error = Some(text),
            ServerMessage::Job { job, jobs } => {
                self.job = job;
                self.jobs = jobs;
                self.job_serial += 1;
                self.job_error = None;
                self.save_error = None;
            }
            ServerMessage::Error {
                code: ErrorCode::Job,
                text,
            } => {
                self.job_error = Some(text);
                self.job_errors += 1;
            }
            ServerMessage::Error { text, .. } => self.error = Some(text),
            // `message` passes only the messages above.
            _ => {}
        }
    }
}
