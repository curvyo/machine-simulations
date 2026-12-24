//! The lines waiting for one client, written to its socket by a thread of their own, so that nothing but the client's own
//! session ever waits for the client.
//!
//! The rule (spec b9zd, note of 2026-12-24): the firmware run and the sender's replies never wait for a stream client.
//! What a client has not taken is held here, bounded: past [`Limits::soft`] a `Position` that follows a `Position` replaces
//! it (latest wins); every other message stays in order; past [`Limits::hard`] the held lines are dropped, the client is
//! sent one `Error` and the connection is closed once it has taken what is in the socket, and the client reconnects to get a
//! fresh snapshot (what `attach` gives every new client). A client that takes nothing for [`Limits::stall`] after its
//! session has ended is dropped.

use std::collections::VecDeque;
use std::io::{self, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use machsim_core::stream::{ErrorCode, ServerMessage, encode_server};

/// How long one write waits before the writer looks at the state again.
const WRITE_POLL: Duration = Duration::from_millis(100);

/// What an outbox holds at most, in bytes of lines, and how long a closing connection waits for a client.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    /// From here on a `Position` after a `Position` replaces it, and a message that must arrive in full waits (`send`).
    pub(crate) soft: usize,
    /// A batch that comes when more than this is held finds the client too far behind: it gets an `Error` and the connection
    /// is closed.
    pub(crate) hard: usize,
    /// A closing connection (or one that waits for room) is dropped when the client takes nothing for this long.
    pub(crate) stall: Duration,
}

/// The limits of a server: a client may be about half a minute of positions behind, and about 8 MiB of other messages.
pub(crate) const LIMITS: Limits = Limits {
    soft: 256 * 1024,
    hard: 8 * 1024 * 1024,
    stall: Duration::from_secs(5),
};

struct Line {
    text: String,
    position: bool,
}

#[derive(Default)]
struct State {
    lines: VecDeque<Line>,
    bytes: usize,
    /// No more lines come: write what is held and end.
    finishing: bool,
    /// The client is too far behind: the held lines were replaced by the `Error`; nothing more is taken.
    overflowed: bool,
    /// A write failed (the client is gone).
    failed: bool,
}

struct Shared {
    state: Mutex<State>,
    /// The writer waits here for lines; a session waits here for room.
    changed: Condvar,
    limits: Limits,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        // A panicked holder leaves a whole value; reading on is better than a second panic.
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The queue of one connection and the thread that writes it.
pub(crate) struct Outbox {
    shared: Arc<Shared>,
    writer: Option<JoinHandle<()>>,
}

fn broken() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "the client is gone")
}

fn too_slow() -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        "the client does not take the stream fast enough",
    )
}

impl Outbox {
    pub(crate) fn new(stream: UnixStream, limits: Limits) -> io::Result<Outbox> {
        stream.set_write_timeout(Some(WRITE_POLL))?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            limits,
        });
        let writer = {
            let shared = Arc::clone(&shared);
            thread::spawn(move || write_lines(stream, &shared))
        };
        Ok(Outbox {
            shared,
            writer: Some(writer),
        })
    }

    /// Queues the messages once there is room (below [`Limits::soft`]): for what a client must have in full and at its
    /// own pace (the start of a session, a recorded run). Waits at most [`Limits::stall`] for room.
    pub(crate) fn send(&self, messages: &[ServerMessage]) -> io::Result<()> {
        if messages.is_empty() {
            return Ok(());
        }
        let limits = self.shared.limits;
        let mut state = self.shared.state();
        let mut waited = Instant::now();
        let mut seen = state.bytes;
        while state.bytes >= limits.soft && !state.failed && !state.overflowed {
            let (next, _) = self
                .shared
                .changed
                .wait_timeout(state, WRITE_POLL)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state = next;
            if state.bytes < seen {
                (seen, waited) = (state.bytes, Instant::now());
            } else if waited.elapsed() >= limits.stall {
                return Err(too_slow());
            }
        }
        Self::push(&mut state, messages, false, limits)?;
        drop(state);
        self.shared.changed.notify_all();
        Ok(())
    }

    /// Queues the messages without ever waiting: for a live run, which must not depend on how fast a client reads.
    /// `Position`s are coalesced past the soft limit; past the hard limit the client is told and cut off, and this and
    /// every later call returns an error.
    pub(crate) fn send_live(&self, messages: &[ServerMessage]) -> io::Result<()> {
        let mut state = self.shared.state();
        let result = Self::push(&mut state, messages, true, self.shared.limits);
        drop(state);
        self.shared.changed.notify_all();
        result
    }

    fn push(
        state: &mut State,
        messages: &[ServerMessage],
        coalesce: bool,
        limits: Limits,
    ) -> io::Result<()> {
        // Nothing to say is no failure: a client that has gone still has its queued control lines read by the session.
        if messages.is_empty() {
            return Ok(());
        }
        if state.failed {
            return Err(broken());
        }
        if state.overflowed {
            return Err(too_slow());
        }
        // A batch is what the run produced in one look (a whole program at once on a fast stand-in): it is never "too far
        // behind" by itself, what is held when it arrives is what the bound is for.
        let behind = state.bytes > limits.hard;
        for message in messages {
            let position = matches!(message, ServerMessage::Position { .. });
            let mut text = encode_server(message);
            text.push('\n');
            if coalesce
                && position
                && state.bytes >= limits.soft
                && let Some(last) = state.lines.back_mut()
                && last.position
            {
                state.bytes = state.bytes - last.text.len() + text.len();
                last.text = text;
                continue;
            }
            state.bytes += text.len();
            state.lines.push_back(Line { text, position });
            if coalesce && behind {
                let error = ServerMessage::Error {
                    code: ErrorCode::Failed,
                    text: "the client reads the stream too slowly and was disconnected; reconnect to get the run as it \
                           is now"
                        .to_owned(),
                };
                let mut text = encode_server(&error);
                text.push('\n');
                state.lines.clear();
                state.bytes = text.len();
                state.lines.push_back(Line {
                    text,
                    position: false,
                });
                state.overflowed = true;
                state.finishing = true;
                return Err(too_slow());
            }
        }
        Ok(())
    }

    /// The bytes held now.
    #[cfg(test)]
    fn held(&self) -> usize {
        self.shared.state().bytes
    }
}

impl Drop for Outbox {
    /// What is held is written first, as a client expects of a session that ends; a client that takes nothing for
    /// [`Limits::stall`] does not keep the server. A cut-off client is not waited for.
    fn drop(&mut self) {
        let overflowed = {
            let mut state = self.shared.state();
            state.finishing = true;
            state.overflowed
        };
        self.shared.changed.notify_all();
        if let Some(writer) = self.writer.take()
            && !overflowed
        {
            drop(writer.join());
        }
    }
}

/// The writer thread: the lines in order, whole, until the outbox is finished and empty, or the client is gone.
fn write_lines(mut stream: UnixStream, shared: &Shared) {
    loop {
        let line = {
            let mut state = shared.state();
            loop {
                if let Some(line) = state.lines.pop_front() {
                    state.bytes -= line.text.len();
                    break Some(line);
                }
                if state.finishing {
                    break None;
                }
                state = shared
                    .changed
                    .wait(state)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };
        let Some(line) = line else { break };
        shared.changed.notify_all();
        if write_all(&mut stream, line.text.as_bytes(), shared).is_err() {
            shared.state().failed = true;
            shared.changed.notify_all();
            break;
        }
    }
    drop(stream.flush());
    // The end of the stream: a client that was cut off sees it after the `Error`, and the reader thread of the
    // connection ends with it.
    drop(stream.shutdown(Shutdown::Both));
}

/// Writes all of `bytes`. A client that does not read is waited for as long as the connection is open or the client was cut
/// off (its writer thread holds one line and the `Error`, until it reads or leaves); once the session has ended it has
/// [`Limits::stall`] to take something.
fn write_all(stream: &mut UnixStream, mut bytes: &[u8], shared: &Shared) -> io::Result<()> {
    let mut stalled = Instant::now();
    while !bytes.is_empty() {
        match stream.write(bytes) {
            Ok(0) => return Err(broken()),
            Ok(written) => {
                bytes = bytes.get(written..).unwrap_or_default();
                stalled = Instant::now();
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                // A cut-off client is waited for: it holds one line, and the `Error` is for when it reads again.
                let (finishing, cut_off) = {
                    let state = shared.state();
                    (state.finishing, state.overflowed)
                };
                if finishing && !cut_off && stalled.elapsed() >= shared.limits.stall {
                    return Err(too_slow());
                }
                if !finishing {
                    stalled = Instant::now();
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};

    use machsim_core::{Mm, Ns};

    use super::*;

    const SMALL: Limits = Limits {
        soft: 2_000,
        hard: 20_000,
        stall: Duration::from_millis(300),
    };

    fn pair(limits: Limits) -> (Outbox, UnixStream) {
        let (server, client) = UnixStream::pair().unwrap();
        (Outbox::new(server, limits).unwrap(), client)
    }

    fn position(at: u64) -> ServerMessage {
        ServerMessage::Position {
            at_ns: Ns(at),
            x: Mm(f64::from(u32::try_from(at).unwrap())),
            y: Mm(0.0),
            z: Mm(0.0),
        }
    }

    fn other(n: u64) -> ServerMessage {
        ServerMessage::LiveState {
            at_ns: Ns(n),
            state: machsim_core::stream::LiveState::Running,
        }
    }

    /// Starts reading the client's side (a client that did not read until now); the lines come when the stream ends.
    fn start_reading(client: UnixStream) -> JoinHandle<Vec<String>> {
        thread::spawn(move || BufReader::new(client).lines().map(Result::unwrap).collect())
    }

    #[test]
    fn a_client_that_reads_gets_every_line_in_order_and_unchanged() {
        let (outbox, client) = pair(Limits {
            hard: 10_000_000,
            ..SMALL
        });
        let mut sent = Vec::new();
        for n in 0..300 {
            let batch = [position(n), other(n)];
            sent.extend(batch.iter().map(encode_server));
            outbox.send_live(&batch).unwrap();
        }
        let reading = start_reading(client);
        drop(outbox);
        assert_eq!(reading.join().unwrap(), sent);
    }

    #[test]
    fn a_client_that_does_not_read_costs_bounded_memory_and_keeps_the_latest_position() {
        let (outbox, client) = pair(SMALL);
        let mut others = 0;
        for n in 0..5_000 {
            outbox.send_live(&[position(n)]).unwrap();
            if n % 500 == 0 {
                outbox.send_live(&[other(n)]).unwrap();
                others += 1;
            }
            // Never more than the soft limit and one line, whatever the client does (the socket buffer holds the rest).
            assert!(outbox.held() < SMALL.soft + 1_000, "{}", outbox.held());
        }
        let reading = start_reading(client);
        drop(outbox);
        let lines = reading.join().unwrap();
        let kept: Vec<_> = lines
            .iter()
            .filter(|line| !line.contains("\"Position\""))
            .collect();
        assert_eq!(kept.len(), others, "every other message stays");
        assert_eq!(lines.last(), Some(&encode_server(&position(4_999))));
        assert!(lines.len() < 5_000, "positions were coalesced");
    }

    #[test]
    fn a_client_too_far_behind_gets_one_error_and_the_end() {
        let (outbox, client) = pair(SMALL);
        let mut result = Ok(());
        for n in 0..100_000 {
            result = outbox.send_live(&[other(n)]);
            if result.is_err() {
                break;
            }
            assert!(outbox.held() <= SMALL.hard + 200, "{}", outbox.held());
        }
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(
            outbox.send_live(&[other(0)]).is_err(),
            "nothing is taken any more"
        );
        let reading = start_reading(client);
        drop(outbox);
        let lines = reading.join().unwrap();
        let last = lines.last().unwrap();
        assert!(
            last.contains("\"Error\"") && last.contains("reconnect"),
            "{last}"
        );
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.contains("\"Error\""))
                .count(),
            1
        );
    }

    #[test]
    fn a_session_that_waits_for_room_gives_up_on_a_client_that_takes_nothing() {
        let (outbox, _client) = pair(SMALL);
        let mut result = Ok(());
        for n in 0..100_000 {
            result = outbox.send(&[other(n)]);
            if result.is_err() {
                break;
            }
        }
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn a_client_that_has_gone_fails_the_next_message_but_not_an_empty_one() {
        let (outbox, client) = pair(SMALL);
        drop(client);
        let end = Instant::now() + Duration::from_secs(5);
        while outbox.send_live(&[other(0)]).is_ok() {
            assert!(Instant::now() < end, "the write never failed");
            thread::sleep(Duration::from_millis(5));
        }
        // The session still reads the control lines the client queued before it left.
        assert!(outbox.send_live(&[]).is_ok());
        assert!(outbox.send(&[]).is_ok());
    }
}
