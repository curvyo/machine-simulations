//! The firmware threads of a program run: grblHAL and FluidNC with the program sent line by line, g2core as a batch,
//! LinuxCNC from its own launcher (the sender source's thread is `live_sender`).

use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::Result;
use machsim_firmware_io::{
    Config, FluidNcConfig, G2CoreConfig, HoldGate, LinuxCnc, LinuxCncConfig, Simulator, ToolEnd,
    locate, locate_fluidnc, locate_g2core, locate_linuxcnc, program_block, run_g2core,
    send_program_held_with, send_program_without_hold,
};

use crate::args::Controller;
use crate::live::{Log, Plan, lock};
use crate::live_hold::{extend, note_hold};
use crate::live_tail::Tail;

const POLL: Duration = Duration::from_millis(10);
const STOP_WAIT: Duration = Duration::from_secs(5);

pub(crate) fn start_and_work(
    (controller, firmware): (Controller, Option<&Path>),
    speed: f64,
    plan: Plan,
    program: &str,
    events: &Path,
    (log, stop, gate): (&Arc<Mutex<Log>>, &AtomicBool, &Arc<HoldGate>),
) -> Result<()> {
    let tool_mode = plan.tool_mode;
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
            setup: plan.setup,
            probe_rules: plan.probe_rules,
            program: Some(program.to_owned()),
            macros: plan.macros,
        })?
    };
    let address = simulator.listen_tcp(0)?;
    lock(log).rules = Some(simulator.probe_rules_path());
    let end = if tool_mode == 3 {
        ToolEnd::AckThenTilde
    } else {
        ToolEnd::Tilde
    };
    work(
        simulator,
        address,
        (program, controller, end),
        events,
        (log, stop, gate),
    )
}

/// g2core runs the program to its end, then the whole event file is read at once (batch, spec avqf). A stop before
/// the end leaves no events and no failure.
pub(crate) fn start_and_work_g2core(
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
pub(crate) fn start_and_work_linuxcnc(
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
        extend(log, new);
        thread::sleep(POLL);
    }
    let (mut linuxcnc, result) = runner
        .join()
        .map_err(|_| anyhow::anyhow!("the LinuxCNC runner stopped unexpectedly"))?;
    linuxcnc.stop()?;
    // A stop is the end the client asked for, not a failure; `Live::stop` marks the run over.
    let stopped = matches!(result, Err(machsim_firmware_io::Error::Cancelled));
    if !stopped {
        result?;
    }
    let new = tail.poll()?;
    let mut log = lock(log);
    log.events.extend(new);
    log.ended |= !stopped;
    Ok(())
}

/// The firmware thread: sends the program on another thread, follows the event file, stops the firmware.
fn work(
    mut simulator: Simulator,
    address: SocketAddr,
    (program, controller, end): (&str, Controller, ToolEnd),
    events: &Path,
    (log, stop, gate): (&Arc<Mutex<Log>>, &AtomicBool, &Arc<HoldGate>),
) -> Result<()> {
    let sent = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    let sender = {
        let (program, sent, cancel) = (program.to_owned(), Arc::clone(&sent), Arc::clone(&cancel));
        let gate = Arc::clone(gate);
        thread::spawn(move || {
            let result = if controller == Controller::Fluidnc {
                send_program_without_hold(address, &program, &cancel)
            } else {
                send_program_held_with(address, &program, &cancel, &gate, end)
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
            // Stop: the firmware gets a soft reset first; what it wrote until then is read after it is shut down.
            simulator.soft_reset();
            break Ok(());
        }
        if let Some(status) = simulator.exited()?
            && !simulator.shutdown_requested()
        {
            break Err(anyhow::anyhow!("firmware exited early ({status})"));
        }
        let new = tail.poll()?;
        extend(log, new);
        note_hold(gate, log, &simulator, &mut tail)?;
        if let Some(handle) = sender.take_if(|_| sent.load(Ordering::Relaxed)) {
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(error)) => break Err(error),
                Err(_) => break Err(anyhow::anyhow!("the program sender stopped unexpectedly")),
            }
        }
        if sender.is_none() {
            // The program is out (the firmware acknowledges a line when it plans it): the run is over when the firmware
            // has nothing left to do. Looking at `stop` and the events goes on meanwhile; this call takes 100 ms.
            if simulator.wait_idle(Duration::ZERO) {
                simulator.flush_events();
                let new = tail.poll()?;
                let mut log = lock(log);
                log.events.extend(new);
                log.ended = true;
                break Ok(());
            }
        } else {
            thread::sleep(POLL);
        }
    };
    cancel.store(true, Ordering::Relaxed);
    // Every way out of the loop ends the same: the converter catches up, the firmware is shut down (it flushes its
    // files), and what it wrote last is read, also when the run failed (issue #63).
    simulator.flush_events();
    let stopped = simulator.stop(STOP_WAIT);
    let new = tail.poll()?;
    extend(log, new);
    stopped?;
    outcome
}
