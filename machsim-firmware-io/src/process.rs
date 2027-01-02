//! Spawns the firmware simulator in a fresh directory, waits until it listens, and stops it cleanly.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

use machsim_core::fault::{Fault, Schedule};
use rustix::net;

use crate::Error;
use crate::broker::Broker;
use crate::fluidnc::Pump;
use crate::launch::launch;
use crate::progress::Progress;
use crate::query::Prober;

const READY_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a restart waits for the old firmware to shut down before it kills it.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
const SHUTDOWN: u8 = 0x06;
const SOFT_RESET: u8 = 0x18;

/// Where the build script puts the simulator, relative to the repository root.
const BUILT: &str = "firmware/grblhal-sim/build/grblHAL_sim";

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
    /// The folder of a macro changer (spec zr2q part B): its files are copied into the run's fresh directory and the firmware
    /// mounts the copy (`-d`); without it nothing is mounted and `M6` is the firmware's own.
    pub macros: Option<PathBuf>,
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
        let (process, upstream, commands) = launch(config)?;
        Simulator::new(process, upstream, None, commands)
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
        let (process, upstream, commands) = launch(config)?;
        // The old process and its directory go with the value that is replaced.
        self.process = process;
        self.broker.shared().set_commands(commands);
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
        commands: Option<std::process::ChildStdin>,
    ) -> Result<Simulator, Error> {
        let broker = Broker::start(upstream)?;
        broker.shared().set_commands(commands);
        broker.shared().sync_commands();
        Ok(Simulator {
            process,
            broker,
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
            self.broker.ask_status_silently();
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
            self.broker.ask_status_silently();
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
                // Small writes go out at once (see the test below): a poll and the line behind it are two of them.
                drop(stream.set_nodelay(true));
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

/// A loopback TCP port that is ours until this value is dropped, for a child that has been told to listen on it.
///
/// The socket is bound and never listens, with `SO_REUSEADDR`: nobody else can bind the port, no other `bind(0)` is given
/// it and no outgoing connection picks it as its own port, while the child, which sets `SO_REUSEADDR` too as every server
/// library does, can bind and listen on it. Choosing a port by binding and closing leaves a gap between the closing and
/// the child's bind in which another process can take it, and the first connection then goes to the wrong listener.
pub(crate) struct Reserved {
    port: u16,
    _held: OwnedFd,
}

impl Reserved {
    pub(crate) fn port(&self) -> u16 {
        self.port
    }
}

/// Reserves `wanted` (0 picks a free port); [`Error::PortTaken`] when a given port is not free.
pub(crate) fn reserve_port(wanted: u16) -> Result<Reserved, Error> {
    let what = "reserve a port";
    let fail = |errno: rustix::io::Errno| Error::io(what)(errno.into());
    let socket =
        net::socket(net::AddressFamily::INET, net::SocketType::STREAM, None).map_err(fail)?;
    net::sockopt::set_socket_reuseaddr(&socket, true).map_err(fail)?;
    net::bind(&socket, &SocketAddrV4::new(Ipv4Addr::LOCALHOST, wanted)).map_err(|errno| {
        if wanted != 0 && errno == rustix::io::Errno::ADDRINUSE {
            Error::PortTaken(wanted)
        } else {
            fail(errno)
        }
    })?;
    let bound = net::getsockname(&socket).map_err(fail)?;
    let port = match SocketAddrV4::try_from(bound) {
        Ok(address) => address.port(),
        Err(_) => return Err(fail(rustix::io::Errno::AFNOSUPPORT)),
    };
    Ok(Reserved {
        port,
        _held: socket,
    })
}

pub(crate) fn fresh_dir() -> Result<PathBuf, Error> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("machsim-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(Error::io("create working directory"))?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// Issue 139: a sender's `?` and the line behind it reach the firmware as two writes. With Nagle's algorithm the second
    /// waits for the ACK of the first, which can come 40 ms late while the simulator leaves a poll unread in its wait for a
    /// line. The connection to the firmware has no such delay.
    #[test]
    fn the_connection_to_the_firmware_sends_small_writes_at_once() {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let mut process = Process {
            child,
            workdir: fresh_dir().unwrap(),
            own_group: false,
        };
        let stream = process.connect(port).unwrap();
        assert!(stream.nodelay().unwrap());
    }
}
