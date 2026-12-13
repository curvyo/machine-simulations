//! LinuxCNC headless with the machsim 3-axis config, tapped by `halsampler`.

mod convert;
mod process;
mod program;
mod rsh;
mod workdir;

use std::fs::File;
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustix::process::Signal;

use self::convert::convert_in_background;
use self::process::{log_tail, run_halcmd, shell, signal, stop_group, wait_for_port};
use self::workdir::{copy_config, fresh_dir};
use crate::Error;

/// Where `scripts/build_linuxcnc.sh` writes the environment file, relative to the repository root.
const BUILT: &str = "firmware/linuxcnc-env.sh";
/// The config of the 3-axis machine, relative to the repository root.
const CONFIG: &str = "firmware-configs/linuxcnc/machsim-3axis";
/// The period of the one thread of that config (`SERVO_PERIOD`; the ini's `BASE_PERIOD` is 0), in ns: one sampler row.
pub const BASE_PERIOD_NS: u64 = 25_000;
/// The port the ini file names; replaced by the one the run uses.
const INI_PORT: &str = "-p 5007";
/// Key of the shared memory the sampler leaves behind when LinuxCNC is killed.
const SAMPLER_SHM_KEY: &str = "0x48534130";

const READY_TIMEOUT: Duration = Duration::from_secs(30);
const STOP_TIMEOUT: Duration = Duration::from_secs(10);

/// The environment file of the build: `given` (a file, or a directory that holds `linuxcnc-env.sh`), else the one
/// `scripts/build_linuxcnc.sh` writes.
///
/// # Errors
/// [`Error::LinuxCncMissing`] when it does not exist.
pub fn locate_linuxcnc(given: Option<&Path>) -> Result<PathBuf, Error> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let path = match given {
        Some(path) if path.is_dir() => path.join("linuxcnc-env.sh"),
        Some(path) => path.to_path_buf(),
        None => root.join(BUILT),
    };
    if path.is_file() {
        std::path::absolute(&path).map_err(Error::io("resolve the LinuxCNC path"))
    } else {
        Err(Error::LinuxCncMissing(path))
    }
}

/// How to start a LinuxCNC run.
#[derive(Clone, Debug)]
pub struct LinuxCncConfig {
    /// The environment file, see [`locate_linuxcnc`].
    pub env_script: PathBuf,
    /// Absolute path of the event file to write.
    pub events: PathBuf,
    /// The `linuxcncrsh` port; 0 picks a free one.
    pub port: u16,
}

/// What a finished program left behind.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// `get abs_act_pos` after the program, X Y Z in mm.
    pub position_mm: [f64; 3],
}

/// A running LinuxCNC with its tap. Dropping it stops everything and removes its directory.
pub struct LinuxCnc {
    env_script: PathBuf,
    workdir: PathBuf,
    port: u16,
    linuxcnc: Child,
    sampler: Child,
    converter: Option<JoinHandle<Result<(), Error>>>,
}

impl LinuxCnc {
    /// Starts LinuxCNC and the sampler, and waits until `linuxcncrsh` accepts connections.
    ///
    /// # Errors
    /// The port is taken, LinuxCNC exits early or never listens, or the sampler cannot be attached.
    pub fn start(config: &LinuxCncConfig) -> Result<LinuxCnc, Error> {
        let port = pick_port(config.port)?;
        let workdir = fresh_dir()?;
        let mut result = Self::start_in(config, port, &workdir);
        if matches!(&result, Err(Error::LinuxCnc(why)) if why.starts_with("exited early")) {
            // The helpers of the run before may still be going down; one more try once they are.
            thread::sleep(Duration::from_secs(3));
            result = Self::start_in(config, port, &workdir);
        }
        if result.is_err() {
            drop(std::fs::remove_dir_all(&workdir));
        }
        result
    }

    fn start_in(config: &LinuxCncConfig, port: u16, workdir: &Path) -> Result<LinuxCnc, Error> {
        copy_config(workdir, port)?;
        // A killed LinuxCNC leaves the sampler's shared memory behind, and the next sampler cannot attach to it.
        drop(
            Command::new("ipcrm")
                .args(["-M", SAMPLER_SHM_KEY])
                .stderr(Stdio::null())
                .status(),
        );
        let log = File::create(workdir.join("linuxcnc.log"))
            .map_err(Error::io("create the LinuxCNC log"))?;
        let mut linuxcnc = shell(&config.env_script, "exec linuxcnc machsim-3axis.ini")
            .current_dir(workdir)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(
                log.try_clone()
                    .map_err(Error::io("clone the LinuxCNC log"))?,
            )
            .stderr(log)
            .spawn()
            .map_err(Error::io("start LinuxCNC"))?;
        if let Err(error) = wait_for_port(&mut linuxcnc, port, workdir) {
            stop_group(&mut linuxcnc, &config.env_script, workdir);
            return Err(error);
        }
        let mut sampler = shell(&config.env_script, "exec halsampler -c 0 -t")
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(Error::io("start halsampler"))?;
        let converter = sampler
            .stdout
            .take()
            .map(|out| convert_in_background(out, &config.events));
        let this = LinuxCnc {
            env_script: config.env_script.clone(),
            workdir: workdir.to_path_buf(),
            port,
            linuxcnc,
            sampler,
            converter: converter.transpose()?,
        };
        this.enable_sampler()?;
        Ok(this)
    }

    /// The `linuxcncrsh` port on this host.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// `Some(status)` once LinuxCNC has ended.
    ///
    /// # Errors
    /// The system cannot tell.
    pub fn exited(&mut self) -> Result<Option<ExitStatus>, Error> {
        self.linuxcnc
            .try_wait()
            .map_err(Error::io("wait for LinuxCNC"))
    }

    fn enable_sampler(&self) -> Result<(), Error> {
        // The sampler writes only once a reader is attached; otherwise its FIFO overruns before the first row is read.
        let end = Instant::now() + READY_TIMEOUT;
        loop {
            let comps = run_halcmd(&self.env_script, "show comp")?;
            if comps.contains("halsampler") {
                break;
            }
            if Instant::now() > end {
                return Err(Error::LinuxCnc(
                    "halsampler did not attach to the sampler".to_owned(),
                ));
            }
            thread::sleep(Duration::from_millis(100));
        }
        run_halcmd(&self.env_script, "setp sampler.0.enable 1").map(drop)
    }

    /// Stops the sampler (every row written), finishes the event file, and shuts LinuxCNC down.
    ///
    /// # Errors
    /// The sampler overran, or the event file cannot be written.
    pub fn stop(&mut self) -> Result<(), Error> {
        drop(run_halcmd(&self.env_script, "setp sampler.0.enable 0"));
        thread::sleep(Duration::from_millis(500));
        signal(&self.sampler, Signal::TERM);
        drop(self.sampler.wait());
        let converted = match self.converter.take() {
            Some(handle) => handle.join().unwrap_or_else(|_| {
                Err(Error::LinuxCnc("the converter thread panicked".to_owned()))
            }),
            None => Ok(()),
        };
        stop_group(&mut self.linuxcnc, &self.env_script, &self.workdir);
        converted
    }

    fn log_tail(&self) -> String {
        log_tail(&self.workdir)
    }
}

impl Drop for LinuxCnc {
    fn drop(&mut self) {
        signal(&self.sampler, Signal::KILL);
        drop(self.sampler.wait());
        stop_group(&mut self.linuxcnc, &self.env_script, &self.workdir);
        drop(std::fs::remove_dir_all(&self.workdir));
    }
}

fn pick_port(port: u16) -> Result<u16, Error> {
    // The patched linuxcncrsh binds 127.0.0.1 only (firmware-patches/linuxcnc-rsh-loopback.patch).
    let listener =
        TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|_| Error::PortTaken(port))?;
    Ok(listener
        .local_addr()
        .map_err(Error::io("find a free port"))?
        .port())
}
