//! One client's session: Hello, then the playback or the live feed until the client leaves.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use machsim_core::playback::Playback;
use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage};
use machsim_core::{FirmwareEvent, Ns, Program};

use crate::conn::{Conn, Inbound};
use crate::live::Live;
use crate::setup::{Request, Setup};

/// One wall tick: 1/60 s.
const TICK: Duration = Duration::from_nanos(16_666_667);
/// How often the live event list is looked at.
const LIVE_POLL: Duration = Duration::from_millis(20);

fn bad_message(text: String) -> ServerMessage {
    ServerMessage::Error {
        code: ErrorCode::BadMessage,
        text,
    }
}

/// A recorded run: its events, and the configuration and playback a new client starts with (the last good
/// `Configure` or `Reload` changes them for later clients too).
pub struct Recorded {
    events: Vec<FirmwareEvent>,
    program: Option<Program>,
    current: Mutex<(Request, Playback)>,
}

impl Recorded {
    pub fn new(
        events: Vec<FirmwareEvent>,
        program: Option<Program>,
        request: Request,
        playback: Playback,
    ) -> Recorded {
        Recorded {
            events,
            program,
            current: Mutex::new((request, playback)),
        }
    }

    fn current(&self) -> MutexGuard<'_, (Request, Playback)> {
        // A panicked holder leaves a whole value; reading on is better than a second panic.
        self.current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `Configure` or `Reload`: reads the files again; if all are valid, `playback` starts over paused at 0 with the
    /// same speed (`Hello`, `Reset`, the whole grid, `State`), else `Error config` and nothing changes.
    fn reconfigure(&self, message: &ClientMessage, playback: &mut Playback) -> Vec<ServerMessage> {
        let mut current = self.current();
        let mut request = current.0.clone();
        if let ClientMessage::Configure {
            machine,
            tools,
            material,
        } = message
        {
            let names = &mut request.names;
            for (name, slot) in [
                (machine, &mut names.machine),
                (tools, &mut names.tools),
                (material, &mut names.material),
            ] {
                if name.is_some() {
                    slot.clone_from(name);
                }
            }
        }
        let fresh = Setup::load(&request)
            .and_then(|setup| setup.recorded(&self.events, self.program.as_ref()));
        match fresh {
            Ok(mut fresh) => {
                *current = (request, fresh.clone());
                drop(fresh.handle(&ClientMessage::Speed {
                    factor: playback.speed(),
                }));
                let mut out = vec![fresh.hello()];
                out.extend(fresh.program_messages());
                out.extend(fresh.handle(&ClientMessage::Seek { at_ns: 0 }));
                *playback = fresh;
                out
            }
            Err(text) => vec![ServerMessage::Error {
                code: ErrorCode::Config,
                text,
            }],
        }
    }
}

/// Plays a recorded run to one client; returns when it leaves, a write fails or `stop` is set.
pub fn recorded(mut conn: Conn, source: &Recorded, stop: &AtomicBool) -> std::io::Result<()> {
    let mut playback = source.current().1.clone();
    conn.send(&[playback.hello()])?;
    conn.send(&playback.program_messages())?;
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
            Ok(Inbound::Message(
                message @ (ClientMessage::Configure { .. } | ClientMessage::Reload),
            )) => {
                let out = source.reconfigure(&message, &mut playback);
                conn.send(&out)?;
            }
            Ok(Inbound::Message(message)) => conn.send(&playback.handle(&message))?,
            Ok(Inbound::Bad(text)) => conn.send(&[bad_message(text)])?,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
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
    Ok(())
}

/// Follows a live run for one client: the path so far, then what the firmware does.
pub fn live(
    mut conn: Conn,
    mut playback: Playback,
    source: &Live,
    stop: &AtomicBool,
) -> std::io::Result<()> {
    conn.send(&[playback.hello()])?;
    conn.send(&playback.program_messages())?;
    let history = source.since(0);
    let mut taken = history.events.len();
    // A late client: `Reset`, the stock so far as one whole grid and a running tool change; the path so far follows.
    conn.send(&playback.late_join(&history.events))?;
    conn.send(&playback.begin())?;
    let mut ended = false;
    let mut update = history;
    while !stop.load(Ordering::Relaxed) {
        let fed = playback
            .push(&update.events)
            .map_err(std::io::Error::other)?;
        conn.send(&fed)?;
        if update.ended && !ended {
            ended = true;
            conn.send(&playback.end_live())?;
        }
        if let Some(text) = update.failed.take() {
            conn.send(&[ServerMessage::Error {
                code: ErrorCode::Failed,
                text,
            }])?;
            return Ok(());
        }
        match conn.inbox.recv_timeout(LIVE_POLL) {
            Ok(Inbound::Message(message)) => conn.send(&playback.handle(&message))?,
            Ok(Inbound::Bad(text)) => conn.send(&[bad_message(text)])?,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
        update = source.since(taken);
        taken += update.events.len();
    }
    Ok(())
}
