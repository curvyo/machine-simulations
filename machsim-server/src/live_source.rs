//! The source of a live run: the job that is edited while the run waits in Setup, the run started from it, and the
//! states between (spec hzak, part B).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Result;
use machsim_core::Program;
use machsim_core::changer::ChangerKind;
use machsim_core::job::{JobInfo, Mount, setup_lines};
use machsim_core::playback::Playback;
use machsim_core::stream::{
    ClientMessage, ErrorCode, LiveState, SenderInfo, SenderPeer, ServerMessage,
};
use machsim_firmware_io::{Ports, network_warning};

use crate::args::Controller;
use crate::change::{self, Current, Run};
use crate::live::{Launch, Live, Plan, Update, check_firmware, check_rules, read_program};
use crate::setup::{Request, Setup};

/// Why `Start` did not start a run.
pub enum StartError {
    /// A run is running.
    Running,
    /// The run could not be set up; the text says why.
    Failed(String),
}

/// A job that a mount changed, and the names in `jobs/`.
pub type JobChange = (JobInfo, Vec<String>);

/// What a client that connects sees: the playback of the job and, once a run exists, its events so far.
pub struct Attach {
    pub playback: Playback,
    pub history: Option<Update>,
    /// The mount table the run started with; the holds that are over say how it changed.
    pub start_mounts: Vec<Mount>,
    /// The sender source: the lines so far and the index after them.
    pub sender: Option<crate::live_sender::SenderUpdate>,
}

pub(crate) struct Inner {
    pub(crate) current: Current,
    pub(crate) run: Option<Live>,
    /// Runs started so far; the run directory's name.
    pub(crate) runs: u64,
    /// The mount table the current run started with.
    pub(crate) run_mounts: Vec<Mount>,
}

/// A live run that is configured, started, stopped and started again without a restart of the server.
pub struct LiveSource {
    launch: Launch,
    /// What the server sends: the program of a program run; `None` for the sender source.
    program: Option<ProgramText>,
    /// The sender ports of the sender source.
    ports: Option<Arc<Ports>>,
    inner: Mutex<Inner>,
}

/// The G-code file of a program run and what was read from it.
struct ProgramText {
    gcode: PathBuf,
    text: String,
    program: Program,
}

impl LiveSource {
    /// A source in Setup with the job `setup` was made from.
    ///
    /// # Errors
    /// The G-code file cannot be read or has a line the firmware cannot take, or the machine's rules do not fit the
    /// controller.
    pub fn new(
        launch: Launch,
        gcode: &Path,
        request: Request,
        setup: &Setup,
    ) -> Result<LiveSource> {
        check_rules(
            launch.controller,
            setup.rules.as_ref(),
            setup.machine.first_stall_key(),
        )?;
        let text = read_program(launch.controller, gcode)?;
        check_firmware(launch.controller, launch.firmware.as_deref())?;
        let program = Program::from_text(&text);
        let playback = live_playback(&launch, setup, Some(&program));
        let mut request = request;
        request.saved.clone_from(&setup.saved);
        Ok(LiveSource {
            launch,
            program: Some(ProgramText {
                gcode: gcode.to_path_buf(),
                text,
                program,
            }),
            ports: None,
            inner: Mutex::new(Inner {
                current: Current { request, playback },
                run: None,
                runs: 0,
                run_mounts: Vec::new(),
            }),
        })
    }

    /// A source for an outside sender: the controller is on at once, with `ports` pointed at it (spec 2vw2).
    ///
    /// # Errors
    /// The machine's rules do not fit the controller, the firmware is missing, or the setup cannot be made.
    pub fn new_sender(
        launch: Launch,
        request: Request,
        setup: &Setup,
        ports: Arc<Ports>,
    ) -> Result<LiveSource> {
        check_rules(
            launch.controller,
            setup.rules.as_ref(),
            setup.machine.first_stall_key(),
        )?;
        check_firmware(launch.controller, launch.firmware.as_deref())?;
        let playback = live_playback(&launch, setup, None);
        let mut request = request;
        request.saved.clone_from(&setup.saved);
        let source = LiveSource {
            launch,
            program: None,
            ports: Some(ports),
            inner: Mutex::new(Inner {
                current: Current { request, playback },
                run: None,
                runs: 0,
                run_mounts: Vec::new(),
            }),
        };
        {
            let mut inner = source.inner();
            source
                .power_on(&mut inner)
                .map_err(|error| anyhow::anyhow!("{error}"))?;
        }
        Ok(source)
    }

    /// The request the source runs with now.
    pub fn request(&self) -> Request {
        self.inner().current.request.clone()
    }

    /// Whether this is the sender source.
    pub fn is_sender(&self) -> bool {
        self.ports.is_some()
    }

    /// Where a sender connects, and whether one does.
    fn sender_info(&self, connected: Option<SenderPeer>) -> Option<SenderInfo> {
        let ports = self.ports.as_ref()?;
        Some(SenderInfo {
            tcp: ports.tcp().map(|address| address.to_string()),
            pty: ports.pty().map(|path| path.display().to_string()),
            network: ports.network(),
            connected,
        })
    }

    /// Powers a sender source on `ports`: the network warning, the controller on with the setup of `request` (senders that
    /// connect meanwhile wait for it) and the `tcp` / `pty` lines announced once it answers. The one start of the flags
    /// and of `Open`; a start that fails leaves a firmware the ports point at attached.
    ///
    /// # Errors
    /// The source cannot be made or powered on, or the announcement cannot be written.
    pub fn start_sender(
        launch: Launch,
        ports: &Arc<Ports>,
        request: Request,
        setup: &Setup,
    ) -> Result<LiveSource> {
        if ports.network()
            && let Some(address) = ports.tcp()
        {
            eprintln!("machsim-server: {}", network_warning(&address.to_string()));
        }
        ports.starting();
        let live = LiveSource::new_sender(launch, request, setup, Arc::clone(ports))
            .inspect_err(|_| ports.abandon_start())?;
        ports.announce(&mut std::io::stdout())?;
        Ok(live)
    }

    /// The sender ports as `main` announces them.
    pub fn ports(&self) -> Option<&Arc<Ports>> {
        self.ports.as_ref()
    }

    pub(crate) fn inner(&self) -> MutexGuard<'_, Inner> {
        // A panicked holder leaves a whole value; reading on is better than a second panic.
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Where the run stands: no run is Setup, a run that is over Ended.
    pub fn state(&self) -> LiveState {
        state_of(&self.inner(), self.is_sender())
    }

    /// The playback a client follows, in `state`, with the sender ports when the source is a sender.
    fn playback_in(
        &self,
        inner: &Inner,
        state: LiveState,
        connected: Option<SenderPeer>,
    ) -> Playback {
        inner
            .current
            .playback
            .clone()
            .with_live_state(state)
            .with_sender(self.sender_info(connected))
    }

    /// What a client that connects now starts with.
    pub fn attach(&self) -> Attach {
        let inner = self.inner();
        let state = state_of(&inner, self.is_sender());
        let sender = inner
            .run
            .as_ref()
            .filter(|_| self.is_sender())
            .map(Live::sender_history);
        let connected = sender.as_ref().and_then(|update| update.connected.clone());
        Attach {
            playback: self.playback_in(&inner, state, connected),
            history: inner.run.as_ref().map(|run| run.since(0)),
            start_mounts: inner.run_mounts.clone(),
            sender,
        }
    }

    /// The events of the run from `from` on and what the sender did from the message `sender_from` on; `None` without a run.
    pub fn since(&self, from: usize, sender_from: usize) -> Option<Update> {
        self.inner()
            .run
            .as_ref()
            .map(|run| run.since_sender(from, sender_from))
    }

    /// Why the run failed, if it did.
    pub fn failed(&self) -> Option<String> {
        self.since(usize::MAX, usize::MAX)
            .and_then(|update| update.failed)
    }

    /// Powers the controller off for good, whatever else still holds the source: a session that is closing its
    /// connection to a client that does not read must not keep the firmware alive when the server ends.
    pub fn shutdown(&self) {
        // The firmware's own power off disconnects its senders; ports an `Open` took over stay with the new run.
        let run = self.inner().run.take();
        drop(run);
    }

    /// Starts a run from the job as it is now: the rule file and the setup lines are made from it. Returns the
    /// playback of the new run, with a fresh stock.
    ///
    /// # Errors
    /// [`StartError::Running`] while a run runs, [`StartError::Failed`] when the setup cannot be made.
    pub fn start(&self) -> Result<Playback, StartError> {
        let mut inner = self.inner();
        if self.is_sender() {
            // The sender source is on from the start; `Start` brings it back after a `Stop`.
            if state_of(&inner, true) != LiveState::Ended {
                return Err(StartError::Running);
            }
            self.power_on(&mut inner).map_err(StartError::Failed)?;
            return Ok(self.playback_in(&inner, LiveState::Setup, None));
        }
        if matches!(
            state_of(&inner, false),
            LiveState::Running | LiveState::Held
        ) {
            return Err(StartError::Running);
        }
        let (setup, plan) = self.plan_of(&inner)?;
        if matches!(plan.tool_mode, 1 | 2) {
            return Err(StartError::Failed(format!(
                "`$341={}` waits for a `$TPW` probe cycle that a program does not send: use a sender over TCP",
                plan.tool_mode
            )));
        }
        let Some(source) = &self.program else {
            return Err(StartError::Failed("this run has no program".to_owned()));
        };
        inner.runs += 1;
        let number = inner.runs;
        // The old run is dropped first: its firmware is gone before the new one starts.
        inner.run = None;
        let live = Live::start(&self.launch, &source.gcode, &source.text, plan, number)
            .map_err(|error| StartError::Failed(format!("{error:#}")))?;
        inner.run = Some(live);
        inner.run_mounts.clone_from(&setup.values.mounts);
        Ok(inner
            .current
            .playback
            .clone()
            .with_live_state(LiveState::Running))
    }

    /// The setup the current request makes and the plan of a run made from it: the rule file and the setup lines.
    fn plan_of(&self, inner: &Inner) -> Result<(Setup, Plan), StartError> {
        let setup = Setup::load(&inner.current.request).map_err(StartError::Failed)?;
        let lines = if self.launch.controller == Controller::Grblhal {
            // The machine is the base: its lines come before every other one, so later lines win.
            let mut lines = setup
                .db
                .as_ref()
                .map_or_else(Vec::new, |db| db.lines.clone());
            if setup.db.is_none() {
                // A machine without home switches cannot home: the firmware's own setting says so (Frage 8jfp).
                lines.extend(machsim_core::catalog::homing_off_line(&setup.machine));
                if let Some(laser) = setup.machine.laser() {
                    lines.extend(laser.setup_lines());
                }
            }
            let mut job = setup_lines(&setup.values, setup.hello.job.origin_point);
            // `$341=0` first, then the scenario's settings, then the job's start lines. A macro changer gets no `$341` at all:
            // the firmware answers it with `error:53` (spec zr2q part B).
            let start = job.split_off(1);
            if setup.macros.is_none() {
                lines.extend(job);
            }
            lines.extend(inner.current.request.setup.iter().cloned());
            lines.extend(start);
            lines
        } else {
            Vec::new()
        };
        let mut lines = lines;
        let tool_mode = touch_off_line(self.launch.controller, &setup, &mut lines)?;
        let plan = Plan {
            tool_mode,
            setup: lines,
            probe_rules: setup.rules.clone(),
            macros: setup.macros.clone(),
            stall_key: setup.machine.first_stall_key(),
            tool_changes: setup.values.confirm && setup.changer.kind() == ChangerKind::Manual,
            db: setup
                .db
                .as_ref()
                .filter(|_| self.launch.controller == Controller::Grblhal)
                .map(|db| (db.name.clone(), db.lines.len())),
        };
        Ok((setup, plan))
    }

    /// Powers the controller of the sender source on with the setup of the current request and a fresh stock; the old
    /// firmware is gone first.
    fn power_on(&self, inner: &mut Inner) -> Result<(), String> {
        let Some(ports) = &self.ports else {
            return Err("this run has no sender ports".to_owned());
        };
        let (setup, plan) = self.plan_of(inner).map_err(|error| match error {
            StartError::Failed(text) => text,
            StartError::Running => "the controller is on".to_owned(),
        })?;
        inner.runs += 1;
        let number = inner.runs;
        inner.run = None;
        let live = Live::start_sender(
            &self.launch,
            plan,
            Arc::clone(ports),
            setup.values.mounts.clone(),
            number,
        )
        .map_err(|error| format!("{error:#}"))?;
        // A sender that connects right after `Start` or a job change must find the controller on.
        wait_until_ready(&live, SENDER_READY)?;
        inner.run = Some(live);
        inner.run_mounts.clone_from(&setup.values.mounts);
        Ok(())
    }

    /// Stops the run: the firmware gets a soft reset and is stopped; the events so far stay. `false` when no run runs (for
    /// the sender source: when the controller is off already).
    pub fn stop(&self) -> bool {
        let sender = self.is_sender();
        let taken = {
            let mut inner = self.inner();
            let state = state_of(&inner, sender);
            let on = if sender {
                state != LiveState::Ended
            } else {
                matches!(state, LiveState::Running | LiveState::Held)
            };
            if !on {
                return false;
            }
            inner.run.take()
        };
        let Some(mut run) = taken else {
            return false;
        };
        run.stop();
        self.inner().run = Some(run);
        true
    }

    /// Answers a message that changes the job; `playback` is the client's. A change that restarts the setup also
    /// ends an over run: the stock is fresh and the state is Setup again.
    pub fn change(&self, message: &ClientMessage, playback: &mut Playback) -> Vec<ServerMessage> {
        let mut inner = self.inner();
        let run = Run::Live {
            program: self.program.as_ref().map(|source| &source.program),
            holds: self.launch.controller == Controller::Grblhal,
            sender: self.sender_info(None),
        };
        let before = (inner.current.clone(), playback.clone());
        let mut out = change::change(&mut inner.current, &run, message, playback);
        if matches!(out.first(), Some(ServerMessage::Hello { .. })) {
            // A machine with a tool setter, a touch plate or limit switches needs grblHAL: the controller of this run is not
            // changed by a `Configure`, so the refusal is made now and not at `Start` (spec s9ke part C).
            if let Err(text) = self.rules_allow(&inner.current.request) {
                (inner.current, *playback) = before;
                return vec![ServerMessage::Error {
                    code: ErrorCode::Config,
                    text,
                }];
            }
            if self.is_sender() {
                // The setup changed while the controller waits for a sender: power cycle with the new setup lines.
                if let Err(text) = self.power_on(&mut inner) {
                    out = self.undo_change(&mut inner, before, playback, text);
                }
            } else {
                inner.run = None;
            }
        }
        out
    }

    /// Whether the controller of this run can take the setup `request` loads (the inputs of a machine with a tool setter, a
    /// touch plate or limit switches need grblHAL).
    fn rules_allow(&self, request: &crate::setup::Request) -> Result<(), String> {
        let setup = Setup::load(request)?;
        check_rules(
            self.launch.controller,
            setup.rules.as_ref(),
            setup.machine.first_stall_key(),
        )
        .map_err(|error| error.to_string())
    }

    /// The new setup's power cycle failed (the firmware rejected a line): the old setup is back, the controller runs with it
    /// again and the client starts over with the old job, followed by the error. Were the old setup refused as well, the
    /// controller stays off and only the errors are sent (`Start` tries again).
    fn undo_change(
        &self,
        inner: &mut Inner,
        (current, old): (Current, Playback),
        playback: &mut Playback,
        text: String,
    ) -> Vec<ServerMessage> {
        inner.current = current;
        *playback = old;
        let error = |text| ServerMessage::Error {
            code: ErrorCode::Config,
            text,
        };
        if let Err(again) = self.power_on(inner) {
            return vec![error(text), error(again)];
        }
        let mut out = vec![playback.hello()];
        out.extend(playback.program_messages());
        out.extend(playback.setup_messages());
        out.push(error(text));
        out
    }
}

/// How long the firmware of the sender source may take to start and answer its setup lines.
const SENDER_READY: std::time::Duration = std::time::Duration::from_secs(40);

/// Spec zr2q: the core's tool change of `$341` 2 and 3 goes to G59.3, the setter's position; the line is added after the setup
/// lines. Returns the `$341` in force (0 for another controller).
fn touch_off_line(
    controller: Controller,
    setup: &Setup,
    lines: &mut Vec<String>,
) -> Result<u8, StartError> {
    if controller == Controller::Grblhal {
        let found = machsim_core::tool_change::mode_of(lines.iter().map(String::as_str))
            .map(|(mode, _)| mode);
        if let Some(macro_lines) = macro_lines_of(setup, found)
            .map_err(|refusal| StartError::Failed(refusal.to_string()))?
        {
            lines.extend(macro_lines);
            return Ok(0);
        }
        let mode = found.unwrap_or(0);
        lines.extend(
            machsim_core::tool_change::setup_line(setup.file_config.as_ref(), mode)
                .map_err(|refusal| StartError::Failed(refusal.to_string()))?,
        );
        Ok(mode)
    } else {
        Ok(0)
    }
}

/// The parameter lines of the setup's macro changer, from the magazine in force (`setup.changer`: the remembered slots and the
/// customer's edits over the machine file's), so the firmware goes where the scene and the stream say a tool is.
pub(crate) fn macro_lines_of(
    setup: &Setup,
    found: Option<u8>,
) -> Result<Option<Vec<String>>, machsim_core::tool_change::Refusal> {
    let config = setup.file_config.as_ref().map(|config| {
        let mut config = config.clone();
        config.changer = setup.changer.clone();
        config
    });
    machsim_core::tool_change::macro_setup(config.as_ref(), found)
}

/// Waits until the firmware of `live` runs (its setup lines answered) or its start failed.
fn wait_until_ready(live: &Live, timeout: std::time::Duration) -> Result<(), String> {
    let end = std::time::Instant::now() + timeout;
    loop {
        if let Some(text) = live.since(usize::MAX).failed {
            return Err(text);
        }
        if live.ready() {
            return Ok(());
        }
        if std::time::Instant::now() >= end {
            return Err(format!(
                "the firmware did not start within {} s",
                timeout.as_secs()
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// The playback of a live run in Setup; a grblHAL run stops at `M0` and `M6` and takes `Continue`.
pub fn live_playback(launch: &Launch, setup: &Setup, program: Option<&Program>) -> Playback {
    let playback = setup
        .live()
        .with_program(program.cloned())
        .with_live_state(LiveState::Setup);
    if launch.controller == Controller::Grblhal {
        playback.with_live_holds()
    } else {
        playback
    }
}

fn state_of(inner: &Inner, sender: bool) -> LiveState {
    let Some(run) = &inner.run else {
        // The sender source is on from the start; a moment without a run is a controller that is going off or on.
        return if sender {
            LiveState::Ended
        } else {
            LiveState::Setup
        };
    };
    let update = run.since(usize::MAX);
    if update.ended {
        LiveState::Ended
    } else if update
        .holds
        .last()
        .is_some_and(|hold| hold.release.is_none())
    {
        LiveState::Held
    } else if sender && !update.sender.wrote {
        // On, and no sender has written since power-on.
        LiveState::Setup
    } else {
        LiveState::Running
    }
}
