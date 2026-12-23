//! Answers the client's control messages, moving the clock of a recorded run.

use crate::Ns;
use crate::stream::{ClientMessage, ErrorCode, ServerMessage, SpeedFactor};

use super::run::running_change;
use super::{Last, MAX_CHUNK_NS, Playback, SAMPLE_NS};
use crate::lines;

/// The highest line number the firmware takes (grblHAL's `MAX_LINE_NUMBER`).
const MAX_LINE: u32 = 10_000_000;

impl Playback {
    /// The first messages after `Hello`: `State` (recorded runs only) and `Position` at 0.
    pub fn begin(&mut self) -> Vec<ServerMessage> {
        let mut out = if self.live {
            Vec::new()
        } else {
            vec![self.state_message()]
        };
        if self.sends_lines() && !self.catching_up {
            out.push(self.line_message(Ns(0)));
        }
        out.extend(self.start_tool_message());
        out.extend(self.homing.snapshot(Ns(0)));
        out.extend(self.run_to(Ns(0), true, Last::Always));
        out
    }

    /// Whether the clock runs.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Playing at speed `max`: the caller should call [`Playback::advance`] again without waiting.
    #[must_use]
    pub fn wants_immediate(&self) -> bool {
        self.playing && self.speed == SpeedFactor::Max
    }

    pub(super) fn state_message(&self) -> ServerMessage {
        ServerMessage::State {
            playing: self.playing,
            speed: self.speed,
            at_ns: self.now,
        }
    }

    pub(super) fn error(code: ErrorCode, text: &str) -> Vec<ServerMessage> {
        vec![ServerMessage::Error {
            code,
            text: text.to_owned(),
        }]
    }

    /// Answers one control message.
    pub fn handle(&mut self, message: &ClientMessage) -> Vec<ServerMessage> {
        if self.idle {
            return Playback::error(ErrorCode::Unsupported, "no run is open; Open one first");
        }
        if self.live {
            let text = match message {
                ClientMessage::Configure { .. } | ClientMessage::Reload => {
                    "a live run keeps the configuration it started with"
                }
                ClientMessage::SetJob { .. } | ClientMessage::NewJob => {
                    "a live run keeps the job it started with"
                }
                ClientMessage::SetTools { .. }
                | ClientMessage::NewTools
                | ClientMessage::SaveTools { .. }
                | ClientMessage::UseTools
                | ClientMessage::ForgetTools
                | ClientMessage::SetSlots { .. } => {
                    "a live run keeps the tool library it started with"
                }
                _ => "a live run cannot be played, paused, sped up or searched",
            };
            return Playback::error(ErrorCode::Unsupported, text);
        }
        if let Some(out) = self.play_or_continue(message) {
            return out;
        }
        match message {
            ClientMessage::Play => {
                self.playing = !self.ended;
                vec![self.state_message()]
            }
            ClientMessage::Pause => {
                self.playing = false;
                vec![self.state_message()]
            }
            ClientMessage::Speed { factor } => {
                if let SpeedFactor::Factor(value) = factor
                    && !(value.is_finite() && *value > 0.0)
                {
                    return Playback::error(
                        ErrorCode::BadMessage,
                        "speed must be a positive number or \"max\"",
                    );
                }
                self.speed = *factor;
                vec![self.state_message()]
            }
            ClientMessage::Seek { at_ns } => match u64::try_from(*at_ns) {
                Ok(at) => self.seek(Ns(at)),
                Err(_) => Playback::error(ErrorCode::BadMessage, "seek time must not be negative"),
            },
            ClientMessage::SeekLine { line } => self.seek_line(*line),
            ClientMessage::Configure { .. }
            | ClientMessage::Reload
            | ClientMessage::SetJob { .. }
            | ClientMessage::SaveJob { .. }
            | ClientMessage::SetTools { .. }
            | ClientMessage::NewTools
            | ClientMessage::SaveTools { .. }
            | ClientMessage::UseTools
            | ClientMessage::ForgetTools
            | ClientMessage::SetSlots { .. }
            | ClientMessage::NewJob => Playback::error(
                ErrorCode::Unsupported,
                "the configuration and the job are changed by the server, not by the playback",
            ),
            ClientMessage::Start
            | ClientMessage::Stop
            | ClientMessage::Continue { .. }
            | ClientMessage::Mount { .. }
            | ClientMessage::SaveSetup { .. }
            | ClientMessage::Open { .. } => Playback::error(
                ErrorCode::Unsupported,
                "this run cannot be started or stopped; Open belongs to the server",
            ),
        }
    }

    /// `SeekLine`: the start of the line, or of the next line that moves.
    fn seek_line(&mut self, line: i64) -> Vec<ServerMessage> {
        if !lines::has_lines(&self.events) {
            return Playback::error(ErrorCode::Unsupported, "this run has no line markers");
        }
        let Ok(wanted) = u32::try_from(line) else {
            return Playback::error(ErrorCode::BadMessage, "line must not be negative");
        };
        if wanted > MAX_LINE {
            return Playback::error(ErrorCode::BadMessage, "line is beyond any program");
        }
        match lines::first_event_of(&self.events, wanted) {
            Some((at, _)) => self.seek(at),
            None => Playback::error(
                ErrorCode::NoMotion,
                &format!("no moving line at or after {wanted}"),
            ),
        }
    }

    /// Replays from 0 to `at` (clamped to the end) and sends the path with a `Reset` in front.
    pub(super) fn seek(&mut self, at: Ns) -> Vec<ServerMessage> {
        let target = at.min(self.duration());
        self.reset_holds(target);
        self.state = self.fresh_state();
        self.next = 0;
        self.now = Ns(0);
        self.sent = None;
        self.ended = false;
        self.change_next = 0;
        let mut out = vec![ServerMessage::Reset { at_ns: target }];
        out.extend(self.start_tool_message());
        if let Some(start) = &self.stock_start {
            let mut run = start.clone();
            let count = self.events.partition_point(|event| event.at() <= target);
            // invariant: a recorded run's events were checked against the machine when it was loaded.
            let _ = run.feed(&self.events[..count]);
            run.take_changes();
            self.stock = Some(run);
            self.stock_next = count;
            out.extend(self.full_grid(target));
        }
        out.extend(self.seek_laser(target));
        out.extend(self.seek_table(target));
        out.extend(self.reset_homing());
        self.quiet_lines = true;
        out.extend(self.run_to(Ns(0), false, Last::Always));
        if target > Ns(0) {
            out.extend(self.run_to(target, false, Last::Always));
        }
        self.quiet_lines = false;
        if self.sends_lines() {
            out.push(self.line_message(target));
        }
        out.extend(running_change(&self.changes, target));
        out.push(self.state_message());
        out
    }

    /// Lets `wall` nanoseconds of wall time pass: advances simulated time by `wall` times the
    /// speed (at `max` by a fixed chunk) while playing.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn advance(&mut self, wall: Ns) -> Vec<ServerMessage> {
        if !self.playing || self.live {
            return Vec::new();
        }
        let wanted = match self.speed {
            // Wall deltas are far below 2^53 ns; the product is positive, `as` saturates.
            SpeedFactor::Factor(factor) => Ns(self.now.0 + (wall.0 as f64 * factor).round() as u64),
            SpeedFactor::Max => Ns(self.now.0 / SAMPLE_NS * SAMPLE_NS + MAX_CHUNK_NS),
        };
        let duration = self.duration();
        let target = wanted.min(duration);
        let (target, hit) = self.cap_at_hold(target);
        let at_end = !hit && target >= duration;
        let last = if at_end || hit {
            Last::Always
        } else if self.speed == SpeedFactor::Max {
            Last::Skip
        } else if self
            .motion
            .is_some_and(|(first, last)| target >= first && self.now <= last)
        {
            // Slow motion stays smooth: one `Position` per tick even between two step pulses.
            Last::Always
        } else {
            Last::IfChanged
        };
        let mut out = self.run_to(target, true, last);
        if hit {
            self.reach_hold(&mut out);
            return out;
        }
        if at_end {
            self.ended = true;
            self.playing = false;
            out.push(ServerMessage::Ended { at_ns: duration });
        }
        out
    }
}
