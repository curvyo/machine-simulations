//! `machsim-server`: serves the machine state stream of a recorded or live run to one client at a time.

mod args;
mod conn;
mod live;
mod session;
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
use machsim_core::cut::ToolTable;
use machsim_core::playback::Playback;
use machsim_core::stock::Stock;
use machsim_core::stream::{ErrorCode, ServerMessage, encode_server};
use machsim_core::{ClockRate, Machine, Run, parse_events};

use crate::args::{Args, Input};
use crate::conn::Conn;
use crate::live::Live;

const ACCEPT_POLL: Duration = Duration::from_millis(20);
/// How long a failed live run may keep its client informed before the server exits.
const FAILURE_GRACE: Duration = Duration::from_secs(3);
/// How long the end of the server waits for its sessions to notice the stop.
const SESSION_GRACE: Duration = Duration::from_secs(2);

/// Where clients get their messages from.
enum Source {
    Recorded(Box<Playback>),
    /// The live source and the stock and tools every client's playback starts with.
    Live(Live, Option<Stock>, ToolTable),
}

fn main() -> ExitCode {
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

fn execute(args: &Args) -> Result<()> {
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        signal_hook::flag::register(signal, Arc::clone(&stop))
            .context("install signal handlers")?;
    }
    let path = args.socket.clone().unwrap_or_else(socket::default_path);
    // A recorded file is checked before the socket exists. A live run listens first, so that a firmware
    // that fails to start or exits early can still tell the client why.
    let (bound, source) = match &args.input {
        Input::Events(events) => {
            let playback = load(events)?.with_cutting(args.stock.clone(), args.tools.clone());
            (socket::bind(&path)?, Source::Recorded(Box::new(playback)))
        }
        Input::Live {
            gcode,
            firmware,
            speed,
        } => {
            let bound = socket::bind(&path)?;
            let live = Live::start(gcode, firmware.as_deref(), *speed, Arc::clone(&stop))?;
            (
                bound,
                Source::Live(live, args.stock.clone(), args.tools.clone()),
            )
        }
    };
    let busy = Arc::new(AtomicBool::new(false));
    let source = Arc::new(source);
    let mut failed_at: Option<Instant> = None;
    let mut served = false;
    while !stop.load(Ordering::Relaxed) {
        match bound.listener.accept() {
            Ok((stream, _)) => accept(stream, &busy, &source, &stop),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL);
            }
            Err(error) => return Err(error).context("accept a client"),
        }
        if let Source::Live(live, ..) = &*source
            && let Some(text) = live.since(usize::MAX).failed
        {
            // A client gets the `Error` first (one that connects within the grace period too), then the server ends.
            let since = *failed_at.get_or_insert_with(Instant::now);
            served |= busy.load(Ordering::Relaxed);
            if since.elapsed() > FAILURE_GRACE || (served && !busy.load(Ordering::Relaxed)) {
                release(source);
                anyhow::bail!("{text}");
            }
        }
    }
    release(source);
    Ok(())
}

/// Waits briefly for the sessions to end (they watch `stop`) and drops the source, so that a live source stops its
/// firmware before the process exits instead of leaving it running.
fn release(source: Arc<Source>) {
    let end = Instant::now() + SESSION_GRACE;
    while Arc::strong_count(&source) > 1 && Instant::now() < end {
        thread::sleep(ACCEPT_POLL);
    }
    drop(source);
}

/// The recorded file as a playback, paused at 0.
fn load(path: &Path) -> Result<Playback> {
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
    let events = parse_events(&text, ClockRate::GRBLHAL_SIM)
        .with_context(|| format!("{}", path.display()))?;
    anyhow::ensure!(
        !events.is_empty(),
        "{}: the event file has no events",
        path.display()
    );
    let run = Run::new(Machine::generic_3axis(), events)
        .with_context(|| format!("{}", path.display()))?;
    Playback::recorded(&run).with_context(|| format!("{}", path.display()))
}

/// Starts a session thread, or tells a second client that the server is busy.
fn accept(
    stream: UnixStream,
    busy: &Arc<AtomicBool>,
    source: &Arc<Source>,
    stop: &Arc<AtomicBool>,
) {
    if busy.swap(true, Ordering::AcqRel) {
        reject(stream);
        return;
    }
    let (busy, source, stop) = (Arc::clone(busy), Arc::clone(source), Arc::clone(stop));
    thread::spawn(move || {
        // A client that leaves or cannot be written to ends its session, never the server.
        drop(serve(stream, &source, &stop));
        busy.store(false, Ordering::Release);
    });
}

fn serve(stream: UnixStream, source: &Source, stop: &AtomicBool) -> std::io::Result<()> {
    let conn = Conn::new(stream)?;
    match source {
        Source::Recorded(playback) => session::recorded(conn, (**playback).clone(), stop),
        Source::Live(live, stock, tools) => {
            let playback =
                Playback::live(Machine::generic_3axis()).with_cutting(stock.clone(), tools.clone());
            session::live(conn, playback, live, stop)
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
