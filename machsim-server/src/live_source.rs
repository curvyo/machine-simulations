//! The source of a live run: the job that is edited while the run waits in Setup, the run started from it, and the
//! states between (spec hzak, part B).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Result;
use machsim_core::Program;
use machsim_core::changer::ChangerKind;
use machsim_core::job::{JobInfo, Mount, setup_lines};
use machsim_core::mount::{suggested, with_mount};
use machsim_core::playback::Playback;
use machsim_core::stream::{
    ClientMessage, ErrorCode, LiveState, SenderInfo, SenderPeer, ServerMessage,
};
use machsim_firmware_io::{HoldKind, Ports};

use crate::args::Controller;
use crate::change::{self, Current, Run};
use crate::live::{Launch, Live, Plan, Release, Update, check_firmware, check_rules, read_program};
use crate::setup::{Request, Setup, rule_text};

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

struct Inner {
    current: Current,
    run: Option<Live>,
    /// Runs started so far; the run directory's name.
    runs: u64,
    /// The mount table the current run started with.
    run_mounts: Vec<Mount>,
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
        check_rules(launch.controller, setup.rules.as_ref())?;
        check_db_machine(launch.controller, setup)?;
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
        check_rules(launch.controller, setup.rules.as_ref())?;
        check_db_machine(launch.controller, setup)?;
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

    /// The sender ports as `main` announces them.
    pub fn ports(&self) -> Option<&Arc<Ports>> {
        self.ports.as_ref()
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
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
        check_db_machine(self.launch.controller, &setup)
            .map_err(|error| StartError::Failed(error.to_string()))?;
        let lines = if self.launch.controller == Controller::Grblhal {
            // The machine is the base: its lines come before every other one, so later lines win.
            let mut lines = setup
                .db
                .as_ref()
                .map_or_else(Vec::new, |db| db.lines.clone());
            lines.extend(setup_lines(&setup.values, setup.hello.job.origin_point));
            lines
        } else {
            Vec::new()
        };
        let plan = Plan {
            setup: lines,
            probe_rules: setup.rules.clone(),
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

    /// `Continue`: the customer lets the hold go, optionally with another tool. A tool the program does not ask for is
    /// mounted (an `M6`: the job gets the mount) or put in by hand (an `M0`: a tool change at the hold); the rule file is
    /// written for it before the firmware gets its `~`.
    ///
    /// # Errors
    /// `not_held` when nothing is held, `bad_message` for a tool the library lacks.
    pub fn continue_run(&self, tool: Option<u32>) -> Result<(), (ErrorCode, String)> {
        if self.is_sender() {
            return Err((
                ErrorCode::Unsupported,
                "cycle start belongs to the sender".to_owned(),
            ));
        }
        self.answer(tool, false).map(drop)
    }

    /// `Mount` (the sender source): the customer says which tool is mounted at the hold; the sender presses cycle start. The
    /// rule file is written at once and nothing reaches the firmware. The job that results from a mount that differs from
    /// the program's is returned for the client, which is told now.
    ///
    /// # Errors
    /// `not_held` when nothing is held, `bad_message` for a tool the library lacks, `unsupported` for a program run.
    pub fn mount(&self, tool: u32) -> Result<Option<JobChange>, (ErrorCode, String)> {
        if !self.is_sender() {
            return Err((
                ErrorCode::Unsupported,
                "this run has no outside sender; use Continue".to_owned(),
            ));
        }
        self.answer(Some(tool), true)
    }

    /// What `Continue` and `Mount` share: the tool the customer names is mounted or put in by hand, the rule file follows,
    /// and the hold's answer is given to the run (a program run goes on at once; the sender source keeps it for the
    /// sender's cycle start).
    fn answer(
        &self,
        tool: Option<u32>,
        sender: bool,
    ) -> Result<Option<JobChange>, (ErrorCode, String)> {
        let mut inner = self.inner();
        let Some(info) = inner.run.as_ref().and_then(Live::pending) else {
            return Err((ErrorCode::NotHeld, "nothing is held".to_owned()));
        };
        if let Some(tool) = tool {
            inner
                .current
                .playback
                .check_tool(tool)
                .map_err(|error| (ErrorCode::BadMessage, error.to_string()))?;
        }
        // The tool in the spindle is what the timeline of the run makes of its events, not the number the program asked for.
        let spindle = inner.run.as_ref().and_then(|run| {
            let mut base = inner.current.playback.clone();
            base.set_mounts(inner.run_mounts.clone());
            run.spindle(&base)
        });
        let mut request = inner.current.request.clone();
        let values = inner.current.playback.job().values.clone();
        let mut hand = None;
        let mut changed_job = false;
        if let Some(tool) = tool {
            match (info.kind, info.tool) {
                (HoldKind::ToolChange, Some(program))
                    if tool != suggested(&values.mounts, program) =>
                {
                    request.job = Some(with_mount(&values, program, tool));
                    changed_job = true;
                }
                (HoldKind::ProgramPause, _) if spindle.map(|number| number.0) != Some(tool) => {
                    hand = Some(tool);
                }
                _ => {}
            }
        }
        let setup = Setup::load(&request).map_err(|text| (ErrorCode::Job, text))?;
        let job =
            changed_job.then(|| (setup.hello.job.clone(), setup.hello.available.jobs.clone()));
        let release = Release {
            mounts: setup.values.mounts.clone(),
            // The sender source tells the client of a changed job at once, not when the sender ends the hold.
            job: job.clone().filter(|_| !sender),
            hand,
        };
        // The firmware's tool number carries the thresholds of the tool that is in the spindle after this answer, at every
        // release, not only the one that put it in.
        let in_spindle = hand.or(spindle.map(|number| number.0));
        let also = inner
            .run
            .as_ref()
            .and_then(Live::firmware_tool)
            .zip(in_spindle);
        let rules = setup
            .contact
            .as_ref()
            .map(|model| rule_text(model, &setup.values.mounts, also));
        let released = inner
            .run
            .as_ref()
            .map(|run| {
                if sender {
                    run.decide(release, rules.as_deref())
                } else {
                    run.release(release, rules.as_deref())
                }
            })
            .transpose()
            .map_err(|error| {
                (
                    ErrorCode::Failed,
                    format!("cannot write the probe rules for the mounted tool: {error}"),
                )
            })?;
        if released != Some(true) {
            return Err((ErrorCode::NotHeld, "nothing is held".to_owned()));
        }
        if let Some((job, jobs)) = &job {
            inner.current.playback.set_job(job.clone(), jobs.clone());
            inner
                .current
                .playback
                .set_mounts(setup.values.mounts.clone());
            inner.current.request = request;
        }
        Ok(job)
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
        let mut out = change::change(&mut inner.current, &run, message, playback);
        if matches!(out.first(), Some(ServerMessage::Hello { .. })) {
            if self.is_sender() {
                // The setup changed while the controller waits for a sender: power cycle with the new setup lines.
                if let Err(text) = self.power_on(&mut inner) {
                    out.push(ServerMessage::Error {
                        code: ErrorCode::Config,
                        text,
                    });
                }
            } else {
                inner.run = None;
            }
        }
        out
    }
}

/// How long the firmware of the sender source may take to start and answer its setup lines.
const SENDER_READY: std::time::Duration = std::time::Duration::from_secs(40);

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

/// A machine of the database runs on the grblHAL simulator only (spec 95sn).
///
/// # Errors
/// The machine is from the database and the controller is not grblHAL.
pub fn check_db_machine(controller: Controller, setup: &Setup) -> Result<()> {
    if let Some(db) = &setup.db
        && controller != Controller::Grblhal
    {
        anyhow::bail!(
            "{} runs on grblhal (controller {}), not {}",
            db.name,
            db.controller.name(),
            controller.name()
        );
    }
    Ok(())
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
