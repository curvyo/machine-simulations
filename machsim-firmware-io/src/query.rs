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

    /// Asks for the full status report (0x87: `?` leaves out the fields it sends only every few reports, so its text
    /// would depend on how often anyone asked before); if the firmware is idle or in alarm and the sender has no line outstanding, also `$$`, `$#` and `$G`.
    /// The sender's next line waits meanwhile and none of the replies reaches it.
    #[must_use]
    pub fn read(&self) -> Replies {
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
        let held = self.shared.release_hold();
        if !held.is_empty() {
            self.shared.send_upstream(&held);
        }
    }

    /// Sends `bytes` and returns the lines of the reply, or `None` when it did not come or was an `error`.
    fn ask(&self, bytes: &[u8], expect: Expect) -> Option<Vec<String>> {
        self.shared.lock().capture = Some(Capture {
            expect,
            lines: Vec::new(),
            done: None,
        });
        self.shared.send_upstream(bytes);
        let end = Instant::now() + REPLY_WAIT;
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
