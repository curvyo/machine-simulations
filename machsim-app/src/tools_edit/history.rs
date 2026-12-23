//! Undo and redo of the Tools tab, and the assignment of magazine slots, which share one history (spec a9j7 criteria 17 and 37):
//! a step is a library, a magazine assignment, or both, and each becomes the message that sets it.

use machsim_core::ToolNumber;
use machsim_core::changer::Slot;
use machsim_core::stream::ClientMessage;

use super::{Snapshot, ToolsUi};
use crate::job_edit::FieldState;
use crate::model::Sim;

impl ToolsUi {
    /// Ctrl+Z (`undo`) or Ctrl+Shift+Z: the values before the last edit, or the ones the last undo took back.
    pub(super) fn step(&mut self, sim: &Sim, undo: bool) -> Vec<ClientMessage> {
        let (Some(library), true) = (self.current(sim), Self::editable(sim).is_ok()) else {
            return Vec::new();
        };
        let current = Snapshot {
            library,
            slots: self.current_slots(sim),
        };
        let wanted = if undo {
            self.history.undo(current.clone())
        } else {
            self.history.redo(current.clone())
        };
        let Some(wanted) = wanted else {
            return Vec::new();
        };
        // The selected tool may be gone in the values it goes back to.
        if self.selected.is_some_and(|n| {
            !wanted
                .library
                .tools
                .iter()
                .any(|tool| tool.number == ToolNumber(n))
        }) {
            self.selected = None;
        }
        self.fields
            .iter_mut()
            .for_each(|f| *f = FieldState::default());
        self.draft = None;
        let mut out = Vec::new();
        if wanted.library != current.library {
            out.extend(self.send(wanted.library));
        }
        if wanted.slots != current.slots {
            out.extend(self.send_slots(wanted.slots));
        }
        out
    }

    /// A tool for a magazine slot: one `SetSlots` and one undo step; nothing when the slot has that tool already.
    pub(super) fn assign(&mut self, sim: &Sim, slot: u32, tool: u32) -> Vec<ClientMessage> {
        let (Some(library), true) = (self.current(sim), Self::editable(sim).is_ok()) else {
            return Vec::new();
        };
        let before = self.current_slots(sim);
        let mut after = before.clone();
        match after.iter_mut().find(|held| held.slot == slot) {
            Some(held) if held.tool != ToolNumber(tool) => held.tool = ToolNumber(tool),
            _ => return Vec::new(),
        }
        self.history.record(Snapshot {
            library,
            slots: before,
        });
        self.send_slots(after)
    }

    fn send_slots(&mut self, slots: Vec<Slot>) -> Vec<ClientMessage> {
        self.optimistic_slots = Some(slots.clone());
        self.in_flight += 1;
        vec![ClientMessage::SetSlots { slots }]
    }
}
