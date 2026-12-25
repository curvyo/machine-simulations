//! The sender's bytes on their way to the firmware: counts the lines and applies the fault script to them (spec kthx part
//! B, ADR kjrm). A fault changes what crosses the wire; the firmware is never emulated.

use std::collections::VecDeque;
use std::time::Instant;

use machsim_core::fault::{FaultKind, Garble};
use serde_json::json;

use super::fed::{Arm, Fed};
use super::state::{SOFT_RESET, State, is_realtime};

/// What happens to the bytes of the line in progress.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    /// To the firmware.
    #[default]
    Forward,
    /// Not forwarded (an `error` fault, or a `stuck` run).
    Withhold,
    /// The first `left` more bytes are forwarded, then the connection is closed.
    Drop { left: usize },
}

/// A reply the harness gives itself, after the replies of the lines the firmware still owes.
#[derive(Debug)]
struct Injection {
    /// Replies of the firmware that come first.
    ahead: u32,
    text: Vec<u8>,
}

/// A garble that waits for the reply of its line.
#[derive(Debug)]
pub(super) struct Armed {
    /// Replies of the firmware that come before the one of the line.
    ahead: u32,
    garble: Garble,
    /// The fault in the schedule.
    index: usize,
}

/// Our soft reset is on its way.
#[derive(Debug)]
pub(super) struct Wait {
    pub(super) since: Instant,
    /// The welcome line came (or, for a held `input` line, the tap answered): the sender's bytes may go on.
    pub(super) welcomed: bool,
    /// The wait is for the tap's `ack` of a pressed input (spec anjs part B), not for a welcome line.
    pub(super) for_ack: bool,
    /// How long the wait may take before the sender's bytes go on anyway.
    pub(super) limit: std::time::Duration,
}

impl Wait {
    /// Our soft reset is on its way: the welcome line ends the wait.
    pub(super) fn for_welcome() -> Wait {
        Wait {
            since: Instant::now(),
            welcomed: false,
            for_ack: false,
            limit: super::WELCOME_WAIT,
        }
    }

    /// An input is to be pressed before the line goes on: the tap's answer ends the wait. The tap waits for the machine to be
    /// at rest, so the limit is long (a move can take minutes of host time at a real-time speed).
    pub(super) fn for_input() -> Wait {
        Wait {
            since: Instant::now(),
            welcomed: false,
            for_ack: true,
            limit: super::INPUT_WAIT,
        }
    }
}

/// What the fault stage remembers between two stretches of bytes.
#[derive(Debug, Default)]
pub(crate) struct Wire {
    /// The number of the line in progress or the last one started: counted at its first byte, across reconnects.
    pub(super) seq: u64,
    mode: Mode,
    /// The reply an `error` fault gives for the line in progress.
    error_reply: Option<Vec<u8>>,
    /// A `garble` fault belongs to the line in progress.
    garble_here: Option<(usize, Garble)>,
    /// The line in progress was counted as started and forwarded when it began (a `drop`).
    counted_early: bool,
    /// A `delay` fault belongs to the line in progress: the fault and the delay.
    delay_here: Option<usize>,
    /// The carriage return that ended the last line was withheld: the line feed right behind it is too.
    cr_withheld: bool,
    /// A `stuck` fault swallows every line: the fault in the schedule and the lines swallowed so far.
    stuck: Option<(usize, u64)>,
    injections: VecDeque<Injection>,
    armed: VecDeque<Armed>,
    /// Our soft reset is on its way: the sender's lines wait for the firmware's welcome line.
    pub(super) welcome_wait: Option<Wait>,
    /// What the sender wrote while it waited.
    pub(super) behind_reset: Vec<u8>,
    /// A restart of the firmware is under way: what senders write is not for any firmware.
    pub(super) restarting: bool,
    /// The welcome lines the firmware has printed since the broker started (not reset with a run).
    pub(crate) welcomes: u64,
}

impl Wire {
    /// What stays when a new firmware run begins: the restart that asked for it is not over before `rearm` has returned,
    /// and the welcome lines are counted over all runs.
    pub(super) fn for_a_new_run(&self) -> Wire {
        Wire {
            restarting: self.restarting,
            welcomes: self.welcomes,
            ..Wire::default()
        }
    }
}

impl Wire {
    /// A sender's soft reset (or ours): the firmware drops its unanswered lines, so nothing is owed any more.
    fn reset(&mut self) {
        self.mode = Mode::Forward;
        self.error_reply = None;
        self.garble_here = None;
        self.counted_early = false;
        self.delay_here = None;
        self.cr_withheld = false;
        self.stuck = None;
        self.injections.clear();
        self.armed.clear();
    }

    /// The sender is gone: what it was owed is not delivered, a line it left half written is nobody's.
    pub(super) fn owner_left(&mut self) {
        self.mode = Mode::Forward;
        self.error_reply = None;
        self.garble_here = None;
        self.counted_early = false;
        self.delay_here = None;
        self.cr_withheld = false;
        self.injections.clear();
        self.armed.clear();
    }

    /// The firmware has seen the first bytes of the line in progress: an unfinished line then needs its end.
    pub(super) fn line_reached_firmware(&self) -> bool {
        self.mode != Mode::Withhold && self.stuck.is_none()
    }

    /// Replies the harness owes the sender or garbles still wait.
    pub(super) fn owes_replies(&self) -> bool {
        !self.injections.is_empty() || !self.armed.is_empty()
    }

    /// The next reply of the firmware is one a garble waits for: the line it ends must be held back whole.
    pub(super) fn holds_for_garble(&self) -> bool {
        self.armed.iter().any(|armed| armed.ahead == 0)
    }

    /// The next reply of the firmware is the one a garble of a fault point is for.
    pub(super) fn arm_garble_at_next_reply(&mut self, index: usize, garble: Garble) {
        self.armed.push_back(Armed {
            ahead: 0,
            garble,
            index,
        });
    }

    /// Our soft reset waits for the welcome line.
    pub(super) fn cancel_welcome(&mut self) {
        self.welcome_wait = None;
        self.behind_reset.clear();
    }
}

/// What a line's first byte starts.
enum Begin {
    /// The line goes on as its mode says.
    On,
    /// The connection is closed before any byte of the line (a `drop` of 0 bytes).
    Close,
    /// Our soft reset is sent; this byte and the rest wait for the welcome line.
    Wait,
}

impl State {
    /// Counts the owner's lines in `bytes`, applies the fault script, and says what goes where. Nothing is held back.
    pub(super) fn count(&mut self, bytes: &[u8]) -> Fed {
        let mut fed = Fed::default();
        for (at, &byte) in bytes.iter().enumerate() {
            if byte == SOFT_RESET {
                self.soft_reset();
                fed.send.push(byte);
            } else if byte == b'\n' || byte == b'\r' {
                if !self.line_end(byte, &mut fed) {
                    break;
                }
            } else {
                self.after_cr = false;
                self.wire.cr_withheld = false;
                if is_realtime(byte) {
                    if byte == b'~' {
                        // The cycle start ends the wait behind a door: the lines held there are answered now.
                        self.points.door_blocks = false;
                    }
                    self.activity.realtime(byte);
                    self.status_wanted += u32::from(byte == b'?');
                    fed.send.push(byte);
                } else if !self.text_byte(byte, &bytes[at..], &mut fed) {
                    break;
                }
            }
        }
        fed
    }

    /// The firmware drops the lines it has not answered and answers none of them; so does the fault stage.
    pub(super) fn soft_reset(&mut self) {
        self.outstanding = 0;
        self.swallow = 0;
        self.partial = 0;
        self.status_wanted = 0;
        self.after_cr = false;
        self.activity.realtime(SOFT_RESET);
        self.activity.reset();
        self.wire.reset();
        self.points.press = None;
        self.points.door_blocks = false;
    }

    /// One byte of a line's text; false when the rest of the stretch is not to be read (the connection closes, or the
    /// bytes wait behind our reset).
    fn text_byte(&mut self, byte: u8, rest: &[u8], fed: &mut Fed) -> bool {
        self.activity.text_byte(byte);
        let counted = byte > b' ' && byte < 0x80;
        if counted && self.partial == 0 {
            match self.begin_line(rest, fed) {
                Begin::On => {}
                Begin::Close => {
                    fed.close = true;
                    return false;
                }
                Begin::Wait => return false,
            }
        }
        if counted {
            self.partial += 1;
        }
        match self.wire.mode {
            Mode::Forward => fed.send.push(byte),
            Mode::Withhold => {}
            Mode::Drop { left } => {
                fed.send.push(byte);
                let left = left.saturating_sub(1);
                self.wire.mode = Mode::Drop { left };
                if left == 0 {
                    fed.close = true;
                    return false;
                }
            }
        }
        true
    }

    /// The first byte of a line that is not blank: its number, and the fault that waits for it. A fault of a fault point
    /// that waits for "the next line" (spec kthx part D) is that line's fault; it has fired already.
    fn begin_line(&mut self, rest: &[u8], fed: &mut Fed) -> Begin {
        self.wire.seq += 1;
        let line = self.wire.seq;
        self.wire.mode = if self.wire.stuck.is_some() {
            Mode::Withhold
        } else {
            Mode::Forward
        };
        if self.wire.stuck.is_some() {
            return Begin::On;
        }
        let (index, kind, fired) = if let Some(index) = self.points.next_line.pop_front() {
            match self.faults.get(index) {
                Some((fault, _)) => (index, fault.kind, true),
                None => return Begin::On,
            }
        } else if let Some((index, kind)) = self.faults.due_at_line(line) {
            (index, kind, false)
        } else {
            return Begin::On;
        };
        self.apply_at_line((index, kind, fired), line, rest, fed)
    }

    /// Marks the fault as fired at `line`, or only sets its detail when it fired at its fault point already.
    fn mark(&mut self, (index, fired): (usize, bool), line: u64, detail: serde_json::Value) {
        if fired {
            self.faults.set_detail(index, detail);
        } else {
            self.faults.fire(index, line, detail);
        }
    }

    fn apply_at_line(
        &mut self,
        (index, kind, fired): (usize, FaultKind, bool),
        line: u64,
        rest: &[u8],
        fed: &mut Fed,
    ) -> Begin {
        match kind {
            FaultKind::Error { code } => {
                let reply = format!("error:{code}");
                self.mark((index, fired), line, json!({ "replied": reply }));
                self.wire.error_reply = Some(format!("{reply}\r\n").into_bytes());
                self.wire.mode = Mode::Withhold;
            }
            FaultKind::Stuck => {
                self.mark((index, fired), line, json!({ "swallowed": 0 }));
                self.wire.stuck = Some((index, 0));
                self.wire.mode = Mode::Withhold;
            }
            FaultKind::Drop { bytes } => {
                self.mark((index, fired), line, json!({ "bytes": bytes }));
                self.counts.started += 1;
                self.counts.forwarded += u64::from(bytes > 0);
                self.wire.counted_early = true;
                if bytes == 0 {
                    return Begin::Close;
                }
                self.wire.mode = Mode::Drop { left: bytes };
            }
            FaultKind::Garble(garble) => {
                // The detail comes when the reply has been changed.
                self.mark((index, fired), line, json!({}));
                self.wire.garble_here = Some((index, garble));
            }
            FaultKind::Delay { ticks } => {
                self.mark(
                    (index, fired),
                    line,
                    json!({ "delay": machsim_core::fault::seconds_of(ticks) }),
                );
                self.wire.delay_here = Some(index);
            }
            FaultKind::Reset => {
                // This byte is read again when the firmware has reset: its number is then the same.
                self.wire.seq -= 1;
                self.mark((index, fired), line, json!({}));
                self.soft_reset();
                fed.send.push(SOFT_RESET);
                self.wire.welcome_wait = Some(Wait::for_welcome());
                self.wire.behind_reset = rest.to_vec();
                return Begin::Wait;
            }
            FaultKind::Input { pin, on, duration } => {
                self.mark(
                    (index, fired),
                    line,
                    crate::broker::points::input_detail(pin, on, duration),
                );
                // This byte is read again when the tap has pressed the input: its number is then the same. The line waits
                // for the replies of the lines before it, then for the machine to be at rest and the tap's answer.
                self.wire.seq -= 1;
                self.wire.welcome_wait = Some(Wait::for_input());
                self.wire.behind_reset = rest.to_vec();
                self.points.press = Some(super::points::Press::new(index, pin, on, duration));
                return Begin::Wait;
            }
        }
        Begin::On
    }

    /// A carriage return or line feed; false when the connection closes behind it.
    fn line_end(&mut self, byte: u8, fed: &mut Fed) -> bool {
        let line_feed_after_cr = byte == b'\n' && self.after_cr;
        self.after_cr = byte == b'\r';
        if line_feed_after_cr {
            // Half of a CR LF pair: it goes where the carriage return went.
            if !self.wire.cr_withheld {
                fed.send.push(byte);
            }
            self.wire.cr_withheld = false;
            return true;
        }
        let began = self.partial > 0;
        let mode = self.wire.mode;
        self.wire.cr_withheld =
            byte == b'\r' && (mode == Mode::Withhold || self.wire.stuck.is_some());
        self.activity.line_end();
        if began && !self.wire.counted_early {
            self.counts.started += 1;
            self.counts.forwarded += u64::from(mode != Mode::Withhold);
        }
        let swallowed = self.wire.stuck.is_some();
        if swallowed {
            self.swallow_line(began);
            self.end_of_line_state();
            return true;
        }
        match mode {
            Mode::Withhold => self.inject_error(),
            Mode::Forward | Mode::Drop { .. } => {
                self.arm_delay(fed);
                fed.send.push(byte);
                self.arm_garble();
                self.outstanding += 1;
            }
        }
        let closes = matches!(mode, Mode::Drop { .. });
        self.end_of_line_state();
        if closes {
            fed.close = true;
        }
        self.deliver_injections(&mut fed.reply);
        !closes
    }

    fn end_of_line_state(&mut self) {
        self.wire.delay_here = None;
        self.partial = 0;
        self.wire.mode = Mode::Forward;
        self.wire.counted_early = false;
        self.wire.error_reply = None;
        self.wire.garble_here = None;
    }

    /// A line a `stuck` fault swallowed.
    fn swallow_line(&mut self, began: bool) {
        if !began {
            return;
        }
        if let Some((index, swallowed)) = &mut self.wire.stuck {
            *swallowed += 1;
            let detail = json!({ "swallowed": *swallowed });
            self.faults.set_detail(*index, detail);
        }
    }

    /// The reply of an `error` fault goes after the replies the firmware still owes.
    fn inject_error(&mut self) {
        if let Some(text) = self.wire.error_reply.take() {
            self.wire.injections.push_back(Injection {
                ahead: self.outstanding,
                text,
            });
        }
    }

    /// A line that carries a `delay` fault ends: the tap is armed for its reply before the line end goes upstream.
    fn arm_delay(&mut self, fed: &mut Fed) {
        if let Some(index) = self.wire.delay_here.take() {
            let seq = self.delayed_reply_seq();
            fed.arms.push(Arm {
                offset: fed.send.len(),
                index,
                seq,
            });
            self.points.expect_delay(seq, index);
        }
    }

    /// The reply to the line that ended is the one a pending garble waits for.
    fn arm_garble(&mut self) {
        if let Some((index, garble)) = self.wire.garble_here.take() {
            self.wire.armed.push_back(Armed {
                ahead: self.outstanding,
                garble,
                index,
            });
        }
    }

    /// Moves the replies the harness gave itself, whose turn has come, to `out`.
    pub(super) fn deliver_injections(&mut self, out: &mut Vec<u8>) {
        while self
            .wire
            .injections
            .front()
            .is_some_and(|injection| injection.ahead == 0)
        {
            let Some(injection) = self.wire.injections.pop_front() else {
                break;
            };
            self.counts.answered += 1;
            self.activity
                .answered(String::from_utf8_lossy(&injection.text).trim_end());
            out.extend(injection.text);
        }
    }

    /// A reply of the firmware to a line of the owner came: the garble that waited for it (to apply) and the turn of
    /// what comes next.
    pub(super) fn reply_came(&mut self) -> Option<(usize, Garble)> {
        // A garble of a fault point is for the next reply, whatever line garbles are still waiting behind other replies.
        let due = self
            .wire
            .armed
            .iter()
            .position(|armed| armed.ahead == 0)
            .and_then(|at| self.wire.armed.remove(at))
            .map(|a| (a.index, a.garble));
        for armed in &mut self.wire.armed {
            armed.ahead = armed.ahead.saturating_sub(1);
        }
        for injection in &mut self.wire.injections {
            injection.ahead = injection.ahead.saturating_sub(1);
        }
        due
    }

    /// The garble of a reply, written into the dump.
    pub(super) fn garbled(&mut self, index: usize, garble: Garble, line: &[u8]) -> Vec<u8> {
        let (bytes, detail) = garble.apply(line);
        self.faults.set_detail(index, detail);
        bytes
    }

    /// A welcome line came from the firmware.
    pub(super) fn welcome_came(&mut self) {
        self.wire.welcomes += 1;
        if let Some(wait) = self.wire.welcome_wait.as_mut().filter(|wait| !wait.for_ack) {
            wait.welcomed = true;
        }
    }
}
