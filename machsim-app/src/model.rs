//! What the app knows about the run: the last messages folded into one value, and the trail.

use std::collections::VecDeque;
use std::path::PathBuf;

use bevy::math::Vec3;
use bevy::prelude::Resource;
use machsim_core::job::JobInfo;
use machsim_core::probe::Probes;
use machsim_core::stream::{
    Available, ChangerInfo, ConfigNames, Control, ErrorCode, MaterialInfo, ServerMessage, Source,
    SpeedFactor, ToolInfo,
};
use machsim_core::{Ns, Rpm, ToolNumber};

use crate::net::NetEvent;

/// Why the job's fields are disabled in a live run (spec hzak criterion 21).
pub const LIVE_JOB_FIXED: &str = "live run: the job is fixed while it runs";
/// Why the job's fields are disabled without a server.
pub const JOB_DISCONNECTED: &str = "Disconnected";

/// The trail keeps at most this many points; the oldest are dropped.
pub const TRAIL_CAP: usize = 100_000;
/// The warnings list keeps at most this many lines; the oldest are dropped.
pub const WARNINGS_CAP: usize = 50;
/// A `Position` closer than this (mm) to the last trail point did not move the tool.
const MOVED: f32 = 1e-6;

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

/// One line of the warnings list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarningShown {
    /// Simulated time (0 for the configuration's warnings).
    pub at: Ns,
    /// The text.
    pub text: String,
}

/// The tool path so far.
#[derive(Resource, Debug)]
pub struct Trail {
    points: VecDeque<Vec3>,
    bounds: Option<(Vec3, Vec3)>,
    /// Shown or hidden; the points stay either way.
    pub visible: bool,
}

impl Default for Trail {
    fn default() -> Self {
        Trail {
            points: VecDeque::new(),
            bounds: None,
            visible: true,
        }
    }
}

impl Trail {
    /// Adds a point if the tool moved since the last one.
    pub fn push(&mut self, point: Vec3) {
        if self
            .points
            .back()
            .is_some_and(|last| last.distance(point) <= MOVED)
        {
            return;
        }
        if self.points.len() == TRAIL_CAP {
            self.points.pop_front();
        }
        self.points.push_back(point);
        self.bounds = Some(self.bounds.map_or((point, point), |(low, high)| {
            (low.min(point), high.max(point))
        }));
    }

    /// Forgets every point.
    pub fn clear(&mut self) {
        self.points.clear();
        self.bounds = None;
    }

    /// The box around every point pushed since the last clear (points dropped at the cap stay in it).
    #[must_use]
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        self.bounds
    }

    /// The points, oldest first.
    pub fn points(&self) -> impl ExactSizeIterator<Item = &Vec3> {
        self.points.iter()
    }

    /// How many points there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}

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
    pub spindle: (bool, bool, Rpm),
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
            spindle: (false, false, Rpm(0)),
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
        }
    }

    /// Whether the job can be changed now; else why not (the tooltip of the disabled controls).
    ///
    /// # Errors
    /// The reason: a live run keeps its job, and without a server nothing can be sent.
    pub fn job_editable(&self) -> Result<(), &'static str> {
        match (&self.connection, &self.info) {
            (Connection::Connected, Some(info)) if info.source == Source::Recorded => Ok(()),
            (Connection::Connected, Some(_)) => Err(LIVE_JOB_FIXED),
            _ => Err(JOB_DISCONNECTED),
        }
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

    /// Whether the configuration can change (a recorded run; a live run keeps its files).
    #[must_use]
    pub fn configurable(&self) -> bool {
        self.info
            .as_ref()
            .is_some_and(|info| info.source == Source::Recorded)
    }

    fn warn(&mut self, at: Ns, text: String) {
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
        match message {
            hello @ ServerMessage::Hello { .. } => self.hello(hello, trail),
            // The stock is folded by `stock::StockView`.
            ServerMessage::StockDelta { .. } => {}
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
            ..
        } = message
        else {
            // invariant: `message` is a `Hello`, the only caller passes one.
            return;
        };
        trail.clear();
        self.hello_serial += 1;
        self.playing = false;
        self.ended = false;
        self.out_of_travel = false;
        self.at = Ns(0);
        self.config_error = None;
        self.change = None;
        self.probe = false;
        self.tool = None;
        self.warnings.clear();
        self.job = job;
        self.jobs.clone_from(&available.jobs);
        self.job_serial += 1;
        self.job_error = None;
        self.save_error = None;
        self.program.clear();
        self.line = 0;
        self.line_seen = false;
        for warning in warnings {
            self.warn(Ns(0), warning.text);
        }
        self.info = Some(Info {
            source,
            machine: machine.name,
            travel: machine.axes.iter().map(|a| (a.min.0, a.max.0)).collect(),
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
                self.ended = false;
                // A seek into a wait repeats its `ToolChange` right after, and into a contact its `Probe`.
                self.change = None;
                self.probe = false;
                // The replay from 0 announces the tool again; before its first change there is none.
                self.tool = None;
                // The `Line` that follows the `Reset` says where the run is.
                self.line = 0;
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
            }
            ServerMessage::Ended { at_ns } => {
                self.at = at_ns;
                self.playing = false;
                self.ended = true;
            }
            // `message` passes only the messages above.
            _ => {}
        }
    }

    /// Folds the spindle, coolant, tool, tool change, warning and error messages into the state.
    fn equipment(&mut self, message: ServerMessage) {
        match message {
            ServerMessage::Spindle { on, ccw, rpm, .. } => self.spindle = (on, ccw, rpm),
            ServerMessage::Coolant { flood, mist, .. } => self.coolant = (flood, mist),
            ServerMessage::Tool { tool, .. } => {
                self.tool = Some(tool.0);
                self.change = None;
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
            ServerMessage::Error {
                code: ErrorCode::Save,
                text,
            } => self.save_error = Some(text),
            ServerMessage::Error { text, .. } => self.error = Some(text),
            // `message` passes only the messages above.
            _ => {}
        }
    }
}
