//! The source of a live run: the job that is edited while the run waits in Setup, the run started from it, and the
//! states between (spec hzak, part B).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use anyhow::Result;
use machsim_core::Program;
use machsim_core::changer::ChangerKind;
use machsim_core::job::{Mount, setup_lines};
use machsim_core::mount::{suggested, with_mount};
use machsim_core::playback::Playback;
use machsim_core::stream::{ClientMessage, ErrorCode, LiveState, ServerMessage};
use machsim_firmware_io::HoldKind;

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

/// What a client that connects sees: the playback of the job and, once a run exists, its events so far.
pub struct Attach {
    pub playback: Playback,
    pub history: Option<Update>,
    /// The mount table the run started with; the holds that are over say how it changed.
    pub start_mounts: Vec<Mount>,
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
    gcode: PathBuf,
    text: String,
    program: Program,
    inner: Mutex<Inner>,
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
        let playback = live_playback(&launch, setup, &program);
        let mut request = request;
        request.saved.clone_from(&setup.saved);
        Ok(LiveSource {
            launch,
            gcode: gcode.to_path_buf(),
            text,
            program,
            inner: Mutex::new(Inner {
                current: Current { request, playback },
                run: None,
                runs: 0,
                run_mounts: Vec::new(),
            }),
        })
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        // A panicked holder leaves a whole value; reading on is better than a second panic.
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Where the run stands: no run is Setup, a run that is over Ended.
    pub fn state(&self) -> LiveState {
        state_of(&self.inner())
    }

    /// What a client that connects now starts with.
    pub fn attach(&self) -> Attach {
        let inner = self.inner();
        let state = state_of(&inner);
        Attach {
            playback: inner.current.playback.clone().with_live_state(state),
            history: inner.run.as_ref().map(|run| run.since(0)),
            start_mounts: inner.run_mounts.clone(),
        }
    }

    /// The events of the run from `from` on; `None` without a run.
    pub fn since(&self, from: usize) -> Option<Update> {
        self.inner().run.as_ref().map(|run| run.since(from))
    }

    /// Why the run failed, if it did.
    pub fn failed(&self) -> Option<String> {
        self.since(usize::MAX).and_then(|update| update.failed)
    }

    /// Starts a run from the job as it is now: the rule file and the setup lines are made from it. Returns the
    /// playback of the new run, with a fresh stock.
    ///
    /// # Errors
    /// [`StartError::Running`] while a run runs, [`StartError::Failed`] when the setup cannot be made.
    pub fn start(&self) -> Result<Playback, StartError> {
        let mut inner = self.inner();
        if matches!(state_of(&inner), LiveState::Running | LiveState::Held) {
            return Err(StartError::Running);
        }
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
        inner.runs += 1;
        let number = inner.runs;
        // The old run is dropped first: its firmware is gone before the new one starts.
        inner.run = None;
        let live = Live::start(&self.launch, &self.gcode, &self.text, plan, number)
            .map_err(|error| StartError::Failed(format!("{error:#}")))?;
        inner.run = Some(live);
        inner.run_mounts.clone_from(&setup.values.mounts);
        Ok(inner
            .current
            .playback
            .clone()
            .with_live_state(LiveState::Running))
    }

    /// Stops the run: the firmware gets a soft reset and is stopped; the events so far stay. `false` when no run runs.
    pub fn stop(&self) -> bool {
        let taken = {
            let mut inner = self.inner();
            if !matches!(state_of(&inner), LiveState::Running | LiveState::Held) {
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
            job: job.clone(),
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
            .map(|run| run.release(release, rules.as_deref()))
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
        if let Some((job, jobs)) = job {
            inner.current.playback.set_job(job, jobs);
            inner
                .current
                .playback
                .set_mounts(setup.values.mounts.clone());
            inner.current.request = request;
        }
        Ok(())
    }

    /// Answers a message that changes the job; `playback` is the client's. A change that restarts the setup also
    /// ends an over run: the stock is fresh and the state is Setup again.
    pub fn change(&self, message: &ClientMessage, playback: &mut Playback) -> Vec<ServerMessage> {
        let mut inner = self.inner();
        let run = Run::Live {
            program: &self.program,
            holds: self.launch.controller == Controller::Grblhal,
        };
        let out = change::change(&mut inner.current, &run, message, playback);
        if matches!(out.first(), Some(ServerMessage::Hello { .. })) {
            inner.run = None;
        }
        out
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
pub fn live_playback(launch: &Launch, setup: &Setup, program: &Program) -> Playback {
    let playback = setup
        .live()
        .with_program(Some(program.clone()))
        .with_live_state(LiveState::Setup);
    if launch.controller == Controller::Grblhal {
        playback.with_live_holds()
    } else {
        playback
    }
}

fn state_of(inner: &Inner) -> LiveState {
    match &inner.run {
        None => LiveState::Setup,
        Some(run) => {
            let update = run.since(usize::MAX);
            if update.ended {
                LiveState::Ended
            } else if update
                .holds
                .last()
                .is_some_and(|hold| hold.release.is_none())
            {
                LiveState::Held
            } else {
                LiveState::Running
            }
        }
    }
}
