//! The customer's answer at a hold of a live run (spec hzak part C, spec 2vw2 part A).

use machsim_core::mount::{suggested, with_mount};
use machsim_core::stream::ErrorCode;
use machsim_firmware_io::HoldKind;

use crate::live::Live;
use crate::live::Release;
use crate::live_source::{JobChange, LiveSource};
use crate::setup::{Setup, rule_text};

impl LiveSource {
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
}
