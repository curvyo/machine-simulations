//! `machsim-ctl run`: starts the tapped firmware simulator without a UI and writes its event file.

mod args;
mod rules;

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use machsim_core::ClockRate;
use machsim_firmware_io::{
    Config, FluidNcConfig, G2CoreConfig, LinuxCnc, LinuxCncConfig, Simulator, locate,
    locate_fluidnc, locate_g2core, locate_linuxcnc, number_lines, rebase_idle, run_g2core,
    send_program, send_program_without_hold,
};

use crate::args::{Controller, Run};

const IDLE_WAIT: Duration = Duration::from_secs(10);
const STOP_WAIT: Duration = Duration::from_secs(5);
const JOB_LIMIT: Duration = Duration::from_hours(6);

fn main() -> ExitCode {
    if std::env::args().skip(1).any(|a| a == "--help" || a == "-h") {
        println!("{}", args::USAGE);
        return ExitCode::SUCCESS;
    }
    let run = match args::parse(std::env::args().skip(1)) {
        Ok(run) => run,
        Err(message) => {
            eprintln!("machsim-ctl: {message}");
            return ExitCode::from(2);
        }
    };
    match execute(&run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("machsim-ctl: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn execute(run: &Run) -> Result<()> {
    let signalled = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        signal_hook::flag::register(signal, Arc::clone(&signalled))
            .context("install signal handlers")?;
    }
    let events = std::path::absolute(&run.events).context("event file path")?;
    // The files are read and checked before any firmware starts.
    let probe_rules = rules::rules_of(run)?;
    if run.controller == Controller::Linuxcnc {
        if probe_rules.is_some() {
            bail!("a machine with a tool setter or a touch plate needs --controller grblhal");
        }
        return execute_linuxcnc(run, &events, &signalled);
    }
    if run.controller == Controller::G2core {
        if probe_rules.is_some() {
            bail!("a machine with a tool setter or a touch plate needs --controller grblhal");
        }
        return execute_g2core(run, &events, &signalled);
    }
    if run.controller == Controller::Fluidnc && probe_rules.is_some() {
        bail!("a machine with a tool setter or a touch plate needs --controller grblhal");
    }
    let program = read_program(run)?;
    let mut simulator = start_simulator(run, &events, probe_rules, program.clone())?;
    let mut out = std::io::stdout();
    let mut address = None;
    if let Some(port) = run.tcp {
        let listening = simulator.listen_tcp(port)?;
        writeln!(out, "tcp {listening}")?;
        address = Some(listening);
    }
    if run.pty {
        writeln!(out, "pty {}", simulator.listen_pty()?.display())?;
    }
    out.flush()?;

    if let (Some(program), Some(address)) = (&program, address) {
        return send_and_stop(run, simulator, (address, &events), program, &signalled);
    }
    loop {
        if let Some(status) = simulator.exited()? {
            if simulator.shutdown_requested() {
                break;
            }
            bail!("firmware exited early ({status})");
        }
        let finished =
            run.exit_when_idle && simulator.senders_done() > 0 && !simulator.has_sender();
        if signalled.load(Ordering::Relaxed) || finished {
            // A job still running is let finish for a while; whatever happens the file ends with a full line.
            let _idle = simulator.wait_idle(IDLE_WAIT);
            simulator.stop(STOP_WAIT)?;
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }

    rebase(run, &events)
}

/// Starts the firmware the run names (grblHAL or FluidNC; LinuxCNC has its own launcher).
fn start_simulator(
    run: &Run,
    events: &std::path::Path,
    probe_rules: Option<String>,
    program: Option<String>,
) -> Result<Simulator> {
    if run.controller == Controller::Fluidnc {
        let tap = run.tap.as_deref().map(std::path::absolute).transpose()?;
        return Ok(Simulator::start_fluidnc(&FluidNcConfig {
            executable: locate_fluidnc(run.firmware.as_deref())?,
            events: events.to_path_buf(),
            program,
            setup: run.setup.clone(),
            tap,
        })?);
    }
    Ok(Simulator::start(&Config {
        executable: locate(run.firmware.as_deref())?,
        events: events.to_path_buf(),
        speed: run.speed,
        setup: run.setup.clone(),
        probe_rules,
        program,
    })?)
}

/// Reads the `--gcode` file, if any; a program the firmware cannot take is refused here, naming the line.
fn read_program(run: &Run) -> Result<Option<String>> {
    let Some(path) = &run.gcode else {
        return Ok(None);
    };
    let program = std::fs::read_to_string(path)
        .with_context(|| format!("cannot read the G-code file {}", path.display()))?;
    number_lines(&program)?;
    Ok(Some(program))
}

/// Sends the program, numbered line by line, and ends the run when the firmware has nothing left to do. SIGINT or
/// SIGTERM stop the sending; the job is then let finish for a while, as without a program.
fn send_and_stop(
    run: &Run,
    mut simulator: Simulator,
    (address, events): (std::net::SocketAddr, &std::path::Path),
    program: &str,
    signalled: &AtomicBool,
) -> Result<()> {
    let sent = if run.controller == Controller::Fluidnc {
        send_program_without_hold(address, program, signalled)
    } else {
        send_program(address, program, signalled)
    };
    match sent {
        Ok(()) | Err(machsim_firmware_io::Error::Cancelled) => {}
        Err(error) => return Err(error.into()),
    }
    let _idle = simulator.wait_idle(IDLE_WAIT);
    simulator.stop(STOP_WAIT)?;
    rebase(run, events)
}

/// Runs g2core to the end of `--gcode` (batch): prints the event file's path first, then writes the file whole and tells
/// on stderr which program lines g2core rejected. A signal stops the run and leaves no file.
fn execute_g2core(run: &Run, events: &std::path::Path, signalled: &AtomicBool) -> Result<()> {
    let program = read_program(run)?.unwrap_or_default();
    let config = G2CoreConfig {
        executable: locate_g2core(run.firmware.as_deref())?,
        events: events.to_path_buf(),
        program,
        raw: run.raw.as_deref().map(std::path::absolute).transpose()?,
    };
    let mut out = std::io::stdout();
    writeln!(out, "batch g2core {}", events.display())?;
    out.flush()?;
    match run_g2core(&config, signalled) {
        Ok(rejections) => {
            for rejection in rejections {
                eprintln!("machsim-ctl: {}", rejection.describe());
            }
        }
        Err(machsim_firmware_io::Error::Cancelled) => {
            eprintln!("machsim-ctl: stopped by a signal, no event file written");
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    }
    rebase(run, events)
}

/// Runs LinuxCNC headless: starts it, prints the `linuxcncrsh` address, sends `--gcode` (or waits for a sender, until
/// SIGINT or SIGTERM) and writes the event file converted from `halsampler`.
fn execute_linuxcnc(run: &Run, events: &std::path::Path, signalled: &AtomicBool) -> Result<()> {
    let mut linuxcnc = LinuxCnc::start(&LinuxCncConfig {
        env_script: locate_linuxcnc(run.firmware.as_deref())?,
        events: events.to_path_buf(),
        port: run.tcp.unwrap_or(0),
    })?;
    let mut out = std::io::stdout();
    writeln!(out, "tcp 127.0.0.1:{}", linuxcnc.port())?;
    out.flush()?;
    let mut failure = None;
    if let Some(gcode) = &run.gcode {
        match linuxcnc.run_program(gcode, JOB_LIMIT, signalled) {
            Ok(outcome) => {
                let [x, y, z] = outcome.position_mm;
                writeln!(out, "position {x:.3} {y:.3} {z:.3}")?;
            }
            Err(error) => failure = Some(error),
        }
    } else {
        while !signalled.load(Ordering::Relaxed) {
            if linuxcnc.exited()?.is_some() {
                bail!("LinuxCNC exited early");
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
    linuxcnc.stop()?;
    if let Some(error) = failure {
        return Err(error.into());
    }
    rebase(run, events)
}

fn rebase(run: &Run, events: &std::path::Path) -> Result<()> {
    if let Some(rebased) = &run.rebased {
        let text = std::fs::read_to_string(events).context("read the event file")?;
        let gap = (run.idle_gap * f64::from(ClockRate::GRBLHAL_SIM.hz())).round();
        // invariant: the gap is a non-negative number of seconds checked by the argument parser.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let gap = gap as u64;
        std::fs::write(rebased, rebase_idle(&text, gap)?)
            .context("write the rebased event file")?;
    }
    Ok(())
}
