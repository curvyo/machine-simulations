//! What the app knows about the run: the last messages folded into one value, and the trail.

use std::collections::VecDeque;
use std::path::PathBuf;

use bevy::math::Vec3;
use bevy::prelude::Resource;
use machsim_core::stream::{Control, ServerMessage, Source, SpeedFactor, ToolInfo};
use machsim_core::{Ns, Rpm};

use crate::net::NetEvent;

/// The trail keeps at most this many points; the oldest are dropped.
pub const TRAIL_CAP: usize = 100_000;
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
}

/// The tool path so far.
#[derive(Resource, Debug)]
pub struct Trail {
    points: VecDeque<Vec3>,
    /// Shown or hidden; the points stay either way.
    pub visible: bool,
}

impl Default for Trail {
    fn default() -> Self {
        Trail {
            points: VecDeque::new(),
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
    }

    /// Forgets every point.
    pub fn clear(&mut self) {
        self.points.clear();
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
    /// The latest `Error` text.
    pub error: Option<String>,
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
        }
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

    #[allow(clippy::cast_possible_truncation)]
    fn message(&mut self, message: ServerMessage, trail: &mut Trail) {
        match message {
            ServerMessage::Hello {
                source,
                machine,
                duration_ns,
                controls,
                tools,
                ..
            } => {
                trail.clear();
                self.hello_serial += 1;
                self.playing = false;
                self.ended = false;
                self.out_of_travel = false;
                self.at = Ns(0);
                self.info = Some(Info {
                    source,
                    machine: machine.name,
                    travel: machine.axes.iter().map(|a| (a.min.0, a.max.0)).collect(),
                    duration: duration_ns,
                    controls,
                    tools,
                });
            }
            ServerMessage::Position { at_ns, x, y, z } => {
                self.at = at_ns;
                // Millimetres fit an f32 far below its resolution needs here.
                self.position = Vec3::new(x.0 as f32, y.0 as f32, z.0 as f32);
                trail.push(self.position);
            }
            ServerMessage::Reset { .. } => {
                trail.clear();
                self.ended = false;
            }
            ServerMessage::Spindle { on, ccw, rpm, .. } => self.spindle = (on, ccw, rpm),
            ServerMessage::Coolant { flood, mist, .. } => self.coolant = (flood, mist),
            ServerMessage::Tool { tool, .. } => self.tool = Some(tool.0),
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
            ServerMessage::Error { text, .. } => self.error = Some(text),
            // The stock is folded by `stock::StockView`.
            ServerMessage::StockDelta { .. }
            | ServerMessage::ToolChange { .. }
            | ServerMessage::Warning { .. } => {}
        }
    }
}
