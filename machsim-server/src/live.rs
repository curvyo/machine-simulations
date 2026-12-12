//! The live source: a firmware simulator run by `machsim-firmware-io`, a sender for the program,
//! and the growing event file as a list of events the clients read.

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use machsim_core::{ClockRate, FirmwareEvent, parse_events};
use machsim_firmware_io::{Config, LinuxCnc, LinuxCncConfig, Simulator, locate, locate_linuxcnc};

use crate::args::Controller;

const POLL: Duration = Duration::from_millis(10);
const TOOL_WAIT: Duration = Duration::from_secs(60);
const REPLY_WAIT: Duration = Duration::from_secs(300);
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
        if controller == Controller::Linuxcnc && probe_rules.is_some() {
            bail!("a machine with a tool setter or a touch plate needs --controller grblhal");
        }
        let program = std::fs::read_to_string(gcode)
            .with_context(|| format!("cannot read the G-code file {}", gcode.display()))?;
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
                    Controller::Grblhal => start_and_work(
                        firmware.as_deref(),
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
        })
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
    firmware: Option<&Path>,
    speed: f64,
    probe_rules: Option<String>,
    program: &str,
    events: &Path,
    log: &Arc<Mutex<Log>>,
    stop: &AtomicBool,
) -> Result<()> {
    let simulator = Simulator::start(&Config {
        executable: locate(firmware)?,
        events: events.to_path_buf(),
        speed,
        setup: vec!["$341=0".to_owned()],
        probe_rules,
    })?;
    let address = simulator.listen_tcp(0)?;
    work(simulator, address, program, events, log, stop)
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
    let mut tail = Tail::new(events);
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
    program: &str,
    events: &Path,
    log: &Arc<Mutex<Log>>,
    stop: &AtomicBool,
) -> Result<()> {
    let sent = Arc::new(AtomicBool::new(false));
    let sender = {
        let (program, sent) = (program.to_owned(), Arc::clone(&sent));
        thread::spawn(move || {
            let result = send_program(address, &program);
            sent.store(true, Ordering::Relaxed);
            result
        })
    };
    let mut sender = Some(sender);
    let mut tail = Tail::new(events);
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
            let new = tail.poll()?;
            let mut log = lock(log);
            log.events.extend(new);
            log.ended = true;
        }
        thread::sleep(POLL);
    };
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
    fn new(path: &Path) -> Tail {
        Tail {
            path: path.to_path_buf(),
            offset: 0,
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

/// Sends the program line by line: wait for `ok`, and `~` once the firmware waits for a tool change.
fn send_program(address: SocketAddr, program: &str) -> Result<()> {
    let stream = TcpStream::connect(address).context("connect to the firmware")?;
    stream.set_read_timeout(Some(REPLY_WAIT))?;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    for line in program.lines() {
        writer.write_all(format!("{line}\n").as_bytes())?;
        let reply = read_reply(&mut reader)?;
        if !reply.starts_with("ok") {
            anyhow::bail!("the firmware rejected `{line}`: {reply}");
        }
        if changes_tool(line) {
            let end = Instant::now() + TOOL_WAIT;
            loop {
                writer.write_all(b"?")?;
                if read_status(&mut reader)?.starts_with("<Tool") {
                    break;
                }
                anyhow::ensure!(Instant::now() < end, "the firmware did not wait for `~`");
                thread::sleep(Duration::from_millis(20));
            }
            writer.write_all(b"~")?;
        }
    }
    Ok(())
}

/// Lines until `ok` or `error`; returns that line.
fn read_reply(reader: &mut impl BufRead) -> Result<String> {
    loop {
        let line = read_line(reader)?;
        if line.starts_with("ok") || line.starts_with("error") {
            return Ok(line);
        }
    }
}

fn read_status(reader: &mut impl BufRead) -> Result<String> {
    loop {
        let line = read_line(reader)?;
        if line.starts_with('<') {
            return Ok(line);
        }
    }
}

fn read_line(reader: &mut impl BufRead) -> Result<String> {
    let mut line = String::new();
    let read = reader
        .read_line(&mut line)
        .context("read from the firmware")?;
    anyhow::ensure!(read > 0, "the firmware closed the connection");
    Ok(line.trim_end().to_owned())
}

/// A line with an `M6` word outside comments.
fn changes_tool(line: &str) -> bool {
    let mut code = String::new();
    let mut depth = 0_u32;
    for c in line.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ';' if depth == 0 => break,
            _ if depth == 0 => code.push(c.to_ascii_uppercase()),
            _ => {}
        }
    }
    let code: Vec<char> = code.chars().filter(|c| !c.is_whitespace()).collect();
    code.windows(3)
        .any(|w| w[0] == 'M' && w[1] == '6' && !w[2].is_ascii_digit())
        || code.ends_with(&['M', '6'])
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
