//! FluidNC's POSIX build as a controller (spec 08pf): the process, its tap file and the event file made from it.

mod pump;
mod rundir;
mod tap;

use std::fs::File;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(crate) use self::pump::Pump;
pub use self::tap::{TapConverter, TapError, fluidnc_tap_to_events};
use crate::Error;
use crate::process::{Process, Simulator, free_port, fresh_dir, send_setup};
use crate::sender::program_block;

/// Where `scripts/build_fluidnc.sh` puts the program, relative to the repository root.
const BUILT: &str = "firmware/fluidnc/.pio/build/linux_x86_64/program";

/// The FluidNC program: `given` if set, else the one `scripts/build_fluidnc.sh` builds.
///
/// # Errors
/// [`Error::FluidNcMissing`] when the file does not exist.
pub fn locate_fluidnc(given: Option<&Path>) -> Result<PathBuf, Error> {
    let path = if let Some(path) = given {
        path.to_path_buf()
    } else if Path::new(BUILT).exists() {
        PathBuf::from(BUILT)
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(BUILT)
    };
    if path.is_file() {
        // The program is spawned in a fresh directory, so a relative path would not find it there.
        std::path::absolute(&path)
            .and_then(|absolute| absolute.canonicalize())
            .map_err(Error::io("resolve the firmware path"))
    } else {
        Err(Error::FluidNcMissing(path))
    }
}

/// How to start a FluidNC run.
#[derive(Clone, Debug)]
pub struct FluidNcConfig {
    /// The program, see [`locate_fluidnc`].
    pub executable: PathBuf,
    /// Absolute path of the event file; it starts with the program block and the converted tap events follow.
    pub events: PathBuf,
    /// The G-code the run is made from (spec 8s5x), as for the other controllers.
    pub program: Option<String>,
    /// Lines sent to FluidNC before any sender is let in; each must be answered `ok`.
    pub setup: Vec<String>,
    /// Absolute path to keep the raw tap file at (fixtures are recorded from it); by default it lives and dies with the
    /// run directory.
    pub tap: Option<PathBuf>,
}

impl Simulator {
    /// Starts FluidNC in a fresh run directory, waits until its telnet port accepts a connection and starts converting
    /// its tap file into the event file. Senders connect through [`Simulator::listen_tcp`] and the pty, as with grblHAL.
    ///
    /// # Errors
    /// The program is missing, exits early or never listens.
    pub fn start_fluidnc(config: &FluidNcConfig) -> Result<Simulator, Error> {
        if !config.executable.is_file() {
            return Err(Error::FluidNcMissing(config.executable.clone()));
        }
        let block = config
            .program
            .as_deref()
            .map_or_else(String::new, program_block);
        std::fs::write(&config.events, block).map_err(Error::io("start the event file"))?;
        let workdir = fresh_dir()?;
        let started = start_in(config, &workdir);
        if started.is_err() {
            drop(std::fs::remove_dir_all(&workdir));
        }
        started
    }
}

fn start_in(config: &FluidNcConfig, workdir: &Path) -> Result<Simulator, Error> {
    let port = free_port()?;
    rundir::prepare(workdir, port)?;
    let tap = config
        .tap
        .clone()
        .unwrap_or_else(|| workdir.join("tap.txt"));
    File::create(&tap).map_err(Error::io("create the tap file"))?;
    let log =
        File::create(workdir.join("fluidnc.log")).map_err(Error::io("create the FluidNC log"))?;
    let child = Command::new(&config.executable)
        .current_dir(workdir)
        .env("FLUIDNC_TAP", &tap)
        // Its own process group: a Ctrl-C meant for the tool must not kill it before the tap is read to its end.
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(
            log.try_clone()
                .map_err(Error::io("clone the FluidNC log"))?,
        )
        .stderr(log)
        .spawn()
        .map_err(Error::io("start FluidNC"))?;
    let mut process = Process {
        child,
        workdir: workdir.to_path_buf(),
        own_group: true,
    };
    let mut upstream = process.connect(port)?;
    send_setup(&mut upstream, &config.setup)?;
    let pump = Pump::start(tap, config.events.clone());
    Simulator::new(process, upstream, Some(pump))
}
