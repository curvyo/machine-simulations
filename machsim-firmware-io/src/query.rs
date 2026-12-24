//! The broker's own questions to the firmware (`?`, `$$`, `$#`, `$G`) for the state dump, asked without the sender
//! noticing: its next line waits and the replies never reach it (spec kthx, ADR kjrm).

use std::sync::Arc;
use std::time::{Duration, Instant};

use machsim_core::dump::LineCounts;

use crate::broker::Shared;

/// The realtime command for the status report with every field.
const FULL_STATUS: u8 = 0x87;

/// How long a query waits for the sender to have no line outstanding before it asks `?` only.
const QUIET_WAIT: Duration = Duration::from_secs(1);
/// How long one reply may take.
const REPLY_WAIT: Duration = Duration::from_secs(5);

/// Whether the broker keeps the owner's next line back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Hold {
    /// No.
    #[default]
    Off,
    /// A query waits for the moment nothing of the owner's is on its way; the first reply that leaves it so starts the hold.
    Wanted,
    /// The owner's lines wait; realtime bytes pass.
    Held,
}

/// What a reply the query waits for looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Expect {
    /// The full status report line `<...|FW:...>`.
    Status,
    /// `$...` or `[...]` lines up to `ok` (or `error:<n>`).
    Block,
}

/// The lines collected for one question.
#[derive(Debug)]
pub(crate) struct Capture {
    expect: Expect,
    lines: Vec<String>,
    /// `Some(true)` complete, `Some(false)` the firmware answered `error`.
    done: Option<bool>,
}

impl Capture {
    /// A capture that waits for `expect`.
    pub(crate) fn new(expect: Expect) -> Capture {
        Capture {
            expect,
            lines: Vec::new(),
            done: None,
        }
    }

    /// Whether the reply was seen (`Some(true)`) or the firmware answered `error` (`Some(false)`).
    #[cfg(test)]
    pub(crate) fn done(&self) -> Option<bool> {
        self.done
    }

    #[cfg(test)]
    pub(crate) fn finished_for_test() -> Capture {
        Capture {
            expect: Expect::Block,
            lines: Vec::new(),
            done: Some(true),
        }
    }

    /// Whether `line` is part of the reply; if so it is kept here and not sent to the owner.
    pub(crate) fn takes(&mut self, line: &str) -> bool {
        if self.done.is_some() {
            return false;
        }
        match self.expect {
            // Only the full report (it names the firmware): a `?` of someone else, still on its way, is not the answer.
            Expect::Status if line.starts_with('<') && line.contains("|FW:") => {
                self.lines.push(line.to_owned());
                self.done = Some(true);
                true
            }
            Expect::Block if line == "ok" => {
                self.done = Some(true);
                true
            }
            Expect::Block if line.starts_with("error:") => {
                self.done = Some(false);
                true
            }
            Expect::Block
                if line.starts_with('$')
                    || (line.starts_with('[') && !line.starts_with("[MSG")) =>
            {
                self.lines.push(line.to_owned());
                true
            }
            _ => false,
        }
    }
}

/// What the firmware said to the queries; a part is `None` when it was not asked or not answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Replies {
    /// The `?` reply line.
    pub status: Option<String>,
    /// The lines of the `$$` reply.
    pub settings: Option<Vec<String>>,
    /// The lines of the `$#` reply.
    pub offsets: Option<Vec<String>>,
    /// The `$G` reply line.
    pub parser: Option<String>,
}

/// Asks the firmware through the broker while the simulator runs.
#[derive(Clone)]
pub struct Prober {
    shared: Arc<Shared>,
}

impl Prober {
    pub(crate) fn new(shared: Arc<Shared>) -> Prober {
        Prober { shared }
    }

    /// The broker's counters of the owner's lines.
    #[must_use]
    pub fn counts(&self) -> LineCounts {
        self.shared.lock().counts
    }

    /// What the fault script did so far (spec kthx part B).
    #[must_use]
    pub fn faults(&self) -> Vec<machsim_core::fault::FaultReport> {
        self.shared.lock().faults.report()
    }

    /// Asks for the full status report (0x87: `?` leaves out the fields it sends only every few reports, so its text
    /// would depend on how often anyone asked before); if the firmware is idle or in alarm and the sender has no line outstanding, also `$$`, `$#` and `$G`.
    /// The sender's next line waits meanwhile and none of the replies reaches it.
    #[must_use]
    pub fn read(&self) -> Replies {
        // One read at a time: a second would replace the first one's hold and capture.
        let _only_one = self
            .shared
            .probing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let held = self.hold(QUIET_WAIT);
        let mut replies = Replies::default();
        let status = self
            .ask(&[FULL_STATUS], Expect::Status)
            .and_then(|mut lines| lines.pop());
        let calm = status.as_deref().is_some_and(|line| {
            ["<Idle", "<Alarm"]
                .iter()
                .any(|state| line.starts_with(state))
        });
        replies.status = status;
        if held && calm {
            replies.settings = self.ask(b"$$\n", Expect::Block);
            replies.offsets = self.ask(b"$#\n", Expect::Block);
            replies.parser = self
                .ask(b"$G\n", Expect::Block)
                .and_then(|lines| lines.into_iter().next());
        }
        self.release();
        replies
    }

    /// Waits until nothing of the owner's is on its way and then keeps its next line back; false after `wait`.
    fn hold(&self, wait: Duration) -> bool {
        let end = Instant::now() + wait;
        let mut state = self.shared.lock();
        state.hold = Hold::Wanted;
        loop {
            if state.hold == Hold::Wanted && state.is_quiet() {
                state.hold = Hold::Held;
            }
            if state.hold == Hold::Held {
                return true;
            }
            let now = Instant::now();
            if now >= end {
                state.hold = Hold::Off;
                return false;
            }
            state = self
                .shared
                .changed
                .wait_timeout(state, end - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }

    /// Lets the owner's lines through again.
    fn release(&self) {
        self.shared.release_hold();
    }

    /// Asks for the full status report without the sender noticing; the state word is remembered on the way.
    pub(crate) fn ask_status(&self, wait: Duration) {
        let _only_one = self
            .shared
            .probing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        drop(self.ask_within(&[FULL_STATUS], Expect::Status, wait));
    }

    /// Sends `bytes` and returns the lines of the reply, or `None` when it did not come or was an `error`.
    fn ask(&self, bytes: &[u8], expect: Expect) -> Option<Vec<String>> {
        self.ask_within(bytes, expect, REPLY_WAIT)
    }

    fn ask_within(&self, bytes: &[u8], expect: Expect, wait: Duration) -> Option<Vec<String>> {
        self.shared.lock().capture = Some(Capture::new(expect));
        self.shared.send_upstream(bytes);
        let end = Instant::now() + wait;
        let mut state = self.shared.lock();
        loop {
            if let Some(done) = state.capture.as_ref().and_then(|capture| capture.done) {
                let capture = state.capture.take();
                return capture.filter(|_| done).map(|capture| capture.lines);
            }
            let now = Instant::now();
            if now >= end {
                state.capture = None;
                return None;
            }
            state = self
                .shared
                .changed
                .wait_timeout(state, end - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};

    use super::*;
    use crate::broker::Broker;

    /// A firmware that answers the broker's four questions.
    fn answer_queries(mut firmware: TcpStream) {
        let mut seen = Vec::new();
        let mut byte = [0_u8; 1];
        while firmware.read(&mut byte).is_ok_and(|n| n == 1) {
            let reply: &[u8] = match byte[0] {
                FULL_STATUS => b"<Idle|MPos:0.000,0.000,0.000|FS:0,0|FW:grblHAL>\r\n",
                b'\n' => {
                    let reply: &[u8] = match seen.as_slice() {
                        b"$$" => b"$110=5000.000\r\nok\r\n",
                        b"$#" => b"[G54:0.000,0.000,0.000]\r\nok\r\n",
                        _ => b"[GC:G0 G54 T0 F0 S0]\r\nok\r\n",
                    };
                    seen.clear();
                    reply
                }
                other => {
                    seen.push(other);
                    continue;
                }
            };
            if firmware.write_all(reply).is_err() {
                break;
            }
        }
    }

    #[test]
    fn two_reads_at_once_each_get_their_own_replies() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let upstream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (firmware, _) = listener.accept().unwrap();
        std::thread::spawn(move || answer_queries(firmware));
        let broker = Broker::start(upstream).unwrap();
        let prober = Prober::new(broker.shared());
        let started = Instant::now();
        let readers: Vec<_> = (0..2)
            .map(|_| {
                let prober = prober.clone();
                std::thread::spawn(move || prober.read())
            })
            .collect();
        for reader in readers {
            let replies = reader.join().unwrap();
            assert!(replies.status.is_some_and(|line| line.contains("|FW:")));
            assert_eq!(replies.settings, Some(vec!["$110=5000.000".to_owned()]));
            assert_eq!(replies.offsets.map(|lines| lines.len()), Some(1));
            assert!(replies.parser.is_some_and(|line| line.starts_with("[GC:")));
        }
        assert!(
            started.elapsed() < REPLY_WAIT,
            "no read waited for a reply that was taken"
        );
    }
}
