//! The gate between the sender and whoever answers its holds: the sender stops at a manual tool change or a program
//! pause, publishes why, and goes on when the gate is released (spec hzak, part C).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use crate::Error;

/// How often a waiting sender looks at the cancel flag.
const CANCEL_POLL: Duration = Duration::from_millis(50);

/// Why the sender waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldKind {
    /// The firmware waits for a manual tool change (`M6`).
    ToolChange,
    /// The program paused itself (`M0`).
    ProgramPause,
    /// The outside sender pressed `!` (spec 2vw2); the line is 0.
    FeedHold,
}

/// What the sender waits at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoldInfo {
    /// Why.
    pub kind: HoldKind,
    /// The program line (1-based) that asked.
    pub line: u32,
    /// The tool the program selected last (`T<n>`), for a tool change.
    pub tool: Option<u32>,
}

#[derive(Default)]
struct State {
    pending: Option<HoldInfo>,
    released: bool,
}

/// Shared by the sender thread and the server: the sender waits inside, the server sees it with
/// [`HoldGate::pending`] and lets it go with [`HoldGate::release`].
pub struct HoldGate {
    tool_changes: bool,
    state: Mutex<State>,
    changed: Condvar,
}

impl HoldGate {
    /// A gate; `tool_changes` says whether `M6` holds too (a manual changer with `confirm`), `M0` always does.
    #[must_use]
    pub fn new(tool_changes: bool) -> HoldGate {
        HoldGate {
            tool_changes,
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A panicked holder leaves a whole value; reading on is better than a second panic.
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether a tool change is waited at, not only a program pause.
    #[must_use]
    pub fn holds_tool_changes(&self) -> bool {
        self.tool_changes
    }

    /// What the sender waits at now.
    #[must_use]
    pub fn pending(&self) -> Option<HoldInfo> {
        self.lock().pending
    }

    /// Lets the waiting sender go on; false when it waits at nothing.
    pub fn release(&self) -> bool {
        let mut state = self.lock();
        if state.pending.is_none() {
            return false;
        }
        state.released = true;
        self.changed.notify_all();
        true
    }

    /// Waits at `info` until released.
    pub(crate) fn wait(&self, info: HoldInfo, cancel: &AtomicBool) -> Result<(), Error> {
        let mut state = self.lock();
        state.pending = Some(info);
        state.released = false;
        loop {
            if state.released {
                state.pending = None;
                return Ok(());
            }
            if cancel.load(Ordering::Relaxed) {
                state.pending = None;
                return Err(Error::Cancelled);
            }
            state = self
                .changed
                .wait_timeout(state, CANCEL_POLL)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }
}
