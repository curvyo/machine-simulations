//! Spawns the firmware simulator in a fresh directory, waits until it listens, and stops it cleanly.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use machsim_core::fault::{Fault, Schedule};

use crate::Error;
use crate::broker::Broker;
use crate::fluidnc::Pump;
use crate::query::Prober;
use crate::sender::program_block;

const READY_TIMEOUT: Duration = Duration::from_secs(15);
const SETUP_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a restart waits for the old firmware to shut down before it kills it.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
const SHUTDOWN: u8 = 0x06;
const SOFT_RESET: u8 = 0x18;

/// Where the build script puts the simulator, relative to the repository root.
const BUILT: &str = "firmware/grblhal-sim/build/grblHAL_sim";

/// Whether the file no longer starts with `block`.
fn block_overwritten(events: &Path, block: &str) -> bool {
    use std::io::Read;
    let mut start = vec![0; block.len()];
    let read = std::fs::File::open(events).and_then(|mut file| file.read_exact(&mut start));
    read.is_err() || start != block.as_bytes()
}

/// The simulator binary: `given` if set, else the one `scripts/build_grblhal.sh` builds.
///
/// # Errors
/// [`Error::FirmwareMissing`] when the file does not exist.
pub fn locate(given: Option<&Path>) -> Result<PathBuf, Error> {
    locate_program(given, BUILT, Error::FirmwareMissing)
}

/// The firmware program: `given` if set, else `built` (relative to the working directory, else to the repository root),
/// as an absolute path. `missing` makes the error for a file that does not exist.
pub(crate) fn locate_program(
    given: Option<&Path>,
    built: &str,
    missing: fn(PathBuf) -> Error,
) -> Result<PathBuf, Error> {
    let path = if let Some(path) = given {
        path.to_path_buf()
    } else if Path::new(built).exists() {
        PathBuf::from(built)
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(built)
    };
    if path.is_file() {
        // The program is spawned in a fresh directory, so a relative path would not find it there.
        std::path::absolute(&path)
            .and_then(|absolute| absolute.canonicalize())
            .map_err(Error::io("resolve the firmware path"))
    } else {
        Err(missing(path))
    }
}

/// How to start a run.
#[derive(Clone, Debug)]
pub struct Config {
    /// The simulator binary, see [`locate`].
    pub executable: PathBuf,
    /// Absolute path of the event file the simulator writes (`-E`).
    pub events: PathBuf,
    /// Time factor (`-t`): 0 as fast as possible, 1 real time.
    pub speed: f64,
    /// Lines sent to the firmware before any sender is let in; each must be answered `ok`.
    pub setup: Vec<String>,
    /// The contact rules of the probe input (`machsim_core::probe::Rules::text`), written next to the settings file and
    /// passed as `-P`; without them the probe input stays what stdin's `p` makes it (spec n030, ADR neer).
    pub probe_rules: Option<String>,
    /// The G-code the run is made from (spec 8s5x). The event file starts with its `0 G <n> <text>` lines and the
    /// firmware appends to it; without a program the file starts empty.
    pub program: Option<String>,
}

/// How [`Simulator::stop`] ended the process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopOutcome {
    /// The firmware shut down on Ctrl-F and flushed its files.
    Clean,
    /// It did not within the timeout and was killed.
    Killed,
}

/// A running firmware simulator with its front ends. Dropping it kills the process and removes its directory.
pub struct Simulator {
    process: Process,
    broker: Broker,
    /// The converter of the tap file when the firmware is FluidNC: it writes the event file, not the firmware.
    pump: Option<Pump>,
}

/// The child process and its directory; whatever happens, neither outlives it.
pub(crate) struct Process {
    pub(crate) child: Child,
    pub(crate) workdir: PathBuf,
    /// The child leads its own process group (a wrapper script around the firmware has children): killing it kills
    /// the group, so no grandchild is left behind, reparented to init.
    pub(crate) own_group: bool,
}

impl Simulator {
    /// Starts the simulator and sends the setup lines.
    ///
    /// # Errors
    /// The binary is missing, the process exits early or never listens, or a setup line is rejected.
    pub fn start(config: &Config) -> Result<Simulator, Error> {
        let (process, upstream) = launch(config)?;
        Simulator::new(process, upstream, None)
    }

    /// Replaces the firmware by a new process behind the same broker (spec kthx part C): the old one is shut down (Ctrl-F,
    /// killed after `STOP_TIMEOUT`), the event file starts empty, the new one runs in a fresh directory and gets the setup
    /// lines, and the broker starts a new run with `faults`. The listeners, the connected senders and the owner stay; the
    /// senders receive the new firmware's welcome line. What senders write meanwhile is dropped.
    ///
    /// # Errors
    /// As [`Simulator::start`]; after an error the old firmware is gone and the simulator must not be used again.
    pub fn restart(&mut self, config: &Config, faults: Vec<Fault>) -> Result<(), Error> {
        self.broker.set_restarting(true);
        let result = self.replace(config, faults);
        self.broker.set_restarting(false);
        result
    }

    fn replace(&mut self, config: &Config, faults: Vec<Fault>) -> Result<(), Error> {
        self.stop(STOP_TIMEOUT)?;
        let (process, upstream) = launch(config)?;
        // The old process and its directory go with the value that is replaced.
        self.process = process;
        self.broker.rearm(upstream, Schedule::new(faults))
    }

    /// Installs the run's fault script (spec kthx part B); nothing has fired.
    pub fn set_faults(&self, faults: Vec<Fault>) {
        self.broker.set_faults(Schedule::new(faults));
    }

    /// A simulator that is running: the process, its connection and, for FluidNC, the tap converter.
    pub(crate) fn new(
        process: Process,
        upstream: TcpStream,
        pump: Option<Pump>,
    ) -> Result<Simulator, Error> {
        Ok(Simulator {
            process,
            broker: Broker::start(upstream)?,
            pump,
        })
    }

    /// Lets senders in on `127.0.0.1:port` (0 picks a free port); returns the address.
    ///
    /// # Errors
    /// [`Error::PortTaken`] when the port cannot be bound.
    pub fn listen_tcp(&self, port: u16) -> Result<SocketAddr, Error> {
        self.broker.listen_tcp(port)
    }

    /// Lets senders in through a pty; returns the slave device they open as a serial port.
    ///
    /// # Errors
    /// [`Error::Pty`] when no pty can be opened.
    pub fn listen_pty(&self) -> Result<PathBuf, Error> {
        self.broker.listen_pty()
    }

    /// The broker's shared state: what the sender ports attach to.
    pub(crate) fn shared(&self) -> std::sync::Arc<crate::broker::Shared> {
        self.broker.shared()
    }

    /// The follower of what the sender does and of the holds it causes (the sender source of spec 2vw2).
    #[must_use]
    pub fn watch(&self) -> crate::Watch {
        crate::Watch::new(self.broker.shared())
    }

    /// The handle that asks the firmware questions while the simulator runs (the state dump, spec kthx).
    #[must_use]
    pub fn prober(&self) -> Prober {
        Prober::new(self.broker.shared())
    }

    /// The process id of the firmware (a test sends it signals).
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.process.child.id()
    }

    /// `Some(status)` once the process has ended.
    ///
    /// # Errors
    /// The system cannot tell.
    pub fn exited(&mut self) -> Result<Option<ExitStatus>, Error> {
        self.process.exited()
    }

    /// Whether a sender or this process asked the firmware to shut down, so that its end is expected.
    #[must_use]
    pub fn shutdown_requested(&self) -> bool {
        self.broker.shutdown_sent()
    }

    /// A Ctrl-F from a sender is dropped instead of shutting the firmware down: with the sender source the power belongs
    /// to the app (spec 2vw2). This process's own [`Simulator::stop`] still shuts it down.
    pub fn refuse_shutdown_from_senders(&self) {
        self.broker.shared().refuse_shutdown_from_senders();
    }

    /// A sender is connected and has written something.
    #[must_use]
    pub fn has_sender(&self) -> bool {
        self.broker.has_sender()
    }

    /// How many senders that wrote something have left again.
    #[must_use]
    pub fn senders_done(&self) -> u32 {
        self.broker.senders_done()
    }

    /// Asks `?` until the firmware reports `Idle` or `Alarm` (it does nothing more of its own then) or `timeout` is
    /// over; true when it does.
    #[must_use]
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let end = Instant::now() + timeout;
        loop {
            let asked = Instant::now();
            self.broker.send(b"?");
            thread::sleep(Duration::from_millis(100));
            if self.broker.machine_at_rest_since(asked) {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
        }
    }

    /// Like [`Simulator::wait_idle`], but `stall` is the time without progress that ends the wait, not the time in all:
    /// a firmware that is still moving (its reported position changes) is waited for, so that a run on a busy host,
    /// where the same steps take longer, ends where it ends on a quiet one.
    #[must_use]
    pub fn wait_idle_while_moving(&self, stall: Duration) -> bool {
        let mut progress = Progress::new(stall, Instant::now());
        loop {
            let asked = Instant::now();
            self.broker.send(b"?");
            thread::sleep(Duration::from_millis(100));
            if self.broker.machine_at_rest_since(asked) {
                return true;
            }
            if progress.stalled(self.broker.machine_position(), Instant::now()) {
                return false;
            }
        }
    }

    /// The contact rule file the firmware was started with (`-P`); it is read again at a cycle start by the patched
    /// simulator, so a whole new file written through a rename (spec hzak, part C) changes the probe's thresholds.
    #[must_use]
    pub fn probe_rules_path(&self) -> PathBuf {
        self.process.workdir.join("probe.rules")
    }

    /// Sends the firmware a soft reset (0x18): it stops what it is doing, as the Stop of a live run asks.
    pub fn soft_reset(&self) {
        self.broker.send(&[SOFT_RESET]);
    }

    /// Waits until the events the firmware has written so far are in the event file. FluidNC's tap file is converted on
    /// a thread of its own, which can lag behind the firmware: the end of a run is only known after this call.
    pub fn flush_events(&self) {
        if let Some(pump) = &self.pump {
            pump.drain(Duration::from_secs(5));
        }
    }

    /// Shuts the firmware down with Ctrl-F so that it flushes its files; kills it after `timeout`.
    ///
    /// # Errors
    /// The system cannot wait for the process.
    pub fn stop(&mut self, timeout: Duration) -> Result<StopOutcome, Error> {
        if let Some(pump) = self.pump.take() {
            // FluidNC writes its tap file per line, so killing it loses nothing: the converter reads the file to its end.
            self.broker.mark_shutdown();
            self.process.kill();
            pump.finish()?;
            return Ok(StopOutcome::Clean);
        }
        if self.process.exited()?.is_none() {
            self.broker.mark_shutdown();
            self.broker.send(&[SHUTDOWN]);
        }
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            if self.process.exited()?.is_some() {
                return Ok(StopOutcome::Clean);
            }
            thread::sleep(Duration::from_millis(20));
        }
        self.process.kill();
        Ok(StopOutcome::Killed)
    }
}

/// The wait for a moving firmware: it ends when the reported position has not changed for `stall`.
struct Progress {
    stall: Duration,
    position: Option<String>,
    since: Instant,
}

impl Progress {
    fn new(stall: Duration, now: Instant) -> Progress {
        Progress {
            stall,
            position: None,
            since: now,
        }
    }

    /// Takes the position of a status report at `now`; true when it has been the same for `stall` (or never reported).
    fn stalled(&mut self, position: Option<String>, now: Instant) -> bool {
        if position.is_some() && position != self.position {
            self.position = position;
            self.since = now;
        }
        now.duration_since(self.since) >= self.stall
    }
}

/// Starts the simulator process of `config` in a fresh directory, with its event file started, connects to it and sends
/// the setup lines.
fn launch(config: &Config) -> Result<(Process, TcpStream), Error> {
    if !config.executable.is_file() {
        return Err(Error::FirmwareMissing(config.executable.clone()));
    }
    let block = config
        .program
        .as_deref()
        .map_or_else(String::new, program_block);
    std::fs::write(&config.events, &block).map_err(Error::io("start the event file"))?;
    let workdir = fresh_dir()?;
    let port = free_port()?;
    let mut command = Command::new(&config.executable);
    command.args([
        "-n",
        "-t",
        &config.speed.to_string(),
        "-p",
        &port.to_string(),
        "-E",
    ]);
    command.arg(&config.events);
    if let Some(rules) = &config.probe_rules {
        let file = workdir.join("probe.rules");
        if let Err(source) = std::fs::write(&file, rules) {
            drop(std::fs::remove_dir_all(&workdir));
            return Err(Error::Io {
                what: "write the probe rules",
                source,
            });
        }
        command.arg("-P").arg(file);
    }
    let child = command
        .current_dir(&workdir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let child = match child {
        Ok(child) => child,
        Err(source) => {
            drop(std::fs::remove_dir_all(&workdir));
            return Err(Error::Io {
                what: "start firmware",
                source,
            });
        }
    };
    let mut process = Process {
        child,
        workdir,
        own_group: false,
    };
    let mut upstream = process.connect(port)?;
    // The firmware opens the event file before it listens: by now it has either appended or truncated.
    if block_overwritten(&config.events, &block) {
        return Err(Error::StaleFirmware(config.executable.clone()));
    }
    send_setup(&mut upstream, &config.setup)?;
    Ok((process, upstream))
}

impl Process {
    pub(crate) fn exited(&mut self) -> Result<Option<ExitStatus>, Error> {
        self.child
            .try_wait()
            .map_err(Error::io("wait for firmware"))
    }

    pub(crate) fn kill(&mut self) {
        if self.own_group
            && let Some(pid) = i32::try_from(self.child.id())
                .ok()
                .and_then(rustix::process::Pid::from_raw)
        {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
        drop(self.child.kill());
        drop(self.child.wait());
    }

    pub(crate) fn connect(&mut self, port: u16) -> Result<TcpStream, Error> {
        let end = Instant::now() + READY_TIMEOUT;
        while Instant::now() < end {
            if let Some(status) = self.exited()? {
                return Err(Error::ExitedEarly(status));
            }
            if let Ok(stream) = TcpStream::connect((Ipv4Addr::LOCALHOST, port)) {
                return Ok(stream);
            }
            thread::sleep(Duration::from_millis(20));
        }
        Err(Error::NotReady)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.kill();
        drop(std::fs::remove_dir_all(&self.workdir));
    }
}

pub(crate) fn free_port() -> Result<u16, Error> {
    let listener =
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(Error::io("find a free port"))?;
    Ok(listener
        .local_addr()
        .map_err(Error::io("find a free port"))?
        .port())
}

pub(crate) fn fresh_dir() -> Result<PathBuf, Error> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("machsim-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(Error::io("create working directory"))?;
    Ok(dir)
}

/// Synchronises with the firmware, then sends each setup line and reads until it answers `ok`.
///
/// A freshly started simulator may print a stray `error:7` (no settings stored yet) before it has seen any input; an
/// empty line, which the firmware answers with `ok`, separates that from the replies that matter.
pub(crate) fn send_setup(stream: &mut TcpStream, lines: &[String]) -> Result<(), Error> {
    stream
        .set_read_timeout(Some(SETUP_TIMEOUT))
        .map_err(Error::io("set read timeout"))?;
    let mut reader = BufReader::new(stream.try_clone().map_err(Error::io("clone connection"))?);
    stream
        .write_all(b"\n")
        .map_err(Error::io("send first line"))?;
    loop {
        let mut reply = String::new();
        if reader
            .read_line(&mut reply)
            .map_err(Error::io("read first reply"))?
            == 0
        {
            return Err(Error::NotReady);
        }
        if reply.trim() == "ok" {
            break;
        }
    }
    for line in lines {
        stream
            .write_all(format!("{line}\n").as_bytes())
            .map_err(Error::io("send setup line"))?;
        loop {
            let mut reply = String::new();
            if reader
                .read_line(&mut reply)
                .map_err(Error::io("read setup reply"))?
                == 0
            {
                return Err(Error::NotReady);
            }
            let reply = reply.trim();
            if reply == "ok" {
                break;
            }
            if reply.starts_with("error") {
                return Err(Error::SetupRejected {
                    line: line.clone(),
                    reply: reply.to_owned(),
                });
            }
        }
    }
    stream
        .set_read_timeout(None)
        .map_err(Error::io("set read timeout"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_position_that_keeps_changing_never_stalls_however_long_it_takes() {
        let start = Instant::now();
        let mut progress = Progress::new(Duration::from_millis(500), start);
        for step in 1..=100u64 {
            let position = Some(format!("MPos:0.000,{step}.000,0.000"));
            assert!(!progress.stalled(position, at(start, step * 400)));
        }
    }

    #[test]
    fn a_position_that_stands_still_stalls_after_the_stall_time() {
        let start = Instant::now();
        let mut progress = Progress::new(Duration::from_millis(500), start);
        let position = Some("MPos:0.000,5.000,0.000".to_owned());
        assert!(!progress.stalled(position.clone(), at(start, 100)));
        assert!(!progress.stalled(position.clone(), at(start, 599)));
        assert!(progress.stalled(position, at(start, 600)));
    }

    #[test]
    fn no_report_at_all_stalls_after_the_stall_time() {
        let start = Instant::now();
        let mut progress = Progress::new(Duration::from_millis(500), start);
        assert!(!progress.stalled(None, at(start, 499)));
        assert!(progress.stalled(None, at(start, 500)));
    }
}
