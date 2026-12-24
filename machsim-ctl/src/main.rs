//! `machsim-ctl run`: starts the tapped firmware simulator without a UI and writes its event file.

mod args;
mod control;
mod dump;
mod plan;
mod remembered;
mod reset;
mod scenario_apply;

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use machsim_core::ClockRate;
use machsim_core::dump::Reason;
use machsim_firmware_io::{
    Config, FluidNcConfig, G2CoreConfig, LinuxCnc, LinuxCncConfig, Ports, PortsConfig, Simulator,
    locate, locate_fluidnc, locate_g2core, locate_linuxcnc, network_warning, number_lines,
    rebase_idle, run_g2core, send_program, send_program_without_hold,
};

use crate::args::{Command, Controller, Run};
use crate::control::Control;
use crate::dump::{Dumper, Parts};
use crate::plan::Plan;

const IDLE_WAIT: Duration = Duration::from_secs(10);
const STOP_WAIT: Duration = Duration::from_secs(5);
const JOB_LIMIT: Duration = Duration::from_hours(6);
/// How long a `reset` may take before the client is told it did not finish.
const RESET_WAIT: Duration = Duration::from_secs(120);

fn main() -> ExitCode {
    if std::env::args().skip(1).any(|a| a == "--help" || a == "-h") {
        println!("{}", args::USAGE);
        return ExitCode::SUCCESS;
    }
    let command = match args::parse(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("machsim-ctl: {message}");
            return ExitCode::from(2);
        }
    };
    let result = match command {
        Command::Run(run) => run_command(&run),
        Command::Machines => machines(),
        Command::Dump { control } => control::dump_of(&control).map(|line| println!("{line}")),
        Command::Reset { control, scenario } => {
            control::reset_of(&control, scenario.as_deref()).map(|line| println!("{line}"))
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("machsim-ctl: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// `run`: with `--print-scenario` the effective setup is written and nothing starts; otherwise the scenario file is laid
/// under the flags and the run starts.
fn run_command(run: &Run) -> Result<()> {
    if run.given.print_scenario {
        print!("{}", scenario_apply::printed(run)?);
        return Ok(());
    }
    let run = scenario_apply::apply(run)?;
    args::recheck(&run).map_err(anyhow::Error::msg)?;
    execute(&run)
}

/// Prints the machine database's machines: `db:<id>`, kind, controller, work area, and the snapshot.
fn machines() -> Result<()> {
    for line in machsim_core::catalog::Catalog::load()?.listing() {
        println!("{line}");
    }
    Ok(())
}

fn execute(run: &Run) -> Result<()> {
    let signalled = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        signal_hook::flag::register(signal, Arc::clone(&signalled))
            .context("install signal handlers")?;
    }
    let events = std::path::absolute(&run.events).context("event file path")?;
    // The files are read and checked before any firmware starts.
    let plan = plan::plan_of(run)?;
    if let Some(control) = &run.control {
        control::check_free(control)?;
    }
    if run.controller == Controller::Linuxcnc {
        if plan.rules.is_some() {
            bail!(
                "a machine with a tool setter, a touch plate or limit switches needs --controller grblhal, not {}",
                run.controller.name()
            );
        }
        return execute_linuxcnc(run, &events, &signalled);
    }
    if run.controller == Controller::G2core {
        if plan.rules.is_some() {
            bail!(
                "a machine with a tool setter, a touch plate or limit switches needs --controller grblhal, not {}",
                run.controller.name()
            );
        }
        return execute_g2core(run, &events, &signalled);
    }
    if run.controller == Controller::Fluidnc && plan.rules.is_some() {
        bail!(
            "a machine with a tool setter, a touch plate or limit switches needs --controller grblhal, not {}",
            run.controller.name()
        );
    }
    let program = read_program(run)?;
    let mut simulator = start_simulator(run, &plan, &events, program.clone())
        .map_err(|error| setup_error(run, &plan, error))?;
    simulator.set_faults(plan.faults.clone());
    let dumper = Arc::new(Dumper::new(
        parts_of(&plan),
        (&events, idle_gap_ticks(run)),
        simulator.prober(),
    ));
    if run.dump.is_some() || run.control.is_some() {
        dumper.seed()?;
    }
    // A reset is for a run that waits for senders; a program sends itself and ends.
    let (resets, requests) = std::sync::mpsc::channel();
    let (ports, _control) = open_front_ends(
        run,
        &simulator,
        &dumper,
        program.is_none().then(|| resets.clone()),
    )?;
    let address = ports.tcp();

    if let (Some(program), Some(address)) = (&program, address) {
        return send_and_stop(
            run,
            simulator,
            (address, &events),
            (program, &dumper),
            &signalled,
        );
    }
    let mut current = run.clone();
    loop {
        if let Some(status) = simulator.exited()? {
            if simulator.shutdown_requested() {
                break;
            }
            bail!("firmware exited early ({status})");
        }
        if let Ok(request) = requests.try_recv() {
            serve_reset(&mut current, (&mut simulator, &dumper), &events, &request)?;
            continue;
        }
        let finished =
            run.exit_when_idle && simulator.senders_done() > 0 && !simulator.has_sender();
        if signalled.load(Ordering::Relaxed) || finished {
            finish(
                run,
                &mut simulator,
                &dumper,
                signalled.load(Ordering::Relaxed),
            )?;
            break;
        }
        // A request wakes the wait at once; with none it is the 50 ms of the polling before.
        if let Ok(request) = requests.recv_timeout(Duration::from_millis(50)) {
            serve_reset(&mut current, (&mut simulator, &dumper), &events, &request)?;
        }
    }

    rebase(run, &events)?;
    cut_off(&dumper)
}

/// What a dump needs of a plan.
fn parts_of(plan: &Plan) -> Parts {
    Parts {
        machine: plan.machine.clone(),
        sheet: plan.sheet.clone(),
        scenario: plan.scenario.clone(),
        job: plan.job.clone(),
        tools: plan.tools.clone(),
    }
}

/// Carries out a `reset` of the control socket and answers it. A scenario that cannot be used is refused before anything
/// is stopped; a firmware that does not come up again ends the run with that error (the old one is gone by then).
fn serve_reset(
    current: &mut Run,
    (simulator, dumper): (&mut Simulator, &Dumper),
    events: &std::path::Path,
    request: &reset::Request,
) -> Result<()> {
    let say = |text: String| drop(request.answer.send(text));
    let failure = |message: String| serde_json::json!({ "error": message }).to_string();
    let (next, plan) = match reset::prepare(current, request.scenario.as_deref()) {
        Ok(prepared) => prepared,
        Err(error) => {
            say(failure(format!("{error:#}")));
            return Ok(());
        }
    };
    match restart(current, (simulator, dumper), (&next, &plan), events) {
        Ok(()) => {
            *current = next;
            say(serde_json::json!({ "reset": "ok" }).to_string());
            Ok(())
        }
        Err(error) => {
            say(failure(format!("{error:#}")));
            Err(error)
        }
    }
}

/// The reset itself: the run that ends is let finish and dumped (`--dump`, reason `reset`), the firmware is replaced, and
/// the dump follows the new scenario.
fn restart(
    run: &Run,
    (simulator, dumper): (&mut Simulator, &Dumper),
    (next, plan): (&Run, &Plan),
    events: &std::path::Path,
) -> Result<()> {
    // A move that is still on is waited for (the planner's last block may not have started either).
    let _idle = simulator.wait_idle_while_moving(IDLE_WAIT);
    if let Some(path) = &run.dump {
        let text = dumper.dump(Reason::Reset)?.to_pretty();
        std::fs::write(path, text)
            .with_context(|| format!("cannot write the dump {}", path.display()))?;
    }
    let config = grblhal_config(next, plan, events, None)?;
    simulator
        .restart(&config, plan.faults.clone())
        .map_err(|error| setup_error(next, plan, error.into()))?;
    dumper.retarget(parts_of(plan));
    dumper.seed()
}

/// A run in which a shut-off switch took the power from the motors ends non-zero with the switch named: the machine did not
/// do what the program or the sender asked (spec anjs part A2, Frage 7d31).
fn cut_off(dumper: &Dumper) -> Result<()> {
    match dumper.power_cut()? {
        Some(line) => bail!("{line}"),
        None => Ok(()),
    }
}

/// Binds the sender ports (TCP, pty), lets them in to the simulator and opens the control socket, printing what was
/// opened; the socket closes with the guard and the ports with their value.
fn open_front_ends(
    run: &Run,
    simulator: &Simulator,
    dumper: &Arc<Dumper>,
    resets: Option<std::sync::mpsc::Sender<reset::Request>>,
) -> Result<(Ports, Option<Control>)> {
    let ports = Ports::bind(&PortsConfig {
        tcp: run.tcp,
        pty: run.pty,
    })?;
    ports.attach(simulator);
    let mut out = std::io::stdout();
    if ports.network()
        && let Some(address) = ports.tcp()
    {
        eprintln!("machsim-ctl: {}", network_warning(&address.to_string()));
    }
    ports.announce(&mut out)?;
    dumper.listening(
        ports.tcp().map(|a| a.to_string()),
        ports.pty().map(|path| path.display().to_string()),
    );
    // A `drop` fault on the pty gives the sender a new device: it is printed again and the dump names it.
    let moved = Arc::clone(dumper);
    ports.on_pty_reopened(move |path| {
        println!("pty {}", path.display());
        let _ = std::io::stdout().flush();
        moved.pty_reopened(path);
    });
    let control = match &run.control {
        Some(path) => {
            let asked = Arc::clone(dumper);
            let control = Control::start(path, move |command| {
                answer(&asked, resets.as_ref(), command)
            })?;
            writeln!(out, "control {}", path.display())?;
            Some(control)
        }
        None => None,
    };
    out.flush()?;
    Ok((ports, control))
}

/// The answer to one command of the control socket: one JSON line.
fn answer(
    dumper: &Dumper,
    resets: Option<&std::sync::mpsc::Sender<reset::Request>>,
    command: &str,
) -> String {
    let failure = |message: String| serde_json::json!({ "error": message }).to_string();
    if let Some(reset::Command { scenario }) = reset::parse(command) {
        let Some(resets) = resets else {
            return failure(
                "reset needs a run that waits for senders, not one with --gcode".to_owned(),
            );
        };
        let (answer, answered) = std::sync::mpsc::channel();
        if resets.send(reset::Request { scenario, answer }).is_err() {
            return failure("the run has ended".to_owned());
        }
        return answered
            .recv_timeout(RESET_WAIT)
            .unwrap_or_else(|_| failure("the reset did not finish in time".to_owned()));
    }
    match command {
        "dump" => match dumper.dump(Reason::Request) {
            Ok(dump) => dump.to_line(),
            Err(error) => failure(format!("{error:#}")),
        },
        other => failure(format!(
            "unknown command `{other}`; the commands are `dump` and `reset`"
        )),
    }
}

/// A job still running is let finish for a while, the end dump is written, and the firmware is shut down. The tap writes
/// whole lines only and flushes on Ctrl-F, SIGTERM and SIGINT, so the event file ends on a line boundary even when the
/// firmware has to be killed; a file that ends in the middle of a line anyway (an older firmware, a power cut) is read up to
/// that line, and the end dump has the warning `event_file_cut` with its number.
fn finish(run: &Run, simulator: &mut Simulator, dumper: &Dumper, signalled: bool) -> Result<()> {
    // A run that ends by itself waits for the end of the job however long the host takes for it (the same steps take
    // longer on a busy host); a signal gives the job a fixed time.
    let _idle = if signalled {
        simulator.wait_idle(IDLE_WAIT)
    } else {
        simulator.wait_idle_while_moving(IDLE_WAIT)
    };
    if let Some(path) = &run.dump {
        let dump = dumper.dump(Reason::End);
        let text = dump.map(|dump| dump.to_pretty());
        simulator.stop(STOP_WAIT)?;
        std::fs::write(path, text?)
            .with_context(|| format!("cannot write the dump {}", path.display()))?;
        return Ok(());
    }
    simulator.stop(STOP_WAIT)?;
    Ok(())
}

/// The idle gap of the run in ticks of the grblHAL clock.
fn idle_gap_ticks(run: &Run) -> u64 {
    let gap = (run.idle_gap * f64::from(ClockRate::GRBLHAL_SIM.hz())).round();
    // invariant: the gap is a non-negative number of seconds checked by the argument parser.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let gap = gap as u64;
    gap
}

/// A setting the firmware rejected is named at its place in the scenario; any other error stays as it is.
fn setup_error(run: &Run, plan: &Plan, error: anyhow::Error) -> anyhow::Error {
    if let Some(machsim_firmware_io::Error::SetupRejected { line, reply }) = error.downcast_ref()
        && let Some(db) = &plan.db
        && db.lines.contains(line)
        && !plan.settings.iter().any(|(text, _)| text == line)
    {
        return anyhow::anyhow!("{}: the firmware rejected `{line}`: {reply}", db.name);
    }
    if let Some(machsim_firmware_io::Error::SetupRejected { line, reply }) = error.downcast_ref()
        && let Some(scenario) = &run.scenario
        && let Some((_, (row, column))) = plan.settings.iter().find(|(text, _)| text == line)
    {
        return anyhow::anyhow!(
            "{}:{row}:{column}: the firmware rejected `{line}`: {reply}",
            scenario.display()
        );
    }
    error
}

/// Starts the firmware the run names (grblHAL or FluidNC; LinuxCNC has its own launcher).
fn start_simulator(
    run: &Run,
    plan: &Plan,
    events: &std::path::Path,
    program: Option<String>,
) -> Result<Simulator> {
    if run.controller == Controller::Fluidnc {
        let tap = run.tap.as_deref().map(std::path::absolute).transpose()?;
        return Ok(Simulator::start_fluidnc(&FluidNcConfig {
            executable: locate_fluidnc(run.firmware.as_deref())?,
            events: events.to_path_buf(),
            program,
            setup: plan.setup.clone(),
            tap,
        })?);
    }
    Ok(Simulator::start(&grblhal_config(
        run, plan, events, program,
    )?)?)
}

/// How the grblHAL simulator of `run` is started.
fn grblhal_config(
    run: &Run,
    plan: &Plan,
    events: &std::path::Path,
    program: Option<String>,
) -> Result<Config> {
    Ok(Config {
        executable: locate(run.firmware.as_deref())?,
        events: events.to_path_buf(),
        speed: run.speed,
        setup: plan.setup.clone(),
        probe_rules: plan.rules.clone(),
        program,
    })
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
    (program, dumper): (&str, &Dumper),
    signalled: &AtomicBool,
) -> Result<()> {
    let sent = if run.controller == Controller::Fluidnc {
        send_program_without_hold(address, program, signalled)
    } else {
        send_program(address, program, signalled)
    };
    match sent {
        Ok(()) | Err(machsim_firmware_io::Error::Cancelled) => {}
        Err(error @ machsim_firmware_io::Error::LineRejected { .. }) if run.dump.is_some() => {
            // A line the firmware refuses (`error:9` after an alarm): the run is over, and its end dump is still wanted.
            if let Err(second) = finish(run, &mut simulator, dumper, true) {
                eprintln!("machsim-ctl: {second:#}");
            }
            return Err(error.into());
        }
        Err(error) => return Err(error.into()),
    }
    finish(
        run,
        &mut simulator,
        dumper,
        signalled.load(Ordering::Relaxed),
    )?;
    rebase(run, events)?;
    cut_off(dumper)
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
        port: run.tcp.map_or(0, |address| address.port()),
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
        // A last line the firmware did not finish is left out, as the dump leaves it out.
        let (whole, _) = machsim_core::whole_lines(&text);
        std::fs::write(rebased, rebase_idle(whole, idle_gap_ticks(run))?)
            .context("write the rebased event file")?;
    }
    Ok(())
}
