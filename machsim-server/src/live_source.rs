//! The source of a live run: the job that is edited while the run waits in Setup, the run started from it, and the
//! states between (spec hzak, part B).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use anyhow::Result;
use machsim_core::Program;
use machsim_core::job::setup_lines;
use machsim_core::playback::Playback;
use machsim_core::stream::{ClientMessage, LiveState, ServerMessage};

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

/// What a client that connects sees: the playback of the job and, once a run exists, its events so far.
pub struct Attach {
    pub playback: Playback,
    pub history: Option<Update>,
}

struct Inner {
    current: Current,
    run: Option<Live>,
    /// Runs started so far; the run directory's name.
    runs: u64,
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
        let text = read_program(launch.controller, gcode)?;
        check_firmware(launch.controller, launch.firmware.as_deref())?;
        let program = Program::from_text(&text);
        let playback = setup
            .live()
            .with_program(Some(program.clone()))
            .with_live_state(LiveState::Setup);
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
        if state_of(&inner) == LiveState::Running {
            return Err(StartError::Running);
        }
        let setup = Setup::load(&inner.current.request).map_err(StartError::Failed)?;
        let lines = if self.launch.controller == Controller::Grblhal {
            setup_lines(&setup.values, setup.hello.job.origin_point)
        } else {
            Vec::new()
        };
        let plan = Plan {
            setup: lines,
            probe_rules: setup.rules.clone(),
        };
        inner.runs += 1;
        let number = inner.runs;
        // The old run is dropped first: its firmware is gone before the new one starts.
        inner.run = None;
        let live = Live::start(&self.launch, &self.gcode, &self.text, plan, number)
            .map_err(|error| StartError::Failed(format!("{error:#}")))?;
        inner.run = Some(live);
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
            if state_of(&inner) != LiveState::Running {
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
            program: &self.program,
        };
        let out = change::change(&mut inner.current, &run, message, playback);
        if matches!(out.first(), Some(ServerMessage::Hello { .. })) {
            inner.run = None;
        }
        out
    }
}

fn state_of(inner: &Inner) -> LiveState {
    match &inner.run {
        None => LiveState::Setup,
        Some(run) if run.since(usize::MAX).ended => LiveState::Ended,
        Some(_) => LiveState::Running,
    }
}
