//! Folds the messages of the stream into the state the app shows.

use bevy::math::Vec3;
use machsim_core::stream::{ErrorCode, LiveState, ServerMessage};
use machsim_core::{Ns, SpindleS};

use crate::model::{
    ChangeShown, Connection, HoldShown, Info, RECEIVED_CAP, ReceivedRow, SenderShown, Sim,
    WARNINGS_CAP, WarningShown,
};
use crate::net::NetEvent;
use crate::trail::Trail;

impl Sim {
    /// The tool in the spindle of a live run that waits to start: the job's start tool.
    fn waiting_tool(&self) -> Option<u32> {
        match self.live {
            Some(LiveState::Setup | LiveState::Ended) => self.job.values.start_tool,
            _ => None,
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
