//! The live source: a firmware simulator run by `machsim-firmware-io`, a sender for the program,
//! and the growing event file as a list of events the clients read.

use std::io::{Read, Seek, SeekFrom};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use machsim_core::{ClockRate, FirmwareEvent, Program, parse_events};
use machsim_firmware_io::{
    Config, FluidNcConfig, G2CoreConfig, LinuxCnc, LinuxCncConfig, Simulator, locate,
    locate_fluidnc, locate_g2core, locate_linuxcnc, number_lines, program_block, run_g2core,
    send_program, send_program_without_hold,
};

use crate::args::Controller;

const POLL: Duration = Duration::from_millis(10);
const IDLE_WAIT: Duration = Duration::from_secs(60);
const STOP_WAIT: Duration = Duration::from_secs(5);

/// What the firmware has produced so far.
#[derive(Default)]
struct Log {
    events: Vec<FirmwareEvent>,
    ended: bool,
    failed: Option<String>,
}

/// New events and the end of the run, as one clients sees them.
pub struct Update {
    pub events: Vec<FirmwareEvent>,
    pub ended: bool,
    pub failed: Option<String>,
}

/// A running live source; dropping it stops the firmware.
pub struct Live {
    log: Arc<Mutex<Log>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    workdir: PathBuf,
    program: Program,
}

impl Live {
    /// Starts the simulator and the thread that sends the program and follows the event file.
    pub fn start(
        controller: Controller,
        gcode: &Path,
        firmware: Option<&Path>,
        speed: f64,
        probe_rules: Option<String>,
        stop: Arc<AtomicBool>,
    ) -> Result<Live> {
        if controller != Controller::Grblhal && probe_rules.is_some() {
            bail!("a machine with a tool setter or a touch plate needs --controller grblhal");
        }
        let program = std::fs::read_to_string(gcode)
            .with_context(|| format!("cannot read the G-code file {}", gcode.display()))?;
        if controller != Controller::Linuxcnc {
            // A line the firmware cannot take is refused before anything starts, naming the line.
            number_lines(&program)?;
        }
        let shown = Program::from_text(&program);
        let workdir = std::env::temp_dir().join(format!("machsim-server-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&workdir));
        std::fs::create_dir_all(&workdir).context("cannot create a working directory")?;
        let events = workdir.join("events.txt");
        let firmware = firmware.map(Path::to_path_buf);
        let gcode = gcode.to_path_buf();
        let log = Arc::new(Mutex::new(Log::default()));
        // The firmware starts on its own thread: a failure to start is an `Error` for the clients, like an early exit.
        let worker = {
            let (log, stop) = (Arc::clone(&log), Arc::clone(&stop));
            thread::spawn(move || {
                let outcome = match controller {
                    Controller::Grblhal | Controller::Fluidnc => start_and_work(
                        (controller, firmware.as_deref()),
                        speed,
                        probe_rules,
                        &program,
                        &events,
                        &log,
                        &stop,
                    ),
                    Controller::Linuxcnc => {
                        start_and_work_linuxcnc(firmware.as_deref(), &gcode, &events, &log, &stop)
                    }
                    Controller::G2core => {
                        start_and_work_g2core(firmware.as_deref(), &program, &events, &log, &stop)
                    }
                };
                if let Err(error) = outcome {
                    lock(&log).failed.get_or_insert(format!("{error:#}"));
                }
            })
        };
        Ok(Live {
            log,
            stop,
            worker: Some(worker),
            workdir,
            program: shown,
        })
    }

    /// The program the run was started with.
    pub fn program(&self) -> &Program {
        &self.program
    }

    /// The events from index `from` on, whether the run is over, and why it failed if it did.
    pub fn since(&self, from: usize) -> Update {
        let log = lock(&self.log);
        Update {
            events: log.events.get(from..).unwrap_or_default().to_vec(),
            ended: log.ended,
            failed: log.failed.clone(),
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            drop(worker.join());
        }
        drop(std::fs::remove_dir_all(&self.workdir));
    }
}

fn lock(log: &Mutex<Log>) -> MutexGuard<'_, Log> {
    // A panicked holder leaves the list as it was; reading on is better than a second panic.
    log.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn start_and_work(
    (controller, firmware): (Controller, Option<&Path>),
    speed: f64,
    probe_rules: Option<String>,
    program: &str,
    events: &Path,
    log: &Arc<Mutex<Log>>,
    stop: &AtomicBool,
) -> Result<()> {
    let simulator = if controller == Controller::Fluidnc {
        Simulator::start_fluidnc(&FluidNcConfig {
            executable: locate_fluidnc(firmware)?,
            events: events.to_path_buf(),
            program: Some(program.to_owned()),
            setup: Vec::new(),
            tap: None,
        })?
    } else {
        Simulator::start(&Config {
            executable: locate(firmware)?,
            events: events.to_path_buf(),
            speed,
            setup: vec!["$341=0".to_owned()],
            probe_rules,
            program: Some(program.to_owned()),
        })?
    };
    let address = simulator.listen_tcp(0)?;
    work(simulator, address, (program, controller), events, log, stop)
}

/// g2core runs the program to its end, then the whole event file is read at once (batch, spec avqf). A stop before
/// the end leaves no events and no failure.
fn start_and_work_g2core(
    firmware: Option<&Path>,
    program: &str,
    events: &Path,
    log: &Arc<Mutex<Log>>,
    stop: &AtomicBool,
) -> Result<()> {
    let config = G2CoreConfig {
        executable: locate_g2core(firmware)?,
        events: events.to_path_buf(),
        program: program.to_owned(),
        raw: None,
    };
    match run_g2core(&config, stop) {
        Ok(rejections) => {
            for rejection in rejections {
                eprintln!("machsim-server: {}", rejection.describe());
            }
        }
        Err(machsim_firmware_io::Error::Cancelled) => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    let mut tail = Tail::new(events, program_block(program).len() as u64);
    let new = tail.poll()?;
    let mut log = lock(log);
    log.events.extend(new);
    log.ended = true;
    Ok(())
}

/// LinuxCNC reads the program from the file itself; the event file is followed while it runs, then closed.
fn start_and_work_linuxcnc(
    firmware: Option<&Path>,
    gcode: &Path,
    events: &Path,
    log: &Arc<Mutex<Log>>,
    stop: &Arc<AtomicBool>,
) -> Result<()> {
    let mut linuxcnc = LinuxCnc::start(&LinuxCncConfig {
        env_script: locate_linuxcnc(firmware)?,
        events: events.to_path_buf(),
        port: 0,
    })?;
    let gcode = gcode.to_path_buf();
    let cancel = Arc::clone(stop);
    let runner = thread::spawn(move || {
        let result = linuxcnc.run_program(&gcode, Duration::from_hours(6), &cancel);
        (linuxcnc, result)
    });
    let mut tail = Tail::new(events, 0);
    while !runner.is_finished() {
        let new = tail.poll()?;
        lock(log).events.extend(new);
        thread::sleep(POLL);
    }
    let (mut linuxcnc, result) = runner
        .join()
        .map_err(|_| anyhow::anyhow!("the LinuxCNC runner stopped unexpectedly"))?;
    linuxcnc.stop()?;
    result?;
    let new = tail.poll()?;
    let mut log = lock(log);
    log.events.extend(new);
    log.ended = true;
    Ok(())
}

/// The firmware thread: sends the program on another thread, follows the event file, stops the firmware.
fn work(
    mut simulator: Simulator,
    address: SocketAddr,
    (program, controller): (&str, Controller),
    events: &Path,
    log: &Arc<Mutex<Log>>,
    stop: &AtomicBool,
) -> Result<()> {
    let sent = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    let sender = {
        let (program, sent, cancel) = (program.to_owned(), Arc::clone(&sent), Arc::clone(&cancel));
        thread::spawn(move || {
            let result = if controller == Controller::Fluidnc {
                send_program_without_hold(address, &program, &cancel)
            } else {
                send_program(address, &program, &cancel)
            }
            .map_err(anyhow::Error::from);
            sent.store(true, Ordering::Relaxed);
            result
        })
    };
    let mut sender = Some(sender);
    // The event file starts with the program block; the events follow it.
    let mut tail = Tail::new(events, program_block(program).len() as u64);
    let outcome = loop {
        if stop.load(Ordering::Relaxed) {
            break Ok(());
        }
        if let Some(status) = simulator.exited()?
            && !simulator.shutdown_requested()
        {
            break Err(anyhow::anyhow!("firmware exited early ({status})"));
        }
        let new = tail.poll()?;
        lock(log).events.extend(new);
        if sent.load(Ordering::Relaxed)
            && let Some(handle) = sender.take()
        {
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(error)) => break Err(error),
                Err(_) => break Err(anyhow::anyhow!("the program sender stopped unexpectedly")),
            }
            // The program is out; the run is over when the firmware has nothing left to do.
            let _idle = simulator.wait_idle(IDLE_WAIT);
            simulator.flush_events();
            let new = tail.poll()?;
            let mut log = lock(log);
            log.events.extend(new);
            log.ended = true;
        }
        thread::sleep(POLL);
    };
    cancel.store(true, Ordering::Relaxed);
    simulator.stop(STOP_WAIT)?;
    outcome
}

/// Reads what the simulator appended to its event file since the last call.
struct Tail {
    path: PathBuf,
    offset: u64,
    partial: String,
}

impl Tail {
    fn new(path: &Path, offset: u64) -> Tail {
        Tail {
            path: path.to_path_buf(),
            offset,
            partial: String::new(),
        }
    }

    fn poll(&mut self) -> Result<Vec<FirmwareEvent>> {
        let Ok(mut file) = std::fs::File::open(&self.path) else {
            return Ok(Vec::new());
        };
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        self.offset += file
            .read_to_end(&mut bytes)
            .context("read the event file")? as u64;
        self.partial
            .push_str(&String::from_utf8(bytes).context("the event file is not text")?);
        let Some(end) = self.partial.rfind('\n') else {
            return Ok(Vec::new());
        };
        let complete: String = self.partial.drain(..=end).collect();
        parse_events(&complete, ClockRate::GRBLHAL_SIM)
            .context("the firmware wrote an event line that cannot be read")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linuxcnc_refuses_a_machine_with_probe_rules() {
        let error = Live::start(
            Controller::Linuxcnc,
            Path::new("/nonexistent.nc"),
            None,
            1.0,
            Some("machsim-probe 1\n".to_owned()),
            Arc::new(AtomicBool::new(false)),
        )
        .err()
        .expect("the combination is refused");
        assert!(
            error.to_string().contains("needs --controller grblhal"),
            "{error:#}"
        );
    }
}
