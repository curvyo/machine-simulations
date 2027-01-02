//! The live source: a firmware simulator run by `machsim-firmware-io`, a sender for the program,
//! and the growing event file as a list of events the clients read.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result, bail};
use machsim_core::playback::Playback;
use machsim_core::{FirmwareEvent, ToolNumber};
use machsim_firmware_io::{
    HoldGate, HoldInfo, Ports, locate, locate_fluidnc, locate_g2core, locate_linuxcnc, number_lines,
};

use crate::args::Controller;
pub use crate::live_hold::{HoldRecord, Release, steps_of};
use crate::live_sender::{SenderLog, SenderUpdate};

/// What the firmware has produced so far.
#[derive(Default)]
pub(crate) struct Log {
    pub(crate) events: Vec<FirmwareEvent>,
    pub(crate) ended: bool,
    pub(crate) failed: Option<String>,
    /// The holds of the run so far (spec hzak, part C).
    pub(crate) holds: Vec<HoldRecord>,
    /// The tool number the firmware itself has (its last `T` event, not the ones the server made up).
    pub(crate) firmware_tool: Option<u32>,
    /// Where the firmware's probe rule file is, once it runs.
    pub(crate) rules: Option<PathBuf>,
    /// What the sender source adds (spec 2vw2); empty for a program run.
    pub(crate) sender: SenderLog,
}

/// New events and the end of the run, as one clients sees them.
pub struct Update {
    pub events: Vec<FirmwareEvent>,
    pub ended: bool,
    pub failed: Option<String>,
    pub holds: Vec<HoldRecord>,
    /// What the sender did from the index asked for on (the sender source only).
    pub sender: SenderUpdate,
}

/// How the firmware of every run is chosen.
#[derive(Clone, Debug)]
pub struct Launch {
    pub controller: Controller,
    pub firmware: Option<PathBuf>,
    pub speed: f64,
}

/// What one run is started with, made from the job at the moment of `Start`.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// Lines sent to the firmware before the program (grblHAL only).
    pub setup: Vec<String>,
    /// The probe rule file text.
    pub probe_rules: Option<String>,
    /// A manual tool change waits for the customer (the job's `confirm` on a manual changer); an `M0` always does.
    pub tool_changes: bool,
    /// The database machine whose lines open `setup`: its `db:<id>` name and how many lines are its own.
    pub db: Option<(String, usize)>,
    /// The `$341` the setup selects (0 when no line sets it), spec zr2q: the built-in sender sends 0xA3 before `~` for 3.
    pub tool_mode: u8,
    /// The folder of a macro changer (spec zr2q part B), copied into the run's directory.
    pub macros: Option<std::path::PathBuf>,
    /// The first key of the machine that asks for lost steps (spec ds2m); only grblHAL takes it.
    pub stall_key: Option<&'static str>,
}

impl Plan {
    /// A firmware rejection of one of the database machine's own lines, worded as `machsim-ctl run` words it (spec 95sn);
    /// any other error stays as it is.
    fn named_rejection(&self, error: &anyhow::Error) -> String {
        if let Some(machsim_firmware_io::Error::SetupRejected { line, reply }) =
            error.downcast_ref()
            && let Some((name, own)) = &self.db
            && let Some((db_lines, job_lines)) = self.setup.split_at_checked(*own)
            && db_lines.contains(line)
            && !job_lines.contains(line)
        {
            return format!("{name}: the firmware rejected `{line}`: {reply}");
        }
        format!("{error:#}")
    }
}

/// Why a controller cannot take the inputs file of a machine with a tool setter, a touch plate or limit switches.
///
/// # Errors
/// The controller is not grblHAL and there are rules.
pub fn check_rules(
    controller: Controller,
    probe_rules: Option<&String>,
    stall_key: Option<&str>,
) -> Result<()> {
    if controller != Controller::Grblhal && probe_rules.is_some() {
        bail!(
            "a machine with a tool setter, a touch plate or limit switches needs --controller grblhal, not {}",
            controller.name()
        );
    }
    if controller != Controller::Grblhal
        && let Some(key) = stall_key
    {
        bail!(
            "the machine key `{key}` (lost steps) needs --controller grblhal, not {}",
            controller.name()
        );
    }
    Ok(())
}

/// The firmware program of the controller must exist: a missing build is told at the start of the server, not at `Start`.
///
/// # Errors
/// The program or script is missing; the message names the build script.
pub fn check_firmware(controller: Controller, firmware: Option<&Path>) -> Result<()> {
    match controller {
        Controller::Grblhal => locate(firmware).map(drop),
        Controller::Fluidnc => locate_fluidnc(firmware).map(drop),
        Controller::G2core => locate_g2core(firmware).map(drop),
        Controller::Linuxcnc => locate_linuxcnc(firmware).map(drop),
    }
    .map_err(anyhow::Error::from)
}

/// The program text of a G-code file, checked: the firmware must be able to take every line.
///
/// # Errors
/// The file cannot be read, or a line is too long or has a bare carriage return.
pub fn read_program(controller: Controller, gcode: &Path) -> Result<String> {
    let program = std::fs::read_to_string(gcode)
        .with_context(|| format!("cannot read the G-code file {}", gcode.display()))?;
    if controller != Controller::Linuxcnc {
        // A line the firmware cannot take is refused before anything starts, naming the line.
        number_lines(&program)?;
    }
    Ok(program)
}

/// A running live run; dropping it stops the firmware.
pub struct Live {
    log: Arc<Mutex<Log>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    workdir: PathBuf,
    gate: Arc<HoldGate>,
    /// The sender source: nothing is sent by the server and the holds are the sender's.
    sender: bool,
}

impl Live {
    /// Starts the simulator and the thread that sends the program and follows the event file. `number` makes the run
    /// directory new: a second run must not inherit the first one's offsets (grblHAL keeps them in its settings file).
    pub fn start(
        launch: &Launch,
        gcode: &Path,
        program: &str,
        plan: Plan,
        number: u64,
    ) -> Result<Live> {
        check_rules(launch.controller, plan.probe_rules.as_ref(), plan.stall_key)?;
        let controller = launch.controller;
        let workdir = claim_workdir(number)?;
        let events = workdir.join("events.txt");
        let (firmware, speed) = (launch.firmware.clone(), launch.speed);
        let (gcode, program) = (gcode.to_path_buf(), program.to_owned());
        let stop = Arc::new(AtomicBool::new(false));
        let log = Arc::new(Mutex::new(Log::default()));
        let rejection_plan = plan.clone();
        let gate = Arc::new(HoldGate::new(plan.tool_changes));
        // The firmware starts on its own thread: a failure to start is an `Error` for the clients, like an early exit.
        let worker = {
            let (log, stop, gate) = (Arc::clone(&log), Arc::clone(&stop), Arc::clone(&gate));
            thread::spawn(move || {
                let outcome = match controller {
                    Controller::Grblhal | Controller::Fluidnc => {
                        crate::live_program::start_and_work(
                            (controller, firmware.as_deref()),
                            speed,
                            plan,
                            &program,
                            &events,
                            (&log, &stop, &gate),
                        )
                    }
                    Controller::Linuxcnc => crate::live_program::start_and_work_linuxcnc(
                        firmware.as_deref(),
                        &gcode,
                        &events,
                        &log,
                        &stop,
                    ),
                    Controller::G2core => crate::live_program::start_and_work_g2core(
                        firmware.as_deref(),
                        &program,
                        &events,
                        &log,
                        &stop,
                    ),
                };
                if let Err(error) = outcome {
                    lock(&log)
                        .failed
                        .get_or_insert(rejection_plan.named_rejection(&error));
                }
            })
        };
        Ok(Live {
            log,
            stop,
            worker: Some(worker),
            workdir,
            gate,
            sender: false,
        })
    }

    /// Powers the controller on for an outside sender: the firmware starts on a thread of its own, gets the setup lines,
    /// and `ports` are pointed at it (spec 2vw2). `mounts` is the job's mount table.
    ///
    /// # Errors
    /// The controller cannot take the rule file of the machine, or the working directory cannot be made.
    pub fn start_sender(
        launch: &Launch,
        plan: Plan,
        ports: Arc<Ports>,
        mounts: Vec<machsim_core::job::Mount>,
        number: u64,
    ) -> Result<Live> {
        check_rules(launch.controller, plan.probe_rules.as_ref(), plan.stall_key)?;
        let controller = launch.controller;
        let workdir = claim_workdir(number)?;
        let events = workdir.join("events.txt");
        let (firmware, speed) = (launch.firmware.clone(), launch.speed);
        let stop = Arc::new(AtomicBool::new(false));
        let log = Arc::new(Mutex::new(Log::default()));
        lock(&log).sender.mounts = mounts;
        let rejection_plan = plan.clone();
        // A sender that connects while the firmware starts waits for it; the worker lets it in, or tells it off.
        ports.starting();
        let worker = {
            let (log, stop) = (Arc::clone(&log), Arc::clone(&stop));
            thread::spawn(move || {
                let outcome = crate::live_sender::start_and_work(
                    (controller, firmware.as_deref()),
                    speed,
                    plan,
                    &ports,
                    &events,
                    (&log, &stop),
                );
                if let Err(error) = outcome {
                    lock(&log)
                        .failed
                        .get_or_insert(rejection_plan.named_rejection(&error));
                }
            })
        };
        Ok(Live {
            log,
            stop,
            worker: Some(worker),
            workdir,
            gate: Arc::new(HoldGate::new(false)),
            sender: true,
        })
    }

    /// The events from index `from` on, whether the run is over, and why it failed if it did.
    pub fn since(&self, from: usize) -> Update {
        self.since_sender(from, usize::MAX)
    }

    /// [`Live::since`] with what the sender did from the message `sender_from` on, read under the same lock, so that a
    /// line and the hold it caused are never seen in the wrong order.
    pub fn since_sender(&self, from: usize, sender_from: usize) -> Update {
        let log = lock(&self.log);
        Update {
            events: log.events.get(from..).unwrap_or_default().to_vec(),
            ended: log.ended,
            failed: log.failed.clone(),
            holds: log.holds.clone(),
            sender: log.sender.since(sender_from),
        }
    }

    /// What a client that joins the sender source gets: the last lines and the index after them.
    pub fn sender_history(&self) -> SenderUpdate {
        lock(&self.log).sender.history()
    }

    /// Whether the firmware runs and has answered its setup lines (the sender source).
    pub fn ready(&self) -> bool {
        lock(&self.log).sender.ready
    }

    /// What the sender waits at (a program run), or what the firmware holds at (the sender source).
    pub fn pending(&self) -> Option<HoldInfo> {
        if self.sender {
            return lock(&self.log)
                .holds
                .last()
                .filter(|record| record.release.is_none())
                .map(|record| record.info);
        }
        self.gate.pending()
    }

    /// The customer's `Mount` at the hold that is open: the rule file is replaced at once, the answer is kept for when the
    /// sender ends the hold, and the mount table it makes is what later holds keep. `Ok(false)` when nothing is held.
    ///
    /// # Errors
    /// The rule file cannot be written; nothing is decided then.
    pub fn decide(&self, release: Release, rules: Option<&str>) -> std::io::Result<bool> {
        let mut log = lock(&self.log);
        if log
            .holds
            .last()
            .is_none_or(|record| record.release.is_some())
        {
            return Ok(false);
        }
        if let (Some(text), Some(path)) = (rules, log.rules.clone()) {
            let temporary = path.with_extension("rules.new");
            std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, &path))?;
        }
        log.sender.mounts.clone_from(&release.mounts);
        log.sender.decided = Some(release);
        Ok(true)
    }

    /// The tool in the spindle (mounts applied): what `base`, the playback the run started with, makes of the events so
    /// far and the customer's decisions at the holds.
    pub fn spindle(&self, base: &Playback) -> Option<ToolNumber> {
        let log = lock(&self.log);
        base.tool_after(&log.events, &steps_of(&log.holds))
    }

    /// The tool number the firmware has.
    pub fn firmware_tool(&self) -> Option<u32> {
        lock(&self.log).firmware_tool
    }

    /// Lets the sender go on after the customer's answer: the rule file is replaced first when `rules` is given, and the
    /// hold's record is closed with `release`. `Ok(false)` when nothing that is recorded is held.
    ///
    /// # Errors
    /// The rule file cannot be written; the hold stays then.
    pub fn release(&self, release: Release, rules: Option<&str>) -> std::io::Result<bool> {
        let Some(pending) = self.gate.pending() else {
            return Ok(false);
        };
        {
            let mut log = lock(&self.log);
            // The worker records a hold within a poll; an answer before that is for no hold the customer has seen, and it
            // must not close the one before.
            if !log
                .holds
                .last()
                .is_some_and(|record| record.release.is_none() && record.info == pending)
            {
                return Ok(false);
            }
            if let (Some(text), Some(path)) = (rules, log.rules.clone()) {
                let temporary = path.with_extension("rules.new");
                std::fs::write(&temporary, text)
                    .and_then(|()| std::fs::rename(&temporary, &path))?;
            }
            if let Some(record) = log.holds.last_mut() {
                record.release = Some(release);
            }
        }
        Ok(self.gate.release())
    }

    /// Soft-resets and stops the firmware and waits until it is gone; the events so far stay readable.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            drop(worker.join());
            lock(&self.log).ended = true;
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop();
        drop(std::fs::remove_dir_all(&self.workdir));
        release_workdir(&self.workdir);
    }
}

/// The working directories of the runs of this process that are alive: an `Open` on a sender address builds the new
/// run while the old one still runs, and both are "run 1" of their source.
static WORKDIRS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// A new empty working directory for run `number`: `machsim-server-<pid>-<number>`, with a `-<k>` appended when another
/// run of this process holds that name.
fn claim_workdir(number: u64) -> Result<PathBuf> {
    let base = std::env::temp_dir().join(format!("machsim-server-{}-{number}", std::process::id()));
    let mut held = WORKDIRS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let workdir = std::iter::once(base.clone())
        .chain((1_u32..10_000).map(|k| base.with_extension(k.to_string())))
        .find(|candidate| !held.contains(candidate))
        .unwrap_or(base);
    drop(std::fs::remove_dir_all(&workdir));
    std::fs::create_dir_all(&workdir).context("cannot create a working directory")?;
    held.push(workdir.clone());
    Ok(workdir)
}

fn release_workdir(workdir: &Path) {
    WORKDIRS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .retain(|held| held != workdir);
}

pub(crate) fn lock(log: &Mutex<Log>) -> MutexGuard<'_, Log> {
    // A panicked holder leaves the list as it was; reading on is better than a second panic.
    log.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_rules_names_the_key_and_the_controller_of_a_machine_with_stall_limits() {
        for controller in [
            Controller::Fluidnc,
            Controller::Linuxcnc,
            Controller::G2core,
        ] {
            let error = check_rules(controller, None, Some("max_accel")).unwrap_err();
            let text = error.to_string();
            assert!(
                text.contains("`max_accel`") && text.contains(controller.name()),
                "{text}"
            );
        }
        assert!(check_rules(Controller::Grblhal, None, Some("max_rate")).is_ok());
        assert!(check_rules(Controller::Fluidnc, None, None).is_ok());
    }

    #[test]
    fn a_live_run_refuses_a_machine_with_stall_limits_on_another_controller() {
        let launch = Launch {
            controller: Controller::Fluidnc,
            firmware: None,
            speed: 1.0,
        };
        let plan = || Plan {
            setup: Vec::new(),
            probe_rules: None,
            tool_changes: false,
            db: None,
            tool_mode: 0,
            macros: None,
            stall_key: Some("max_rate"),
        };
        let error = Live::start(&launch, Path::new("/nonexistent.nc"), "", plan(), 0)
            .err()
            .expect("the combination is refused");
        assert!(error.to_string().contains("`max_rate`"), "{error}");
    }

    #[test]
    fn linuxcnc_refuses_a_machine_with_probe_rules() {
        let launch = Launch {
            controller: Controller::Linuxcnc,
            firmware: None,
            speed: 1.0,
        };
        let plan = Plan {
            setup: Vec::new(),
            probe_rules: Some("machsim-probe 1\n".to_owned()),
            tool_changes: false,
            db: None,
            tool_mode: 0,
            macros: None,
            stall_key: None,
        };
        let error = Live::start(&launch, Path::new("/nonexistent.nc"), "", plan, 0)
            .err()
            .expect("the combination is refused");
        assert!(
            error.to_string().contains("needs --controller grblhal"),
            "{error:#}"
        );
    }
}
