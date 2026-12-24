//! A client's session of a recorded run: Hello, then the playback until the client leaves.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use machsim_core::playback::Playback;
use machsim_core::stream::ClientMessage;
use machsim_core::{FirmwareEvent, Ns, Program};

use crate::change::{self, Current, Run, bad_job, bad_message};
use crate::conn::{Conn, Inbound};
use crate::host::{Host, Outcome};
use crate::setup::Request;

/// One wall tick: 1/60 s.
const TICK: Duration = Duration::from_nanos(16_666_667);

/// A recorded run: its events, and the configuration and playback a new client starts with (the last good
/// `Configure`, `Reload` or job change changes them for later clients too).
pub struct Recorded {
    events: Vec<FirmwareEvent>,
    program: Option<Program>,
    current: Mutex<Current>,
}

impl Recorded {
    /// The recorded source of `file` on `setup`, paused at 0. The one load of the flag and of `Open`.
    ///
    /// # Errors
    /// The file cannot be read or does not fit the configuration.
    pub fn from_file(
        file: &std::path::Path,
        request: Request,
        setup: &crate::setup::Setup,
    ) -> anyhow::Result<Recorded> {
        let machsim_core::EventFile {
            program, events, ..
        } = crate::load(file)?;
        let playback = setup
            .recorded(&events, program.as_ref())
            .map_err(|error| anyhow::anyhow!("{}: {error}", file.display()))?;
        let mut request = request;
        request.saved.clone_from(&setup.saved);
        Ok(Recorded::new(events, program, request, playback))
    }

    pub fn new(
        events: Vec<FirmwareEvent>,
        program: Option<Program>,
        request: Request,
        playback: Playback,
    ) -> Recorded {
        Recorded {
            events,
            program,
            current: Mutex::new(Current { request, playback }),
        }
    }

    /// The request the next client starts with.
    pub fn request(&self) -> Request {
        self.current().request.clone()
    }

    fn current(&self) -> MutexGuard<'_, Current> {
        // A panicked holder leaves a whole value; reading on is better than a second panic.
        self.current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Plays a recorded run to one client; returns when it leaves, a write fails or `stop` is set.
pub fn recorded(
    conn: &mut Conn,
    source: &Recorded,
    stop: &AtomicBool,
    host: &Host,
    first: bool,
) -> std::io::Result<Outcome> {
    let mut playback = source.current().playback.clone();
    conn.send(&[playback.hello()])?;
    conn.send(&playback.program_messages())?;
    // A client that has gone ends the session at the next write; its queued control lines are still read first.
    if first {
        drop(conn.send_catalog());
    }
    conn.send(&playback.begin())?;
    let mut last = Instant::now();
    let mut next = last + TICK;
    while !stop.load(Ordering::Relaxed) {
        let wait = if playback.wants_immediate() {
            Duration::ZERO
        } else {
            next.saturating_duration_since(Instant::now())
        };
        match conn.inbox.recv_timeout(wait) {
            Ok(Inbound::Message(message @ ClientMessage::Open { .. })) => match host.open(&message)
            {
                Ok(()) => return Ok(Outcome::Switched),
                Err(out) => conn.send(&out)?,
            },
            Ok(Inbound::Message(ClientMessage::SaveSetup { name, replace })) => {
                conn.send(&crate::scenario::save(
                    &host.source().request(),
                    &name,
                    replace,
                ))?;
            }
            Ok(Inbound::Message(message)) if change::is_change(&message) => {
                let run = Run::Recorded {
                    events: &source.events,
                    program: source.program.as_ref(),
                };
                let out = change::change(&mut source.current(), &run, &message, &mut playback);
                conn.send(&out)?;
            }
            Ok(Inbound::Message(ClientMessage::Continue { tool: Some(tool) }))
                if playback.hold().is_some_and(|hold| hold.suggested.0 != tool)
                    && playback.check_tool(tool).is_ok() =>
            {
                let run = Run::Recorded {
                    events: &source.events,
                    program: source.program.as_ref(),
                };
                let out = change::mount(&mut source.current(), &run, tool, &mut playback);
                conn.send(&out)?;
            }
            Ok(Inbound::Message(message)) => conn.send(&playback.handle(&message))?,
            Ok(Inbound::Bad(text)) => conn.send(&[bad_message(text)])?,
            Ok(Inbound::BadJob(text)) => conn.send(&[bad_job(text)])?,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(Outcome::Done),
        }
        let now = Instant::now();
        if playback.wants_immediate() || now >= next {
            let wall = now.duration_since(last);
            last = now;
            next = now + TICK;
            // A wall delta of this tick is far below 2^64 ns.
            let nanos = u64::try_from(wall.as_nanos()).unwrap_or(u64::MAX);
            conn.send(&playback.advance(Ns(nanos)))?;
        }
    }
    Ok(Outcome::Done)
}
