//! One client's session of a live run: Hello, then the job in Setup, the run after `Start`, and the end.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use machsim_core::playback::Playback;
use machsim_core::stream::{ClientMessage, ErrorCode, LiveState, ServerMessage};

use crate::change::{bad_job, bad_message, is_change};
use crate::conn::{Conn, Inbound};
use crate::live_source::{LiveSource, StartError};

/// How often the live event list is looked at.
const LIVE_POLL: Duration = Duration::from_millis(20);

fn error(code: ErrorCode, text: &str) -> Vec<ServerMessage> {
    vec![ServerMessage::Error {
        code,
        text: text.to_owned(),
    }]
}

/// The client's view of the run it follows: the playback, how many events it has seen, whether it was told the end.
struct Follow {
    playback: Playback,
    taken: usize,
    ended: bool,
}

impl Follow {
    fn live_state(&self, state: LiveState) -> ServerMessage {
        ServerMessage::LiveState {
            at_ns: self.playback.now(),
            state,
        }
    }

    /// The run has ended: tell the client once.
    fn end(&mut self) -> Vec<ServerMessage> {
        if self.ended {
            return Vec::new();
        }
        self.ended = true;
        self.playback.set_live_state(LiveState::Ended);
        let mut out = vec![self.live_state(LiveState::Ended)];
        out.extend(self.playback.end_live());
        out
    }

    /// New events of the run and its end, and the failure text when the run failed: the messages come first, as they
    /// were produced before the failure, and the `Error` follows them.
    fn feed(&mut self, source: &LiveSource) -> (Vec<ServerMessage>, Option<String>) {
        let Some(update) = source.since(self.taken) else {
            return (Vec::new(), None);
        };
        let mut out = match self.playback.push(&update.events) {
            Ok(out) => out,
            Err(error) => return (Vec::new(), Some(error.to_string())),
        };
        self.taken += update.events.len();
        if update.ended {
            out.extend(self.end());
        }
        (out, update.failed)
    }

    /// `Start`: a fresh run for this client.
    fn start(&mut self, source: &LiveSource) -> Vec<ServerMessage> {
        match source.start() {
            Ok(playback) => {
                self.playback = playback;
                (self.taken, self.ended) = (0, false);
                let mut out = self.playback.setup_messages();
                out.push(self.live_state(LiveState::Running));
                out
            }
            Err(StartError::Running) => error(ErrorCode::Running, "the run is already running"),
            Err(StartError::Failed(text)) => error(ErrorCode::Config, &text),
        }
    }

    /// `Stop`: the firmware is stopped, then what it did until then is sent, then the end.
    fn stop(&mut self, source: &LiveSource) -> Vec<ServerMessage> {
        if !source.stop() {
            return error(ErrorCode::Unsupported, "no run is running");
        }
        let (mut out, _failure) = self.feed(source);
        out.extend(self.end());
        out
    }

    /// A message that changes the job.
    fn change(&mut self, source: &LiveSource, message: &ClientMessage) -> Vec<ServerMessage> {
        let saving = matches!(message, ClientMessage::SaveJob { .. });
        if !saving && source.state() == LiveState::Running {
            return error(ErrorCode::Running, "stop the run to change the job");
        }
        let mut out = source.change(message, &mut self.playback);
        if matches!(out.first(), Some(ServerMessage::Hello { .. })) {
            (self.taken, self.ended) = (0, false);
            out.push(self.live_state(LiveState::Setup));
        }
        out
    }
}

/// Follows a live run for one client; returns when it leaves, a write fails or `stop` is set.
pub fn live(mut conn: Conn, source: &LiveSource, stop: &AtomicBool) -> std::io::Result<()> {
    let attach = source.attach();
    let mut follow = Follow {
        playback: attach.playback,
        taken: 0,
        ended: false,
    };
    conn.send(&[follow.playback.hello()])?;
    conn.send(&follow.playback.program_messages())?;
    if let Some(history) = attach.history {
        // A late client: `Reset`, the stock so far as one whole grid and a running tool change; the path so far follows.
        conn.send(&follow.playback.late_join(&history.events))?;
    }
    conn.send(&follow.playback.begin())?;
    while !stop.load(Ordering::Relaxed) {
        let (out, failure) = follow.feed(source);
        conn.send(&out)?;
        if let Some(text) = failure {
            conn.send(&[ServerMessage::Error {
                code: ErrorCode::Failed,
                text,
            }])?;
            return Ok(());
        }
        match conn.inbox.recv_timeout(LIVE_POLL) {
            Ok(Inbound::Message(ClientMessage::Start)) => conn.send(&follow.start(source))?,
            Ok(Inbound::Message(ClientMessage::Stop)) => conn.send(&follow.stop(source))?,
            Ok(Inbound::Message(message)) if is_change(&message) => {
                conn.send(&follow.change(source, &message))?;
            }
            Ok(Inbound::Message(message)) => conn.send(&follow.playback.handle(&message))?,
            Ok(Inbound::Bad(text)) => conn.send(&[bad_message(text)])?,
            Ok(Inbound::BadJob(text)) => conn.send(&[bad_job(text)])?,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
    Ok(())
}
