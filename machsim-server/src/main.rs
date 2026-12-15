//! `machsim-server`: serves the machine state stream of a recorded or live run to one client at a time.

mod args;
mod change;
mod conn;
mod controllers;
mod files;
mod host;
mod idle;
mod jobs;
mod live;
mod live_answer;
mod live_hold;
mod live_program;
mod live_sender;
mod live_session;
mod live_source;
mod live_tail;
mod open;
mod session;
mod setup;
mod setup_db;
mod socket;

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use machsim_core::stream::{ErrorCode, ServerMessage, encode_server};
use machsim_core::{ClockRate, EventFile, parse_event_file};

use crate::args::{Args, Input};
use crate::conn::Conn;
use crate::live::Launch;
use crate::live_source::LiveSource;
use crate::host::{Host, Outcome, Source};
use crate::idle::Idle;
use crate::session::Recorded;
use crate::setup::Setup;

const ACCEPT_POLL: Duration = Duration::from_millis(20);
/// How long a failed live run may keep its client informed before the server exits.
const FAILURE_GRACE: Duration = Duration::from_secs(3);
/// How long the end of the server waits for its sessions to notice the stop.
const SESSION_GRACE: Duration = Duration::from_secs(2);

fn main() -> ExitCode {
    if std::env::args().skip(1).any(|a| a == "--help" || a == "-h") {
        println!("{}", args::USAGE);
        return ExitCode::SUCCESS;
    }
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("machsim-server: {message}");
            return ExitCode::from(2);
        }
    };
    match execute(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("machsim-server: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// Sets `stop` when the process gets SIGINT or SIGTERM.
fn install_signals(stop: &Arc<AtomicBool>) -> Result<()> {
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        signal_hook::flag::register(signal, Arc::clone(stop)).context("install signal handlers")?;
    }
    Ok(())
}

/// Sets `stop` when stdin reaches end of file or fails: the app that holds the pipe's other end is gone.
fn stop_at_stdin_eof(stop: &Arc<AtomicBool>) {
    let stop = Arc::clone(stop);
    thread::spawn(move || {
        let mut sink = [0_u8; 256];
        let mut stdin = std::io::stdin().lock();
        // Anything written to the pipe is ignored; only the end of the pipe matters.
        while matches!(stdin.read(&mut sink), Ok(n) if n > 0) {}
        stop.store(true, Ordering::Relaxed);
    });
}

fn execute(args: &Args) -> Result<()> {
    let stop = Arc::new(AtomicBool::new(false));
    install_signals(&stop)?;
    if args.exit_on_stdin_eof {
        stop_at_stdin_eof(&stop);
    }
    let path = args.socket.clone().unwrap_or_else(socket::default_path);
    // The configuration and a recorded file are checked before the socket exists. A live run listens first, so that
    // a firmware that fails to start or exits early can still tell the client why.
    let setup = Setup::load(&args.request).map_err(anyhow::Error::msg)?;
    let (bound, source) = match &args.input {
        Input::Events(file) => {
            let EventFile { program, events } = load(file)?;
            let playback = setup
                .recorded(&events, program.as_ref())
                .map_err(|error| anyhow::anyhow!("{}: {error}", file.display()))?;
            let mut request = args.request.clone();
            request.saved.clone_from(&setup.saved);
            let recorded = Recorded::new(events, program, request, playback);
            (socket::bind(&path)?, Source::Recorded(Box::new(recorded)))
        }
        Input::Live {
            controller,
            gcode,
            firmware,
            speed,
        } => {
            let bound = socket::bind(&path)?;
            let launch = Launch {
                controller: *controller,
                firmware: firmware.clone(),
                speed: *speed,
            };
            let live = LiveSource::new(launch, gcode, args.request.clone(), &setup)?;
            (bound, Source::Live(Box::new(live)))
        }
        Input::Sender {
            controller,
            firmware,
            speed,
            ports,
        } => {
            let bound = socket::bind(&path)?;
            let live = start_sender(
                Launch {
                    controller: *controller,
                    firmware: firmware.clone(),
                    speed: *speed,
                },
                ports,
                args.request.clone(),
                &setup,
            )?;
            (bound, Source::Live(Box::new(live)))
        }
        Input::Idle => {
            let idle = Idle::new(args.request.clone()).map_err(anyhow::Error::msg)?;
            (socket::bind(&path)?, Source::Idle(Box::new(idle)))
        }
    };
    let host = Arc::new(Host::new(
        source,
        args.input == Input::Idle,
        args.request.firmware.clone(),
    ));
    let busy = Arc::new(AtomicBool::new(false));
    let mut failed_at: Option<Instant> = None;
    let mut served = false;
    while !stop.load(Ordering::Relaxed) {
        match bound.listener.accept() {
            Ok((stream, _)) => accept(stream, &busy, &host, &stop),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL);
            }
            Err(error) => return Err(error).context("accept a client"),
        }
        let source = host.source();
        if let Source::Live(live) = &*source
            && let Some(text) = live.failed()
        {
            if host.idle_started {
                // No client reads the failure: the server is idle again (a client that does gets the `Error` first).
                if !busy.load(Ordering::Relaxed) {
                    eprintln!("machsim-server: {text}");
                    host.drop_to_idle();
                }
                continue;
            }
            // A client gets the `Error` first (one that connects within the grace period too), then the server ends.
            let since = *failed_at.get_or_insert_with(Instant::now);
            served |= busy.load(Ordering::Relaxed);
            if since.elapsed() > FAILURE_GRACE || (served && !busy.load(Ordering::Relaxed)) {
                drop(source);
                release(host);
                anyhow::bail!("{text}");
            }
        }
    }
    release(host);
    Ok(())
}

/// Binds the sender ports, powers the controller on, and tells where a sender connects once the setup lines are answered.
fn start_sender(
    launch: Launch,
    wanted: &args::SenderPorts,
    request: setup::Request,
    setup: &Setup,
) -> Result<LiveSource> {
    let ports = machsim_firmware_io::Ports::bind(&machsim_firmware_io::PortsConfig {
        tcp: wanted.tcp,
        pty: wanted.pty,
    })?;
    if ports.network()
        && let Some(address) = ports.tcp()
    {
        eprintln!(
            "machsim-server: {}",
            machsim_firmware_io::network_warning(&address.to_string())
        );
    }
    // The first firmware starts now: a sender that connects to the bound port meanwhile waits for it.
    ports.starting();
    let live = LiveSource::new_sender(launch, request, setup, Arc::new(ports))?;
    if let Some(ports) = live.ports() {
        ports.announce(&mut std::io::stdout())?;
    }
    Ok(live)
}

/// Waits briefly for the sessions to end (they watch `stop`) and stops the live source's firmware before the process
/// exits, whether or not a session still holds the source.
fn release(host: Arc<Host>) {
    let end = Instant::now() + SESSION_GRACE;
    let source = host.source();
    // `source` and the host's own reference are the two that stay.
    while Arc::strong_count(&source) > 2 && Instant::now() < end {
        thread::sleep(ACCEPT_POLL);
    }
    // A session that is stuck (a client that does not read) still holds the source: the firmware is stopped anyway.
    source.shutdown();
}

/// The events of a recorded file, and the program it embeds.
pub(crate) fn load(path: &Path) -> Result<EventFile> {
    let file = std::fs::File::open(path)
        .with_context(|| format!("cannot read the event file {}", path.display()))?;
    let mut text = String::new();
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gz"))
    {
        flate2::read::GzDecoder::new(file).read_to_string(&mut text)
    } else {
        std::io::BufReader::new(file).read_to_string(&mut text)
    }
    .with_context(|| format!("cannot read the event file {}", path.display()))?;
    let file = parse_event_file(&text, ClockRate::GRBLHAL_SIM)
        .with_context(|| format!("{}", path.display()))?;
    anyhow::ensure!(
        !file.events.is_empty(),
        "{}: the event file has no events",
        path.display()
    );
    Ok(file)
}

/// Starts a session thread, or tells a second client that the server is busy.
fn accept(stream: UnixStream, busy: &Arc<AtomicBool>, host: &Arc<Host>, stop: &Arc<AtomicBool>) {
    if busy.swap(true, Ordering::AcqRel) {
        reject(stream);
        return;
    }
    let (busy, host, stop) = (Arc::clone(busy), Arc::clone(host), Arc::clone(stop));
    thread::spawn(move || {
        // A client that leaves or cannot be written to ends its session, never the server.
        drop(serve(stream, &host, &stop));
        busy.store(false, Ordering::Release);
    });
}

/// One client: its session on the source now, and again on the next one each time `Open` replaces the source.
fn serve(stream: UnixStream, host: &Host, stop: &AtomicBool) -> std::io::Result<()> {
    let mut conn = Conn::new(stream)?;
    let mut first = true;
    loop {
        let source = host.source();
        let outcome = match &*source {
            Source::Recorded(recorded) => session::recorded(&mut conn, recorded, stop, host, first),
            Source::Live(live) => live_session::live(&mut conn, live, stop, host, first),
            Source::Idle(idle) => idle::session(&mut conn, idle, stop, host, first),
        }?;
        first = false;
        if outcome == Outcome::Done {
            return Ok(());
        }
    }
}

fn reject(mut stream: UnixStream) {
    let line = encode_server(&ServerMessage::Error {
        code: ErrorCode::Busy,
        text: "another client is connected".to_owned(),
    });
    drop(stream.set_nonblocking(false));
    drop(stream.set_write_timeout(Some(Duration::from_secs(1))));
    drop(stream.write_all(format!("{line}\n").as_bytes()));
}
