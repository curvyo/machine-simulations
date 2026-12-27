//! The fault of a line, applied at its first byte: what the fault script does to the line the sender begins (spec kthx part B,
//! anjs part B).

use machsim_core::fault::FaultKind;
use serde_json::json;

use super::fed::Fed;
use super::press::Press;
use super::state::{SOFT_RESET, State};
use super::wire::{Mode, Wait};

/// What a line's first byte starts.
pub(super) enum Begin {
    /// The line goes on as its mode says.
    On,
    /// The connection is closed before any byte of the line (a `drop` of 0 bytes).
    Close,
    /// Our soft reset is sent; this byte and the rest wait for the welcome line.
    Wait,
}

impl State {
    /// The first byte of a line that is not blank: its number, and the fault that waits for it. A fault of a fault point
    /// that waits for "the next line" (spec kthx part D) is that line's fault; it has fired already.
    pub(super) fn begin_line(&mut self, rest: &[u8], fed: &mut Fed) -> Begin {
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
                self.mark((index, fired), line, json!({}));
                return self.reset_at_line(rest, fed);
            }
            FaultKind::Input {
                pin,
                level,
                duration,
            } => {
                let detail = super::press::input_detail(pin, level, duration);
                self.mark((index, fired), line, detail);
                return self.press_at_line(rest, Press::new(index, pin, level, duration));
            }
        }
        Begin::On
    }

    /// A `reset` fault: our soft reset goes to the firmware, the line's bytes wait for its welcome line.
    fn reset_at_line(&mut self, rest: &[u8], fed: &mut Fed) -> Begin {
        // This byte is read again when the firmware has reset: its number is then the same.
        self.wire.seq -= 1;
        self.soft_reset();
        fed.send.push(SOFT_RESET);
        self.wire.welcome_wait = Some(Wait::for_welcome());
        self.wire.behind_reset = rest.to_vec();
        Begin::Wait
    }

    /// An `input` fault: the line's bytes wait for the replies of the lines before it, then for the machine to be at rest and
    /// the tap's `pressed`.
    fn press_at_line(&mut self, rest: &[u8], press: Press) -> Begin {
        // This byte is read again when the tap has pressed the input: its number is then the same.
        self.wire.seq -= 1;
        self.wire.welcome_wait = Some(Wait::for_input());
        self.wire.behind_reset = rest.to_vec();
        self.points.press = Some(press);
        Begin::Wait
    }
}
