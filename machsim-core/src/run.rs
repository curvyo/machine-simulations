//! A recorded run: ordered events on a machine, replayed to any point in simulated time.

use crate::{ApplyError, FirmwareEvent, Machine, MachineState, Mm, Ns, OutOfTravel};

/// A run that cannot be replayed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    /// The event at `index` is earlier than the one before it.
    #[error("event {index} is earlier than the event before it")]
    OutOfOrder {
        /// Position in the event list.
        index: usize,
    },
}

/// Events in time order on one machine.
#[derive(Clone, Debug)]
pub struct Run {
    machine: Machine,
    events: Vec<FirmwareEvent>,
}

impl Run {
    /// A run from events in time order (equal times allowed).
    ///
    /// # Errors
    /// [`RunError::OutOfOrder`] for the first event that is earlier than its predecessor.
    pub fn new(machine: Machine, events: Vec<FirmwareEvent>) -> Result<Self, RunError> {
        if let Some(index) = events
            .windows(2)
            .position(|pair| pair[1].at() < pair[0].at())
        {
            return Err(RunError::OutOfOrder { index: index + 1 });
        }
        Ok(Run { machine, events })
    }

    /// The machine the events run on.
    #[must_use]
    pub fn machine(&self) -> &Machine {
        &self.machine
    }

    /// The events, in order.
    #[must_use]
    pub fn events(&self) -> &[FirmwareEvent] {
        &self.events
    }

    /// The state after every event with `at <= t`.
    ///
    /// # Errors
    /// [`ApplyError`] when an event does not fit the machine.
    pub fn state_at(&self, t: Ns) -> Result<MachineState, ApplyError> {
        let mut state = MachineState::new(&self.machine);
        for event in self.events.iter().take_while(|event| event.at() <= t) {
            state.apply(event)?;
        }
        Ok(state)
    }

    /// The state after the last event.
    ///
    /// # Errors
    /// [`ApplyError`] when an event does not fit the machine.
    pub fn final_state(&self) -> Result<MachineState, ApplyError> {
        self.state_at(Ns(u64::MAX))
    }

    /// The position after the last step with `at <= t`; the start position before the first.
    ///
    /// # Errors
    /// [`ApplyError`] when an event does not fit the machine.
    pub fn position_at(&self, t: Ns) -> Result<Vec<Mm>, ApplyError> {
        Ok(self.state_at(t)?.position())
    }

    /// Every step of the run that ended outside the travel, in time order.
    ///
    /// # Errors
    /// [`ApplyError`] when an event does not fit the machine.
    pub fn out_of_travel(&self) -> Result<Vec<OutOfTravel>, ApplyError> {
        let mut state = MachineState::new(&self.machine);
        let mut reports = Vec::new();
        for event in &self.events {
            reports.extend(state.apply(event)?);
        }
        Ok(reports)
    }
}
