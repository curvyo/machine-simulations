//! `machsim-ctl run`: starts the tapped firmware simulator without a UI and writes its event file.

mod args;

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use machsim_core::ClockRate;
use machsim_firmware_io::{Config, Simulator, locate, rebase_idle};

use crate::args::Run;

const IDLE_WAIT: Duration = Duration::from_secs(10);
const STOP_WAIT: Duration = Duration::from_secs(5);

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
    let mut simulator = Simulator::start(&Config {
        executable: locate(run.firmware.as_deref())?,
        events: events.clone(),
        speed: run.speed,
        setup: run.setup.clone(),
    })?;
    let mut out = std::io::stdout();
    if let Some(port) = run.tcp {
        writeln!(out, "tcp {}", simulator.listen_tcp(port)?)?;
    }
    if run.pty {
        writeln!(out, "pty {}", simulator.listen_pty()?.display())?;
    }
    out.flush()?;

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

    if let Some(rebased) = &run.rebased {
        let text = std::fs::read_to_string(&events).context("read the event file")?;
        let gap = (run.idle_gap * f64::from(ClockRate::GRBLHAL_SIM.hz())).round();
        // invariant: the gap is a non-negative number of seconds checked by the argument parser.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let gap = gap as u64;
        std::fs::write(rebased, rebase_idle(&text, gap)?)
            .context("write the rebased event file")?;
    }
    Ok(())
}
