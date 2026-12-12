//! Starts LinuxCNC headless with the machsim 3-axis config, taps it with `halsampler` and runs one program over `linuxcncrsh`.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process, kill_process_group};

use crate::halsampler::Converter;
use crate::{Error, SamplerError};

/// Where `scripts/build_linuxcnc.sh` writes the environment file, relative to the repository root.
const BUILT: &str = "firmware/linuxcnc-env.sh";
/// The config of the 3-axis machine, relative to the repository root.
const CONFIG: &str = "firmware-configs/linuxcnc/machsim-3axis";
/// The base period written into that config (`BASE_PERIOD`), in ns.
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

    /// Sends `gcode` over `linuxcncrsh` and waits until the program has run to its end (state idle).
    ///
    /// # Errors
    /// LinuxCNC rejects a command, exits, `cancel` is set, or the program is not over after `timeout`.
    pub fn run_program(
        &mut self,
        gcode: &Path,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Outcome, Error> {
        let gcode = std::path::absolute(gcode).map_err(Error::io("resolve the G-code path"))?;
        let mut rsh = Rsh::connect(self.port)?;
        for line in [
            "hello EMC machsim 1.0",
            "set enable EMCTOO",
            "set estop off",
            "set machine on",
            "set mode auto",
            &format!("set open {}", gcode.display()),
            "set run",
        ] {
            rsh.command(line)?;
        }
        let start = Instant::now();
        let mut running = false;
        loop {
            thread::sleep(Duration::from_millis(250));
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::LinuxCnc("interrupted".to_owned()));
            }
            if self.exited()?.is_some() {
                return Err(Error::LinuxCnc(self.log_tail()));
            }
            let status = rsh.query("get program_status")?;
            running |= status.contains("RUNNING");
            // A program shorter than the poll interval may be over before it was seen running.
            if status.contains("IDLE") && (running || start.elapsed() > Duration::from_secs(3)) {
                break;
            }
            if start.elapsed() > timeout {
                return Err(Error::LinuxCnc(format!(
                    "the program is not over after {} s",
                    timeout.as_secs()
                )));
            }
        }
        let position = rsh.query("get abs_act_pos")?;
        let mut numbers = position.split_whitespace().skip(1).map(str::parse::<f64>);
        let mut next = || {
            numbers.next().and_then(Result::ok).ok_or_else(|| {
                Error::LinuxCnc(format!("cannot read the position from `{position}`"))
            })
        };
        Ok(Outcome {
            position_mm: [next()?, next()?, next()?],
        })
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

/// A `linuxcncrsh` session: commands out, replies in.
struct Rsh {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
    partial: String,
}

impl Rsh {
    fn connect(port: u16) -> Result<Rsh, Error> {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .map_err(Error::io("connect to linuxcncrsh"))?;
        stream
            .set_read_timeout(Some(Duration::from_millis(200)))
            .map_err(Error::io("set the read timeout"))?;
        let reader = BufReader::new(
            stream
                .try_clone()
                .map_err(Error::io("clone the connection"))?,
        );
        Ok(Rsh {
            stream,
            reader,
            partial: String::new(),
        })
    }

    /// The next complete line, or `None` after the read timeout (a partial line stays for the next call).
    fn line(&mut self) -> Option<String> {
        match self.reader.read_line(&mut self.partial) {
            Ok(n) if n > 0 && self.partial.ends_with('\n') => {
                Some(std::mem::take(&mut self.partial))
            }
            _ => None,
        }
    }

    /// Sends a command and returns what the server says within a short moment; a `NAK` is an error.
    fn command(&mut self, line: &str) -> Result<String, Error> {
        self.stream
            .write_all(format!("{line}\r\n").as_bytes())
            .map_err(Error::io("send to linuxcncrsh"))?;
        let mut reply = String::new();
        let end = Instant::now() + Duration::from_millis(250);
        while Instant::now() < end {
            if let Some(text) = self.line() {
                reply.push_str(&text);
            }
        }
        if reply.contains("NAK") {
            return Err(Error::LinuxCnc(format!(
                "`{line}` was refused: {}",
                reply.trim()
            )));
        }
        Ok(reply)
    }

    /// Sends a `get` command and returns the line that starts with the upper-case name.
    fn query(&mut self, line: &str) -> Result<String, Error> {
        let name = line.rsplit(' ').next().unwrap_or(line).to_uppercase();
        self.stream
            .write_all(format!("{line}\r\n").as_bytes())
            .map_err(Error::io("send to linuxcncrsh"))?;
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if let Some(text) = self.line()
                && text.trim_start().starts_with(&name)
            {
                return Ok(text.trim().to_owned());
            }
        }
        Err(Error::LinuxCnc(format!("no answer to `{line}`")))
    }
}

fn shell(env_script: &Path, command: &str) -> Command {
    let mut shell = Command::new("bash");
    shell
        .arg("-c")
        .arg(format!(". '{}'; {command}", env_script.display()));
    shell
}

fn run_halcmd(env_script: &Path, args: &str) -> Result<String, Error> {
    let output = shell(env_script, &format!("halcmd {args}"))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(Error::io("run halcmd"))?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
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

fn fresh_dir() -> Result<PathBuf, Error> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("machsim-lcnc-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(Error::io("create working directory"))?;
    Ok(dir)
}

/// Copies the config into `workdir` (LinuxCNC writes next to it) with the run's port in the ini.
fn copy_config(workdir: &Path, port: u16) -> Result<(), Error> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(CONFIG);
    for entry in std::fs::read_dir(&source).map_err(Error::io("read the LinuxCNC config"))? {
        let path = entry.map_err(Error::io("read the LinuxCNC config"))?.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        let mut bytes = std::fs::read(&path).map_err(Error::io("read the LinuxCNC config"))?;
        if path.extension().is_some_and(|e| e == "ini") {
            let text = String::from_utf8_lossy(&bytes).replace(INI_PORT, &format!("-p {port}"));
            bytes = text.into_bytes();
        }
        std::fs::write(workdir.join(name), bytes)
            .map_err(Error::io("write the LinuxCNC config"))?;
    }
    Ok(())
}

fn wait_for_port(linuxcnc: &mut Child, port: u16, workdir: &Path) -> Result<(), Error> {
    let end = Instant::now() + READY_TIMEOUT;
    while Instant::now() < end {
        if let Some(status) = linuxcnc
            .try_wait()
            .map_err(Error::io("wait for LinuxCNC"))?
        {
            return Err(Error::LinuxCnc(format!(
                "exited early ({status}): {}",
                log_tail(workdir)
            )));
        }
        if TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(Error::LinuxCnc(format!(
        "`linuxcncrsh` did not accept a connection within 30 s: {}",
        log_tail(workdir)
    )))
}

/// The last lines LinuxCNC printed, on one line.
fn log_tail(workdir: &Path) -> String {
    let mut text = String::new();
    if let Ok(mut file) = File::open(workdir.join("linuxcnc.log")) {
        drop(file.read_to_string(&mut text));
    }
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(3)..].join(" | ")
}

fn signal(child: &Child, signal: Signal) {
    if let Some(pid) = i32::try_from(child.id()).ok().and_then(Pid::from_raw) {
        let _ = kill_process(pid, signal);
    }
}

/// Asks the `linuxcnc` script to shut down (it stops its helpers), kills the whole group if it takes too long.
fn stop_group(linuxcnc: &mut Child, env_script: &Path, workdir: &Path) {
    signal(linuxcnc, Signal::TERM);
    let end = Instant::now() + STOP_TIMEOUT;
    while Instant::now() < end {
        if matches!(linuxcnc.try_wait(), Ok(Some(_))) {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    if let Some(pid) = i32::try_from(linuxcnc.id()).ok().and_then(Pid::from_raw) {
        let _ = kill_process_group(pid, Signal::KILL);
    }
    drop(linuxcnc.kill());
    drop(linuxcnc.wait());
    // The real-time helper daemonises out of the group; `realtime stop` ends it the same way.
    drop(
        shell(env_script, "rtapi_app exit")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status(),
    );
    // `linuxcncsvr` runs in a session of its own and survives the script's TERM; every helper of the run has this
    // run's directory in its command line (`-ini <workdir>/machsim-3axis.ini`).
    for signal in ["-TERM", "-KILL"] {
        drop(
            Command::new("pkill")
                .args([signal, "-f"])
                .arg(workdir)
                .status(),
        );
        thread::sleep(Duration::from_millis(300));
    }
    let end = Instant::now() + STOP_TIMEOUT;
    while Instant::now() < end && helper_running() {
        thread::sleep(Duration::from_millis(100));
    }
    drop(
        Command::new("ipcrm")
            .args(["-M", SAMPLER_SHM_KEY])
            .stderr(Stdio::null())
            .status(),
    );
}

/// Whether a `rtapi_app` of this user is still alive (`pgrep -x`).
fn helper_running() -> bool {
    Command::new("pgrep")
        .args([
            "-u",
            &std::env::var("USER").unwrap_or_default(),
            "-x",
            "rtapi_app",
        ])
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Reads `halsampler` rows from `out` and writes the converted events to `events` as they come.
fn convert_in_background(
    out: impl Read + Send + 'static,
    events: &Path,
) -> Result<JoinHandle<Result<(), Error>>, Error> {
    let mut file = File::create(events).map_err(Error::io("create the event file"))?;
    Ok(thread::spawn(move || {
        let mut converter = Converter::new(BASE_PERIOD_NS);
        let mut chunk = String::new();
        let mut last_write = Instant::now();
        let mut rows = 0_u64;
        for line in BufReader::new(out).lines() {
            let line = line.map_err(Error::io("read halsampler"))?;
            rows += u64::from(!line.trim().is_empty());
            converter
                .push_line(&line, &mut chunk)
                .map_err(|e: SamplerError| Error::from(e))?;
            // Whoever follows the file (the server's live view) sees events within a tenth of a second.
            if !chunk.is_empty() && last_write.elapsed() > Duration::from_millis(50) {
                file.write_all(chunk.as_bytes())
                    .map_err(Error::io("write the event file"))?;
                chunk.clear();
                last_write = Instant::now();
            }
        }
        file.write_all(chunk.as_bytes())
            .map_err(Error::io("write the event file"))?;
        // A run whose tap delivered nothing has no steps to show, whatever LinuxCNC did.
        if rows == 0 {
            return Err(Error::LinuxCnc(
                "halsampler delivered no samples, so the run has no events".to_owned(),
            ));
        }
        Ok(())
    }))
}
