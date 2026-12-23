//! What the Tools tab's requests about files become: Save, Save as, Replace?, Discard changes?, New, Load and Reload, and the
//! requests of the other tabs that wait for "Discard changes?" (spec a9j7).

use machsim_core::job::{NAME_RULE, valid_name};
use machsim_core::stream::ClientMessage;

use super::{Pending, ToolsIntent, ToolsUi};
use crate::controls::Intent;
use crate::model::Sim;

impl ToolsUi {
    /// The requests about files: Save, Save as, Replace, Discard, New, Load, Reload.
    pub(super) fn files(&mut self, intent: ToolsIntent, sim: &Sim) -> Vec<ClientMessage> {
        match intent {
            ToolsIntent::Save => self.save(sim),
            ToolsIntent::SaveAs => {
                self.open_save_as(sim);
                Vec::new()
            }
            ToolsIntent::SaveNamed(name) => self.save_named(sim, &name),
            ToolsIntent::ConfirmReplace => {
                self.save_as = None;
                let for_machine = self.for_machine;
                self.replace
                    .take()
                    .map(|name| self.save_message(name, true, for_machine))
                    .into_iter()
                    .collect()
            }
            ToolsIntent::CancelSave => {
                (self.save_as, self.replace, self.name_error) = (None, None, None);
                self.retry = None;
                Vec::new()
            }
            ToolsIntent::New => self.guarded(sim, Pending::New),
            ToolsIntent::Load(name) => self.guarded(sim, Pending::Load(name)),
            ToolsIntent::Reload => self.guarded(sim, Pending::Reload),
            ToolsIntent::Discard => self
                .discard
                .take()
                .map_or_else(Vec::new, |pending| self.perform(pending)),
            ToolsIntent::CancelDiscard => {
                self.discard = None;
                Vec::new()
            }
            ToolsIntent::SaveLibraryThenRetry(request) => {
                self.retry = request.or_else(|| self.last_save_request.clone());
                self.save(sim)
            }
            // `handle` passes only the others on.
            _ => Vec::new(),
        }
    }

    /// The message that saves under `name`; `for_machine` asks the server to remember the library for the machine as well.
    fn save_message(&mut self, name: String, replace: bool, for_machine: bool) -> ClientMessage {
        self.saving = (!replace).then(|| name.clone());
        ClientMessage::SaveTools {
            name,
            replace,
            use_for_machine: for_machine,
        }
    }

    fn save(&mut self, sim: &Sim) -> Vec<ClientMessage> {
        let Some(library) = &sim.library else {
            return Vec::new();
        };
        // Save on the library's own file asks nothing.
        if let Some(name) = library.name.clone() {
            return vec![self.save_message(name, true, false)];
        }
        self.open_save_as(sim);
        Vec::new()
    }

    fn open_save_as(&mut self, sim: &Sim) {
        if sim.library.is_some() {
            self.save_as = Some(
                sim.library
                    .as_ref()
                    .and_then(|library| library.name.clone())
                    .unwrap_or_default(),
            );
            self.name_focus = true;
        }
    }

    fn save_named(&mut self, sim: &Sim, name: &str) -> Vec<ClientMessage> {
        if !valid_name(name) {
            self.name_error = Some(NAME_RULE.to_owned());
            return Vec::new();
        }
        self.name_error = None;
        // The check box is the customer's wish only for a machine that can remember (a mill).
        self.for_machine = self.ticked.0 && sim.machine_tools.is_some();
        let own = sim
            .library
            .as_ref()
            .is_some_and(|library| library.name.as_deref() == Some(name));
        let listed = sim
            .info
            .as_ref()
            .is_some_and(|info| info.available.tools.iter().any(|other| other == name));
        if listed && !own {
            self.replace = Some(name.to_owned());
            return Vec::new();
        }
        self.save_as = None;
        vec![self.save_message(name.to_owned(), own, self.for_machine)]
    }

    /// Asks "Discard changes?" when the library is unsaved, else does what was asked.
    fn guarded(&mut self, sim: &Sim, pending: Pending) -> Vec<ClientMessage> {
        if Self::editable(sim).is_err() {
            return Vec::new();
        }
        if sim.tools_dirty() {
            self.discard = Some(pending);
            Vec::new()
        } else {
            self.perform(pending)
        }
    }

    fn perform(&mut self, pending: Pending) -> Vec<ClientMessage> {
        self.history.clear();
        self.optimistic = None;
        self.in_flight = 0;
        self.selected = None;
        match pending {
            Pending::New => vec![ClientMessage::NewTools],
            Pending::Reload => vec![ClientMessage::Reload],
            Pending::Load(name) => vec![ClientMessage::Configure {
                machine: None,
                tools: Some(name),
                material: None,
                job: None,
            }],
            Pending::Request(intent) => {
                self.passthrough = Some(intent);
                Vec::new()
            }
        }
    }

    /// Whether `intent` has to wait for the answer of "Discard changes?": it is asked now, unless it is the very request that
    /// Discard let through.
    pub fn asks(&mut self, intent: Intent) -> bool {
        if self.passthrough == Some(intent) {
            self.passthrough = None;
            return false;
        }
        self.discard = Some(Pending::Request(intent));
        true
    }
}

/// Whether a request replaces the setup and so asks "Discard changes?" while the library is unsaved.
#[must_use]
pub fn guards(intent: Intent) -> bool {
    // The start screen asks for itself (its footer, spec s9ke part C), before the intent gets here.
    matches!(intent, Intent::Choose(..))
}
