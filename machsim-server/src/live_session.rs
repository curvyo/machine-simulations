//! One client's session of a live run: Hello, then the job in Setup, the run after `Start`, and the end.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use machsim_core::ToolNumber;
use machsim_core::changer::Intervention;
use machsim_core::playback::Playback;
use machsim_core::stream::{ClientMessage, ErrorCode, HoldReason, LiveState, ServerMessage};
use machsim_firmware_io::HoldKind;

use crate::change::{bad_job, bad_message, is_change};
use crate::conn::{Conn, Inbound};
use crate::host::{Host, Outcome};
use crate::live::{HoldRecord, steps_of};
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
    /// The holds before this index are over for this client.
    holds_seen: usize,
    /// The holds before this index were over when the client joined: they are replayed for the tools they changed, and
    /// told nothing.
    replayed: usize,
    /// The hold at `holds_seen` was announced.
    announced: bool,
    /// The sender source: how many of the sender's messages this client has had, and whether it was told that a sender
    /// has written (`LiveState running`).
    sender_taken: usize,
    sender_running: bool,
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
        let Some(update) = source.since(self.taken, self.sender_taken) else {
            return (Vec::new(), None);
        };
        let mut out = Vec::new();
        // What the sender did comes first: a line is out before the hold it causes.
        if source.is_sender() {
            self.sender_taken = update.sender.end;
            out.extend(update.sender.messages.iter().cloned());
            if update.sender.wrote && !self.sender_running {
                self.sender_running = true;
                self.playback.set_live_state(LiveState::Running);
                out.push(self.live_state(LiveState::Running));
            }
        }
        let mut rest = update.events.as_slice();
        loop {
            // The events up to the next hold come first, then the hold, then what follows its release.
            let record = update.holds.get(self.holds_seen);
            let boundary = record.map(|record| record.at_events.saturating_sub(self.taken));
            let (now, later) = match boundary {
                Some(count) if count <= rest.len() => rest.split_at(count),
                _ => (rest, &[][..]),
            };
            match self.playback.push(now) {
                Ok(messages) => out.extend(messages),
                Err(error) => return (out, Some(error.to_string())),
            }
            self.taken += now.len();
            let (Some(record), Some(count)) = (record, boundary) else {
                break;
            };
            if count > rest.len() || !self.hold(record, update.ended, &mut out) {
                break;
            }
            rest = later;
        }
        if update.ended {
            out.extend(self.end());
        }
        (out, update.failed)
    }

    /// Tells the client about a hold and, once the customer has let it go, about what followed from that. True when the
    /// hold is over.
    fn hold(&mut self, record: &HoldRecord, ended: bool, out: &mut Vec<ServerMessage>) -> bool {
        if ended && record.release.is_none() {
            // The run was stopped at this hold: nothing is asked any more, and what the firmware wrote after it follows.
            self.holds_seen += 1;
            self.announced = false;
            return true;
        }
        let silent = self.holds_seen < self.replayed;
        if !self.announced && !silent {
            self.announced = true;
            let (reason, to, line) = match record.info.kind {
                HoldKind::ToolChange => (HoldReason::ToolChange, record.info.tool, true),
                HoldKind::ProgramPause => (HoldReason::ProgramPause, None, true),
                HoldKind::FeedHold => (HoldReason::FeedHold, None, false),
            };
            out.push(
                self.playback
                    .live_hold(reason, to, line.then_some(record.info.line)),
            );
            out.push(self.live_state(LiveState::Held));
            self.playback.set_live_state(LiveState::Held);
        }
        let Some(release) = &record.release else {
            return false;
        };
        self.playback.set_mounts(release.mounts.clone());
        if let (Some((job, jobs)), false) = (&release.job, silent) {
            self.playback.set_job(job.clone(), jobs.clone());
            out.push(ServerMessage::Job {
                job: job.clone(),
                jobs: jobs.clone(),
            });
        }
        if let Some(tool) = release.hand {
            out.extend(
                self.playback
                    .intervene(&Intervention::ByHand(ToolNumber(tool))),
            );
        }
        if !silent {
            out.push(self.live_state(LiveState::Running));
            self.playback.set_live_state(LiveState::Running);
        }
        self.holds_seen += 1;
        self.announced = false;
        true
    }

    /// `Continue`: the customer lets a hold go; what follows is sent at once.
    fn go_on(&mut self, source: &LiveSource, tool: Option<u32>) -> Vec<ServerMessage> {
        match source.continue_run(tool) {
            Err((code, text)) => error(code, &text),
            Ok(()) => self.feed(source).0,
        }
    }

    /// `Mount` (the sender source): the customer says which tool is mounted; a job that changes with it is sent now, the
    /// rest follows when the sender presses cycle start.
    fn mount(&mut self, source: &LiveSource, tool: u32) -> Vec<ServerMessage> {
        match source.mount(tool) {
            Err((code, text)) => error(code, &text),
            Ok(None) => Vec::new(),
            Ok(Some((job, jobs))) => {
                self.playback.set_job(job.clone(), jobs.clone());
                vec![ServerMessage::Job { job, jobs }]
            }
        }
    }

    /// `Start`: a fresh run for this client.
    fn start(&mut self, source: &LiveSource) -> Vec<ServerMessage> {
        match source.start() {
            Ok(playback) => {
                self.playback = playback;
                (self.taken, self.ended) = (0, false);
                (self.holds_seen, self.announced, self.replayed) = (0, false, 0);
                (self.sender_taken, self.sender_running) = (0, false);
                let mut out = self.playback.setup_messages();
                // The sender source is on and waits for a sender; a program run runs.
                let state = if source.is_sender() {
                    LiveState::Setup
                } else {
                    LiveState::Running
                };
                out.push(self.live_state(state));
                out
            }
            Err(StartError::Running) if source.is_sender() => {
                error(ErrorCode::Running, "the controller is on")
            }
            Err(StartError::Running) => error(ErrorCode::Running, "the run is already running"),
            Err(StartError::Failed(text)) => error(ErrorCode::Config, &text),
        }
    }

    /// `Stop`: the firmware is stopped, then what it did until then is sent, then the end.
    fn stop(&mut self, source: &LiveSource) -> Vec<ServerMessage> {
        if !source.stop() {
            let text = if source.is_sender() {
                "the controller is off"
            } else {
                "no run is running"
            };
            return error(ErrorCode::Unsupported, text);
        }
        let (mut out, _failure) = self.feed(source);
        out.extend(self.end());
        out
    }

    /// A message that changes the job.
    fn change(&mut self, source: &LiveSource, message: &ClientMessage) -> Vec<ServerMessage> {
        let saving = matches!(
            message,
            ClientMessage::SaveJob { .. }
                | ClientMessage::SaveTools { .. }
                | ClientMessage::UseTools
                | ClientMessage::ForgetTools
        );
        let what = if matches!(
            message,
            ClientMessage::SetTools { .. }
                | ClientMessage::NewTools
                | ClientMessage::SetSlots { .. }
        ) {
            "tools"
        } else {
            "job"
        };
        let state = source.state();
        if !saving && matches!(state, LiveState::Running | LiveState::Held) {
            return error(
                ErrorCode::Running,
                &format!("stop the run to change the {what}"),
            );
        }
        if !saving && source.is_sender() && state == LiveState::Ended {
            return error(
                ErrorCode::Running,
                &format!("turn the controller on to change the {what}"),
            );
        }
        let mut out = source.change(message, &mut self.playback);
        if matches!(out.first(), Some(ServerMessage::Hello { .. })) {
            (self.taken, self.ended) = (0, false);
            (self.holds_seen, self.announced, self.replayed) = (0, false, 0);
            (self.sender_taken, self.sender_running) = (0, false);
            out.push(self.live_state(LiveState::Setup));
        }
        out
    }
}

/// Follows a live run for one client; returns when it leaves, a write fails, it is too far behind (it is told and cut off,
/// see [`crate::outbox`]) or `stop` is set. The run itself never waits for the client.
pub fn live(
    conn: &mut Conn,
    source: &LiveSource,
    stop: &AtomicBool,
    host: &Host,
    first: bool,
) -> std::io::Result<Outcome> {
    let mut attach = source.attach();
    // What this client joins is the run as it is: the holds that are over are replayed without a word (the tools they
    // changed and the mounts they made count), the one that is open is announced.
    let replayed = attach.history.as_ref().map_or(0, |update| {
        update
            .holds
            .iter()
            .take_while(|record| record.release.is_some())
            .count()
    });
    if attach.history.is_some() {
        attach.playback.set_mounts(attach.start_mounts.clone());
    }
    let mut follow = Follow {
        playback: attach.playback,
        taken: 0,
        ended: false,
        holds_seen: 0,
        replayed,
        announced: false,
        sender_taken: attach.sender.as_ref().map_or(0, |update| update.end),
        sender_running: attach.sender.as_ref().is_some_and(|update| update.wrote),
    };
    conn.send(&[follow.playback.hello()])?;
    conn.send(&follow.playback.program_messages())?;
    // A client that has gone ends the session at the next write; its queued control lines are still read first.
    if first {
        drop(conn.send_catalog());
    }
    if let Some(history) = attach.history {
        // A late client: `Reset`, the stock so far as one whole grid and a running tool change; the path so far follows.
        conn.send(
            &follow
                .playback
                .late_join_with(&history.events, &steps_of(&history.holds)),
        )?;
    }
    if let Some(sender) = attach.sender {
        // The lines so far, after the `Reset` of the late join (a client empties its log at a `Reset`).
        conn.send(&sender.messages)?;
    }
    // A client that has gone already (it pressed Start and left) still has its queued control lines read below.
    drop(conn.send(&follow.playback.begin()));
    if !first {
        // A setup that `Open` made says where the live run stands, as a `Start` does (spec s9ke criterion 18).
        drop(conn.send(&[follow.live_state(source.state())]));
    }
    while !stop.load(Ordering::Relaxed) {
        let (out, failure) = follow.feed(source);
        conn.send_live(&out)?;
        if let Some(text) = failure {
            conn.send_live(&[ServerMessage::Error {
                code: ErrorCode::Failed,
                text,
            }])?;
            // A server that was started idle has no run again and says so; one started with a run ends (main).
            return Ok(if host.drop_to_idle() {
                Outcome::Switched
            } else {
                Outcome::Done
            });
        }
        match conn.inbox.recv_timeout(LIVE_POLL) {
            Ok(Inbound::Message(message @ ClientMessage::Open { .. })) => {
                // `Open` while the run runs or holds is refused by `host.open`.
                match host.open(&message) {
                    Ok(()) => return Ok(Outcome::Switched),
                    Err(out) => conn.send_live(&out)?,
                }
            }
            Ok(Inbound::Message(ClientMessage::Start)) => conn.send_live(&follow.start(source))?,
            Ok(Inbound::Message(ClientMessage::Stop)) => conn.send_live(&follow.stop(source))?,
            Ok(Inbound::Message(ClientMessage::Continue { tool })) => {
                conn.send_live(&follow.go_on(source, tool))?;
            }
            Ok(Inbound::Message(ClientMessage::Mount { tool })) => {
                conn.send_live(&follow.mount(source, tool))?;
            }
            Ok(Inbound::Message(ClientMessage::SaveSetup { name, replace })) => {
                conn.send_live(&crate::scenario::save(
                    &host.source().request(),
                    &name,
                    replace,
                ))?;
            }
            Ok(Inbound::Message(message)) if is_change(&message) => {
                conn.send_live(&follow.change(source, &message))?;
            }
            Ok(Inbound::Message(message)) => conn.send_live(&follow.playback.handle(&message))?,
            Ok(Inbound::Bad(text)) => conn.send_live(&[bad_message(text)])?,
            Ok(Inbound::BadJob(text)) => conn.send_live(&[bad_job(text)])?,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(Outcome::Done),
        }
    }
    Ok(Outcome::Done)
}
