//! Bookkeeping of which line of which sender the firmware's next answer belongs to.

use std::collections::{HashMap, HashSet};
use std::net::TcpStream;
use std::time::Instant;

use machsim_core::dump::LineCounts;
use machsim_core::fault::Schedule;

use super::Sink;
use super::fed::Fed;
use super::points::{Marker, Points, marker_of};
use super::press::Press;
use super::wire::Wire;
use crate::activity::Activity;
use crate::query::{Capture, Hold};

/// Ctrl-F: the firmware shuts down cleanly once it is idle.
pub(super) const SHUTDOWN: u8 = 0x06;
pub(super) const SOFT_RESET: u8 = 0x18;

#[derive(Default)]
pub(crate) struct State {
    pub(super) next_id: u64,
    pub(super) owner: Option<u64>,
    pub(super) clients: HashMap<u64, Sink>,
    /// The senders that have written a byte (an idle connection is the first to make room).
    pub(super) written: HashSet<u64>,
    /// A Ctrl-F from a sender is dropped: its power belongs to whoever runs the firmware (the sender source of spec 2vw2).
    pub(super) refuse_shutdown: bool,
    pub(crate) machine: Option<String>,
    /// The position field (`MPos:...` or `WPos:...`) of the last status report: it changes while the machine moves.
    pub(crate) position: Option<String>,
    /// Free planner blocks of the last status report (`Bf:`), and the most any report showed: a machine that says `Idle`
    /// with blocks still queued has not started them yet.
    pub(crate) planner_free: Option<u32>,
    pub(crate) planner_most_free: u32,
    pub(super) shutdown_sent: bool,
    pub(super) senders_done: u32,
    /// Characters of the owner's current line (realtime characters and blanks do not count).
    pub(super) partial: usize,
    /// Answers still to be dropped: the firmware replies to the line we cancelled for a sender that left.
    pub(super) swallow: u32,
    /// Lines of the owner the firmware has not answered yet (every line end counts, blank lines too).
    pub(super) outstanding: u32,
    /// `?` the owner sent that no status report has answered yet. A firmware that answers status requests late (a homing
    /// cycle answers none until it ends) writes one report for all that came meanwhile, so a report the broker's own
    /// query takes is shared with the owner when this is not zero.
    pub(super) status_wanted: u32,
    /// The broker asked for a status report of its own (`?` of the wait for the end of a run): the next report is nobody's
    /// to read, unless the owner asked too.
    pub(super) silent_status: Option<Instant>,
    /// The senders a fault closed: what they still write is ignored, and a pty bridge opens a new pty for them.
    pub(super) faulted: HashSet<u64>,
    /// The last byte of the owner was a carriage return: a line feed right behind it ends nothing (grblHAL answers a
    /// CR LF pair once).
    pub(super) after_cr: bool,
    /// The owner's lines since the run began.
    pub(crate) counts: LineCounts,
    /// Whether the broker keeps the owner's next line back for its own queries (module `query`).
    pub(crate) hold: Hold,
    /// The owner's bytes kept back while `hold` is `Held`.
    pub(super) held: Vec<u8>,
    /// How many leading bytes of `held` are counted already (the lines of a sender that left during the hold).
    pub(super) held_counted: usize,
    /// The replies the broker's own query is waiting for.
    pub(crate) capture: Option<Capture>,
    /// What the sender did since power-on (spec 2vw2).
    pub(crate) activity: Activity,
    /// When a status report last came from the firmware, whoever asked for it.
    pub(crate) last_status: Option<Instant>,
    /// TCP senders by id, to disconnect them at power off.
    pub(super) closers: HashMap<u64, TcpStream>,
    /// The fault script of the run (spec kthx part B).
    pub(crate) faults: Schedule,
    /// What the fault stage remembers.
    pub(crate) wire: Wire,
    /// What the fault points and the delays of the run have in hand (spec kthx part D).
    pub(super) points: Points,
}

/// Realtime bytes (and Ctrl-F) go to the firmware at once even while the owner's lines are held back.
pub(super) fn is_realtime(byte: u8) -> bool {
    matches!(byte, b'?' | b'!' | b'~' | SOFT_RESET | SHUTDOWN) || byte >= 0x80
}

impl State {
    /// A new firmware run behind the same senders (spec kthx part C): the counts, the fault script and everything half
    /// done start again; who is connected, who owns the machine and what the senders did stay.
    pub(super) fn start_over(&mut self, faults: Schedule) {
        *self = State {
            next_id: self.next_id,
            owner: self.owner,
            clients: std::mem::take(&mut self.clients),
            written: std::mem::take(&mut self.written),
            refuse_shutdown: self.refuse_shutdown,
            senders_done: self.senders_done,
            activity: std::mem::take(&mut self.activity),
            closers: std::mem::take(&mut self.closers),
            faulted: std::mem::take(&mut self.faulted),
            // The restart that asked for this run is not over before `rearm` has returned.
            wire: self.wire.for_a_new_run(),
            faults,
            ..State::default()
        };
        self.activity.reset();
    }

    /// The last report says `Idle` with an empty planner, or an alarm: the firmware does nothing more of its own.
    pub(crate) fn at_rest(&self) -> bool {
        match self.machine.as_deref() {
            Some("Idle") => self
                .planner_free
                .is_none_or(|free| free >= self.planner_most_free),
            Some(state) => state.starts_with("Alarm"),
            None => false,
        }
    }

    /// What of the owner's `bytes` goes where now: all of it through the fault stage, or only the realtime bytes while
    /// lines are held, or only the realtime bytes while our soft reset waits for the firmware's welcome line.
    pub(super) fn owner_bytes(&mut self, bytes: &[u8]) -> Fed {
        let mut plain = Vec::with_capacity(bytes.len());
        for &byte in bytes {
            if self.wire.welcome_wait.is_some() {
                if byte == SOFT_RESET {
                    // The sender's own reset replaces ours.
                    self.wire.cancel_welcome();
                } else if !is_realtime(byte) {
                    self.wire.behind_reset.push(byte);
                    continue;
                }
            }
            plain.push(byte);
        }
        if self.hold != Hold::Held {
            let waited = self.wire.welcome_wait.is_some();
            let mut fed = self.count(&plain);
            if !waited && self.wire.welcome_wait.is_some() {
                // A line in this stretch started the wait (a `reset` or `input` fault): the bytes behind it were all kept back,
                // the realtime ones too. They go through the filter again as if they had come in a stretch of their own: a `?`
                // behind a line that waits for the machine to come to rest is answered at once, not when the line goes on.
                let rest = std::mem::take(&mut self.wire.behind_reset);
                fed.merge(self.owner_bytes(&rest));
            }
            return fed;
        }
        let mut fed = Fed::default();
        for byte in plain {
            if byte == SOFT_RESET {
                // What was held is dropped by the reset, as the firmware drops its own queue.
                self.held.clear();
                self.held_counted = 0;
            }
            if is_realtime(byte) {
                fed.merge(self.count(&[byte]));
            } else {
                self.held.push(byte);
            }
        }
        fed
    }

    /// Nothing of the owner's is on its way: no line unanswered, none half written, no reply to drop.
    pub(crate) fn is_quiet(&self) -> bool {
        self.swallow == 0
            && self.capture.is_none()
            && self.wire.welcome_wait.is_none()
            && (self.owner.is_none()
                || (self.outstanding == 0 && self.partial == 0 && !self.wire.owes_replies()))
    }
}

impl State {
    /// A complete line from the firmware: remembers the state word, hands a line the broker's query asked for to it,
    /// and counts the replies to the owner's lines. A line the query did not want, while it waits, is added to `out`
    /// (what of it was not forwarded yet).
    pub(super) fn line_done(&mut self, line: &[u8], sent: usize, out: &mut Vec<u8>) {
        let text = String::from_utf8_lossy(line);
        let text = text.trim_end();
        // A line of the tap (spec kthx part D) is for the broker only.
        if let Some(marker) = marker_of(text) {
            match marker {
                Marker::Ack => self.points.acks += 1,
                Marker::Fault(_) => self.points.markers.push(marker),
                // The answer to the `input` command of the line that waits: the line may go on (spec anjs part B).
                Marker::Pressed => {
                    if self.points.press.is_some_and(Press::is_sent) {
                        if let Some(wait) = self.wire.welcome_wait.as_mut().filter(|w| w.for_ack) {
                            wait.welcomed = true;
                        }
                        // The line goes on and may meet the next input fault at once: this one is kept apart.
                        self.points.pressed = self.points.press.take();
                        self.points.markers.push(Marker::Pressed);
                    }
                }
            }
            return;
        }
        if let Some(status) = text.strip_prefix('<') {
            let word: String = status
                .chars()
                .take_while(|c| !matches!(c, '|' | '>'))
                .collect();
            self.position = status
                .split('|')
                .find(|field| field.starts_with("MPos:") || field.starts_with("WPos:"))
                .map(str::to_owned);
            self.planner_free = status
                .split('|')
                .find_map(|field| field.strip_prefix("Bf:"))
                .and_then(|value| value.split(',').next())
                .and_then(|value| value.parse().ok());
            self.planner_most_free = self.planner_most_free.max(self.planner_free.unwrap_or(0));
            self.machine = Some(word);
            self.last_status = Some(Instant::now());
        }
        let mut taken = sent == 0
            && self
                .capture
                .as_mut()
                .is_some_and(|capture| capture.takes(text));
        if sent == 0 && !taken && self.silent_status.is_some() && text.starts_with('<') {
            self.silent_status = None;
            taken = true;
        }
        // One report answers every status request that came before it: the one the query took is the owner's `?` too.
        let shared_report = taken && text.starts_with('<') && self.status_wanted > 0;
        if text.starts_with('<') {
            self.status_wanted = 0;
        }
        let mut dropped = false;
        let mut garble = None;
        // Every reply the firmware writes is counted, whoever it is for; a delay waits for its number (spec kthx part D).
        let is_reply = text.starts_with("ok") || text.starts_with("error");
        let mine = is_reply && !taken && self.swallow == 0;
        if !taken && is_reply {
            if self.swallow > 0 {
                self.swallow -= 1;
                dropped = true;
            } else {
                self.outstanding = self.outstanding.saturating_sub(1);
                self.counts.answered += 1;
                self.activity.answered(text);
                garble = self.reply_came();
            }
        }
        // The lines of a reply nobody waits for any more (`$121=10.000` for the unfinished `$121` of a sender that
        // dropped) belong to that reply: they go with it, as its `ok` does.
        let content = text.starts_with('$') || (text.starts_with('[') && !text.starts_with("[MSG"));
        if !taken && self.swallow > 0 && content {
            dropped = true;
        }
        if text.starts_with("GrblHAL") || text.starts_with("Grbl ") {
            self.welcome_came();
        }
        // The line as the sender gets it: the reply a garble waits for is held back whole from its first byte
        // (`holds_for_garble`), so `sent` is 0 then.
        let outgoing = match garble {
            Some((index, garble)) if sent == 0 => self.garbled(index, garble, line),
            _ => line.get(sent..).unwrap_or_default().to_vec(),
        };
        let delayed = is_reply
            && self
                .points
                .reply_read((&outgoing, mine), out.len(), &mut self.faults);
        // What of the line was held back (while a capture waits or an answer is dropped) goes now, unless it was the
        // broker's own reply or the answer to drop. A delayed reply is held with what comes behind it until its timer is
        // over; the counts above are the sender's.
        if !delayed && ((!taken && !dropped) || shared_report) {
            out.extend(outgoing);
        }
        self.deliver_injections(out);
    }
}
