//! One client's session: Hello, then the playback or the live feed until the client leaves.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use machsim_core::Ns;
use machsim_core::playback::Playback;
use machsim_core::stream::{ErrorCode, ServerMessage};

use crate::conn::{Conn, Inbound};
use crate::live::Live;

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

/// Plays a recorded run to one client; returns when it leaves, a write fails or `stop` is set.
pub fn recorded(mut conn: Conn, mut playback: Playback, stop: &AtomicBool) -> std::io::Result<()> {
    conn.send(&[playback.hello()])?;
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
    let history = source.since(0);
    let mut taken = history.events.len();
    if let Some(last) = history.events.last() {
        // A late client: the path so far follows, and the stock so far comes as one whole grid.
        conn.send(&[ServerMessage::Reset { at_ns: last.at() }])?;
        conn.send(&playback.catch_up_stock(&history.events))?;
    }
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
