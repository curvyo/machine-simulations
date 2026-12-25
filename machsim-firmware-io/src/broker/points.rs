//! Fault points: a fault at an exact moment of the simulated clock, and the delay of a reply (spec kthx part D, ADR kjrm).
//!
//! The tap stops the clock at a fault point and tells the broker in the byte stream the firmware writes
//! (`[MSG:machsim-tap fault <n>]`, so that it comes after every reply written before it and before every one after). The
//! broker applies the fault and answers on the command pipe, `continue` last. Nothing here reads the event file: its `F` line
//! was written before the marker, the dump reads it from there.

use std::collections::VecDeque;
use std::io::Write;
use std::net::TcpStream;
use std::process::ChildStdin;
use std::time::{Duration, Instant};

use serde_json::json;

use super::Shared;
use super::fed::Arm;
use super::state::State;
use super::wire::Wait;
use machsim_core::fault::{FaultKind, seconds_of};

/// What starts a line of the tap's own in the firmware's output.
const MARKER: &[u8] = b"[MSG:machsim-tap ";
/// How long a command that is answered waits for its `ack`.
const ACK_WAIT: Duration = Duration::from_secs(5);
/// How long a held reply waits for the tap's fault point behind it.
const TAP_ANSWER_WAIT: Duration = Duration::from_secs(10);

/// A line of the tap.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Marker {
    /// The clock stands at fault point `n`.
    Fault(usize),
    /// A command that is answered was carried out.
    Ack,
}

/// Whether `line` (the bytes of a firmware line so far) is, or may become, a line of the tap: it is kept back until it is known.
pub(super) fn is_marker_prefix(line: &[u8]) -> bool {
    if line.len() <= MARKER.len() {
        MARKER.starts_with(line)
    } else {
        line.starts_with(MARKER)
    }
}

/// The tap's line `text` (without its line end), if it is one.
pub(super) fn marker_of(text: &str) -> Option<Marker> {
    let rest = text.strip_prefix(std::str::from_utf8(MARKER).ok()?)?;
    let rest = rest.strip_suffix(']')?;
    if rest == "ack" {
        return Some(Marker::Ack);
    }
    rest.strip_prefix("fault ")?.parse().ok().map(Marker::Fault)
}

/// A delay that waits for its reply: the number of the reply in the firmware's count.
#[derive(Clone, Copy, Debug)]
struct DelayArm {
    seq: u64,
    index: usize,
}

/// Where a delayed reply stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// The reply is held and the tap stopped after it: the timer is to be set.
    Replied,
    /// The timer runs on the firmware's clock.
    Timer,
    /// The timer ran out: the reply, and what came behind it, goes on when no earlier delay holds it.
    Over,
}

/// A reply that is being delayed.
#[derive(Debug)]
struct Delaying {
    index: usize,
    ticks: u64,
    phase: Phase,
    /// Where its reply starts in the held bytes.
    start: usize,
    /// When the reply was taken.
    since: Instant,
}

/// What the broker remembers of fault points and delays.
#[derive(Debug, Default)]
pub(super) struct Points {
    /// Faults of a point that wait for the next line the sender starts (`error`, `stuck`): their numbers.
    pub(super) next_line: VecDeque<usize>,
    /// Reply lines (`ok`, `error`) the firmware wrote since the tap's `sync`: the tap counts the same.
    pub(super) replies: u64,
    /// Commands answered with `ack`, and how many were sent that are.
    pub(super) acks: u64,
    pub(super) acks_wanted: u64,
    /// Lines of the tap read and not yet acted upon.
    pub(super) markers: Vec<Marker>,
    delays: Vec<DelayArm>,
    delaying: VecDeque<Delaying>,
    /// The bytes behind the first delayed reply, held back.
    held: Vec<u8>,
    /// Where in the bytes of the read in progress the held ones begin.
    cut: Option<usize>,
}

impl Points {
    /// A delay waits for the reply with this number.
    pub(super) fn expect_delay(&mut self, seq: u64, index: usize) {
        self.delays.push(DelayArm { seq, index });
    }

    /// The delay armed for `seq` is not wanted any more.
    pub(super) fn forget_delay(&mut self, seq: u64) {
        self.delays.retain(|arm| arm.seq != seq);
    }

    /// The next reply the firmware writes is one a delay waits for: its line must be held back whole.
    pub(super) fn holds_next_reply(&self) -> bool {
        self.delays.iter().any(|arm| arm.seq == self.replies + 1)
    }

    /// A reply line was read (whatever it is for): counts it, and takes it when a delay waits for it. Returns whether the
    /// line is held now. `out_len` is how much of the bytes for the sender is there already.
    pub(super) fn reply_read(
        &mut self,
        line: &[u8],
        out_len: usize,
        faults: &mut machsim_core::fault::Schedule,
    ) -> bool {
        self.replies += 1;
        let Some(at) = self.delays.iter().position(|arm| arm.seq == self.replies) else {
            return false;
        };
        let arm = self.delays.remove(at);
        let ticks = match faults.get(arm.index).map(|(fault, _)| fault.kind) {
            Some(FaultKind::Delay { ticks }) => ticks,
            _ => 1,
        };
        self.cut.get_or_insert(out_len);
        self.delaying.push_back(Delaying {
            index: arm.index,
            ticks,
            phase: Phase::Replied,
            start: self.held.len(),
            since: Instant::now(),
        });
        self.held.extend_from_slice(line);
        true
    }

    /// Whether what the firmware writes goes behind a delayed reply.
    pub(super) fn holding(&self) -> bool {
        !self.delaying.is_empty()
    }

    /// The bytes for the sender that came after a delayed reply began to be held (`from` on) join it. Called at the end of a
    /// read; `started_holding` is whether a reply was already held when the read began.
    pub(super) fn keep_behind(&mut self, out: &mut Vec<u8>, started_holding: bool) {
        let from = if started_holding { Some(0) } else { self.cut };
        self.cut = None;
        if let Some(from) = from {
            let behind = out.split_off(from.min(out.len()));
            self.held.extend(behind);
        }
    }

    /// Replies whose fault point never came (the tap does not answer): they are let go after a while, so that a sender is not held
    /// for ever. A timer that runs is not overdue, however long its delay.
    pub(super) fn give_up_waiting(&mut self) -> bool {
        let mut any = false;
        for delaying in &mut self.delaying {
            if delaying.phase == Phase::Replied && delaying.since.elapsed() > TAP_ANSWER_WAIT {
                delaying.phase = Phase::Over;
                any = true;
            }
        }
        any
    }

    /// The bytes of delayed replies whose time is over and that no earlier delay holds back.
    fn released(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        while self
            .delaying
            .front()
            .is_some_and(|front| front.phase == Phase::Over)
        {
            self.delaying.pop_front();
            let end = self
                .delaying
                .front()
                .map_or(self.held.len(), |next| next.start);
            let rest = self.held.split_off(end);
            out.extend(std::mem::replace(&mut self.held, rest));
            for left in &mut self.delaying {
                left.start = left.start.saturating_sub(end);
            }
        }
        out
    }
}

impl Shared {
    /// Hands the pipe of the new simulator process to the broker; none for a firmware without fault points.
    pub(crate) fn set_commands(&self, commands: Option<ChildStdin>) {
        *self
            .commands
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = commands;
    }

    /// One command line to the tap; a pipe that is closed means the firmware is gone, which the caller notices otherwise.
    pub(super) fn command(&self, text: &str) {
        let mut pipe = self
            .commands
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(pipe) = pipe.as_mut() {
            drop(pipe.write_all(format!("{text}\n").as_bytes()));
            drop(pipe.flush());
        }
    }

    fn has_commands(&self) -> bool {
        self.commands
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    /// Sends `text` and waits until the tap has answered it (`ack`), or for a few seconds.
    fn command_acked(&self, text: &str) {
        let want = {
            let mut state = self.lock();
            state.points.acks_wanted += 1;
            state.points.acks_wanted
        };
        self.command(text);
        let end = Instant::now() + ACK_WAIT;
        let mut state = self.lock();
        while state.points.acks < want {
            let now = Instant::now();
            if now >= end {
                break;
            }
            state = self
                .changed
                .wait_timeout(state, end - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }

    /// Lets the tap and the broker count replies from the same start: the tap's count of what the setup lines got is
    /// forgotten (and the broker's, which has none).
    pub(crate) fn sync_commands(&self) {
        if !self.has_commands() {
            return;
        }
        self.command_acked("sync");
        self.lock().points.replies = 0;
    }

    /// Sends the sender's bytes upstream, and before the line end of a delayed line arms the tap and waits until it has: the
    /// reply can only come after that line end, so the tap is then sure to see it.
    pub(super) fn forward(&self, bytes: &[u8], arms: &[Arm]) {
        let mut stream = self
            .upstream
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.forward_through(&mut stream, bytes, arms);
    }

    /// [`Shared::forward`] on a connection that is locked already.
    pub(super) fn forward_through(&self, stream: &mut TcpStream, bytes: &[u8], arms: &[Arm]) {
        let mut sent = 0;
        for arm in arms {
            let at = arm.offset.clamp(sent, bytes.len());
            // A failed write means the firmware is gone; the caller notices through the process.
            drop(stream.write_all(&bytes[sent..at]));
            sent = at;
            self.command_acked(&format!("arm {} {}", arm.index, arm.seq));
        }
        drop(stream.write_all(&bytes[sent..]));
    }

    /// Lets go of delayed replies the tap never answered for (called while the firmware is quiet).
    pub(super) fn release_overdue_delays(&self) {
        let mut state = self.lock();
        if !state.points.give_up_waiting() {
            return;
        }
        let bytes = state.points.released();
        let target = state
            .owner
            .filter(|_| !bytes.is_empty())
            .and_then(|owner| Some((owner, state.clients.get(&owner)?.clone())));
        drop(state);
        if let Some((owner, sink)) = target {
            self.write_to(owner, &sink, &bytes);
        }
    }

    /// The tap's lines read from the firmware, acted upon without the state lock held.
    pub(super) fn act_on(&self, markers: Vec<Marker>) {
        for marker in markers {
            if let Marker::Fault(n) = marker {
                self.point_reached(n);
            }
        }
    }

    /// The clock stands at fault point `n`: applies what it is for and lets the tap go on.
    fn point_reached(&self, n: usize) {
        let mut state = self.lock();
        if let Some(at) = state.points.delaying.iter().position(|d| d.index == n) {
            let phase = state.points.delaying[at].phase;
            let ticks = state.points.delaying[at].ticks;
            if phase == Phase::Replied {
                state.points.delaying[at].phase = Phase::Timer;
                drop(state);
                self.command(&format!("timer {n} {ticks}"));
            } else {
                state.points.delaying[at].phase = Phase::Over;
                let bytes = state.points.released();
                let target = state
                    .owner
                    .filter(|_| !bytes.is_empty())
                    .and_then(|owner| Some((owner, state.clients.get(&owner)?.clone())));
                self.changed.notify_all();
                drop(state);
                if let Some((owner, sink)) = target {
                    self.write_to(owner, &sink, &bytes);
                }
            }
            self.command("continue");
            return;
        }
        let Some((fault, fired)) = state.faults.get(n).map(|(f, fired)| (f.kind, fired)) else {
            drop(state);
            self.command("continue");
            return;
        };
        if fired {
            drop(state);
            self.command("continue");
            return;
        }
        let line = state.wire.seq;
        let mut close = None;
        let mut commands: Vec<String> = Vec::new();
        match fault {
            FaultKind::Reset => {
                state.faults.fire(n, line, json!({}));
                state.soft_reset();
                state.wire.welcome_wait = Some(Wait {
                    since: Instant::now(),
                    welcomed: false,
                });
                commands.push("reset".to_owned());
            }
            FaultKind::Error { .. } | FaultKind::Stuck => {
                state.faults.fire(n, line, json!({}));
                state.points.next_line.push_back(n);
            }
            FaultKind::Drop { .. } => {
                state.faults.fire(n, line, json!({ "closed": true }));
                close = state.owner;
            }
            FaultKind::Garble(garble) => {
                state.faults.fire(n, line, json!({}));
                state.wire.arm_garble_at_next_reply(n, garble);
            }
            FaultKind::Delay { ticks } => {
                state
                    .faults
                    .fire(n, line, json!({ "delay": seconds_of(ticks) }));
                let seq = state.points.replies + 1;
                state.points.expect_delay(seq, n);
                commands.push(format!("arm {n} {seq}"));
            }
        }
        drop(state);
        if let Some(owner) = close {
            self.lock().faulted.insert(owner);
            self.drop_client(owner);
        }
        for text in commands {
            self.command(&text);
        }
        self.command("continue");
    }
}

impl State {
    /// The number the reply to the line that ends now will have in the firmware's count.
    pub(super) fn delayed_reply_seq(&self) -> u64 {
        self.points.replies + u64::from(self.outstanding) + u64::from(self.swallow) + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tap_lines_are_told_from_the_firmware_s_own() {
        assert_eq!(
            marker_of("[MSG:machsim-tap fault 3]"),
            Some(Marker::Fault(3))
        );
        assert_eq!(marker_of("[MSG:machsim-tap ack]"), Some(Marker::Ack));
        assert_eq!(marker_of("[MSG:machsim-tap fault x]"), None);
        assert_eq!(marker_of("[MSG:busy: another sender is connected]"), None);
        assert_eq!(marker_of("ok"), None);
    }

    #[test]
    fn a_line_is_kept_back_while_it_may_become_a_line_of_the_tap() {
        assert!(is_marker_prefix(b"["));
        assert!(is_marker_prefix(b"[MSG:mach"));
        assert!(is_marker_prefix(b"[MSG:machsim-tap "));
        assert!(is_marker_prefix(b"[MSG:machsim-tap fault 3]"));
        assert!(!is_marker_prefix(b"[MSG:'$H'|'$X' to unlock]"));
        assert!(!is_marker_prefix(b"ok"));
        assert!(!is_marker_prefix(b"<Idle|"));
    }

    #[test]
    fn a_delayed_reply_is_held_with_everything_behind_it_and_released_in_order() {
        let mut faults = machsim_core::fault::Schedule::new(Vec::new());
        let mut points = Points::default();
        points.expect_delay(2, 0);
        assert!(!points.holds_next_reply());
        assert!(
            !points.reply_read(b"ok\r\n", 0, &mut faults),
            "reply 1 is not delayed"
        );
        assert!(points.holds_next_reply(), "reply 2 is the one");
        assert!(points.reply_read(b"ok\r\n", 4, &mut faults));
        assert!(points.holding());
        let mut out = b"ok\r\n<Idle|>\r\n".to_vec();
        points.keep_behind(&mut out, false);
        assert_eq!(out, b"ok\r\n", "only what came before the held reply stays");
        assert_eq!(points.held, b"ok\r\n<Idle|>\r\n");
        // The reply is held until its timer is over.
        points.delaying[0].phase = Phase::Over;
        assert_eq!(points.released(), b"ok\r\n<Idle|>\r\n");
        assert!(!points.holding());
    }

    #[test]
    fn a_later_delay_waits_for_the_earlier_one_whose_reply_is_in_front() {
        let mut faults = machsim_core::fault::Schedule::new(Vec::new());
        let mut points = Points::default();
        points.expect_delay(1, 0);
        points.expect_delay(2, 1);
        assert!(points.reply_read(b"ok\r\n", 0, &mut faults));
        assert!(points.reply_read(b"error:3\r\n", 0, &mut faults));
        points.delaying[1].phase = Phase::Over;
        assert!(
            points.released().is_empty(),
            "the first reply is still on its way"
        );
        points.delaying[0].phase = Phase::Over;
        assert_eq!(points.released(), b"ok\r\nerror:3\r\n");
    }
}
