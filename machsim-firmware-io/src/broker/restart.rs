//! A new firmware behind the same senders (spec kthx part C), and the wait for the welcome line after a soft reset of the
//! broker's own (a `reset` fault, a restart).

use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use machsim_core::fault::Schedule;

use super::fed::Fed;
use super::state::SOFT_RESET;
use super::{Broker, Shared, spawn_reader};
use crate::Error;

impl Shared {
    /// The firmware has printed its welcome line after our soft reset (or the wait is over): the sender's bytes that
    /// waited behind it go on, through the fault stage again.
    pub(super) fn release_welcome(self: &Arc<Self>) {
        let mut state = self.lock();
        if state.wire.welcome_wait.take().is_none() {
            return;
        }
        let behind = std::mem::take(&mut state.wire.behind_reset);
        let owner = state.owner;
        let fed = state.owner_bytes(&behind);
        self.changed.notify_all();
        drop(state);
        if fed.arms.is_empty() {
            self.forward_and_effects(owner, &fed);
        } else {
            // Arming the tap waits for its `ack`, which only the reader thread (this one) can read: another thread waits.
            let shared = Arc::clone(self);
            thread::spawn(move || shared.forward_and_effects(owner, &fed));
        }
    }

    fn forward_and_effects(&self, owner: Option<u64>, fed: &Fed) {
        if !fed.send.is_empty() {
            self.forward(&fed.send, &fed.arms);
        }
        if let Some(owner) = owner {
            self.effects(owner, fed);
        }
        self.send_press_when_ready();
    }

    /// Called every 100 ms while the firmware is quiet: a welcome line that never comes must not hold the sender back.
    pub(super) fn tick(self: &Arc<Self>) {
        self.release_overdue_delays();
        let overdue = self
            .lock()
            .wire
            .welcome_wait
            .as_ref()
            .is_some_and(|wait| wait.since.elapsed() > wait.limit);
        if overdue {
            self.release_welcome();
        }
    }
}

impl Broker {
    /// Points the broker at a new firmware process (spec kthx part C): the senders, the listeners and the owner stay;
    /// the run's counts, the fault script and everything half done start again. The firmware's welcome line is asked for
    /// with a soft reset of the broker's own, which no sender sees counted, and waited for.
    pub(crate) fn rearm(&self, upstream: TcpStream, faults: Schedule) -> Result<(), Error> {
        let reader = upstream
            .try_clone()
            .map_err(Error::io("clone connection"))?;
        let epoch = self.shared.epoch.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut state = self.shared.lock();
            let welcomes = state.wire.welcomes;
            state.start_over(faults);
            state.wire.welcomes = welcomes;
            *self
                .shared
                .upstream
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = upstream;
        }
        spawn_reader(&self.shared, reader, epoch)?;
        self.shared.sync_commands();
        let before = self.shared.lock().wire.welcomes;
        self.shared.send_upstream(&[SOFT_RESET]);
        self.wait_welcome(before)
    }

    /// Waits until a welcome line has come after `before` were counted.
    fn wait_welcome(&self, before: u64) -> Result<(), Error> {
        let end = Instant::now() + Duration::from_secs(10);
        let mut state = self.shared.lock();
        while state.wire.welcomes == before {
            let now = Instant::now();
            if now >= end {
                return Err(Error::NotReady);
            }
            state = self
                .shared
                .changed
                .wait_timeout(state, end - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        Ok(())
    }

    /// Senders' bytes are dropped from now until [`Broker::rearm`] has finished: a restart is under way.
    pub(crate) fn set_restarting(&self, restarting: bool) {
        self.shared.lock().wire.restarting = restarting;
    }

    /// The fault script of the run, made again: nothing has fired.
    pub(crate) fn set_faults(&self, faults: Schedule) {
        self.shared.lock().faults = faults;
    }
}
