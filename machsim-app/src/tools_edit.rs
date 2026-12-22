//! The tool library as the app edits it: the selection, the typed fields, the undo history, Save, Save as, Replace? and Discard
//! changes?, and what each request becomes (spec a9j7). No window and no Bevy systems: [`ToolsUi::handle`] turns a request and
//! the folded stream into control messages, as [`crate::job_edit::JobUi`] does for the job.

use bevy::prelude::{Res, ResMut, Resource};
use machsim_core::ToolNumber;
use machsim_core::job::{NAME_RULE, valid_name};
use machsim_core::stream::{ClientMessage, LibraryValues, SETUP_EXISTS, ToolInfo, ToolShape};

use crate::controls::Intent;
use crate::job_edit::{FieldState, History};
use crate::model::Sim;
use crate::tools_fields::{self as fields, ToolField, Typed};

/// Why the Tools tab cannot be edited while a live run runs (spec a9j7, Frage h1pd).
pub const RUNNING: &str = "stop the run to change the tools";

/// A request that would lose unsaved changes and waits for the answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    /// A new library.
    New,
    /// Another library file.
    Load(String),
    /// Reading the files again.
    Reload,
    /// Another machine, a setup or a recent one: the request is made again after Discard.
    Request(Intent),
}

/// What a person asked for in the Tools tab or with a key.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolsIntent {
    /// A click on a row.
    Select(u32),
    /// Esc in the list.
    ClearSelection,
    /// Up (`-1`) or Down (`1`).
    MoveSelection(i32),
    /// Text left or confirmed in a field.
    Typed(ToolField, String),
    /// The text of a field changed (a keystroke): the preview follows.
    Draft(ToolField, String),
    /// Esc in a field.
    Revert(ToolField),
    /// A kind of the segmented control.
    Kind(ToolShape),
    /// Add, Copy, Remove (buttons or keys).
    Add,
    /// Copy the selected tool.
    Copy,
    /// Remove the selected tool.
    Remove,
    /// Ctrl+Z.
    Undo,
    /// Ctrl+Shift+Z or Ctrl+Y.
    Redo,
    /// Ctrl+S, or the Save button.
    Save,
    /// Ctrl+Shift+S, or the Save as button: opens the name field.
    SaveAs,
    /// Enter in the name field.
    SaveNamed(String),
    /// Replace in the "Replace?" row.
    ConfirmReplace,
    /// Esc or Cancel in the name field or the "Replace?" row.
    CancelSave,
    /// A new library.
    New,
    /// Another library file.
    Load(String),
    /// Read the files again.
    Reload,
    /// Discard in the "Discard changes?" row.
    Discard,
    /// Cancel or Esc in the "Discard changes?" row.
    CancelDiscard,
    /// [Save library] of the Job tab: saves the library and then makes the refused request again.
    SaveLibraryThenRetry(Option<ClientMessage>),
}

/// The Tools tab's own state: what it believes the library to be, the questions it asks, and the typed fields.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct ToolsUi {
    /// The selected tool's number.
    pub selected: Option<u32>,
    /// The title and the form's fields, in [`ToolField::ALL`] order.
    pub fields: [FieldState; 8],
    /// Undo and redo.
    pub history: History<LibraryValues>,
    /// "Discard changes?" waits for this.
    pub discard: Option<Pending>,
    /// The "Save as" name field is open with this text.
    pub save_as: Option<String>,
    /// "Replace `name`?" waits for an answer.
    pub replace: Option<String>,
    /// The rule of the name field, shown only while the text breaks it.
    pub name_error: Option<String>,
    /// The name field has just opened and takes the focus once.
    pub name_focus: bool,
    /// The tool with the valid typed values applied, for the preview; `None` when no field holds text.
    pub draft: Option<ToolInfo>,
    /// The request after Discard that the guard let through once.
    pub passthrough: Option<Intent>,
    /// The request the Job tab was refused with and makes again once the library is saved.
    pub last_save_request: Option<ClientMessage>,
    retry: Option<ClientMessage>,
    saving: Option<String>,
    optimistic: Option<LibraryValues>,
    in_flight: u32,
    seen_serial: u32,
    seen_hello: u32,
    seen_errors: u32,
    seen_save_errors: u32,
    seen_exists: u32,
}

/// The library as the server last told it, `None` without one.
fn told(sim: &Sim) -> Option<LibraryValues> {
    sim.library_values()
}

impl ToolsUi {
    /// Why the library cannot be changed now.
    ///
    /// # Errors
    /// The reason, the tooltip of the disabled controls.
    pub fn editable(sim: &Sim) -> Result<(), &'static str> {
        sim.job_editable().map_err(|reason| {
            if reason == crate::model::LIVE_JOB_FIXED {
                RUNNING
            } else {
                reason
            }
        })
    }

    /// The values the next edit starts from: what was sent last and has no answer yet, else what the server said.
    #[must_use]
    pub fn current(&self, sim: &Sim) -> Option<LibraryValues> {
        self.optimistic.clone().or_else(|| told(sim))
    }

    /// The selected tool, if it is in the library.
    #[must_use]
    pub fn selected_tool(&self, sim: &Sim) -> Option<ToolInfo> {
        let number = self.selected?;
        self.current(sim)?
            .tools
            .into_iter()
            .find(|tool| tool.number == ToolNumber(number))
    }

    /// The tool the preview draws: the selected one with the valid typed values.
    #[must_use]
    pub fn previewed(&self, sim: &Sim) -> Option<ToolInfo> {
        self.draft.clone().or_else(|| self.selected_tool(sim))
    }

    /// The intents that commit every text typed and not yet sent: what leaving a field does when the field is no longer drawn.
    #[must_use]
    pub fn pending(&self) -> Vec<ToolsIntent> {
        ToolField::ALL
            .iter()
            .zip(&self.fields)
            .filter_map(|(field, state)| {
                let text = state.text.clone().filter(|_| state.error.is_none())?;
                Some(ToolsIntent::Typed(*field, text))
            })
            .collect()
    }

    /// Follows the stream: a new `Hello` or `Library` ends what was believed, an `Error tools` takes the edit back, an `Error save`
    /// that says the file exists opens the Replace? row. Returns the request that waited for the library to be saved.
    pub fn sync(&mut self, sim: &Sim) -> Vec<ClientMessage> {
        let mut out = Vec::new();
        if self.seen_hello != sim.hello_serial {
            // A `Hello` nobody asked for (`Configure`, `Reload`, `Open`, a new job) starts the history over.
            self.seen_hello = sim.hello_serial;
            if self.in_flight == 0 {
                self.history.clear();
            }
        }
        if self.seen_serial != sim.tools_serial {
            let answers = sim.tools_serial.wrapping_sub(self.seen_serial);
            self.seen_serial = sim.tools_serial;
            self.in_flight = self.in_flight.saturating_sub(answers);
            if self.in_flight == 0 {
                self.optimistic = None;
            }
            self.fields
                .iter_mut()
                .for_each(|f| *f = FieldState::default());
            self.draft = None;
            self.saving = None;
            let saved = sim
                .library
                .as_ref()
                .is_some_and(|library| !library.dirty && library.name.is_some());
            if saved {
                out.extend(self.retry.take());
            }
        }
        if self.seen_errors != sim.tools_errors {
            let refused = sim.tools_errors.wrapping_sub(self.seen_errors);
            self.seen_errors = sim.tools_errors;
            self.in_flight = self.in_flight.saturating_sub(refused);
            if self.in_flight == 0 {
                self.optimistic = None;
            }
            for _ in 0..refused {
                self.history.rollback();
            }
        }
        // "The file exists" is folded with the setup's (the same text, `start_data`): the request that is out says whose it is.
        let exists = self.seen_exists != sim.start.setup_exists
            || (self.seen_save_errors != sim.save_errors
                && sim
                    .save_error
                    .as_deref()
                    .is_some_and(|text| text.ends_with(SETUP_EXISTS)));
        if exists || self.seen_save_errors != sim.save_errors {
            self.seen_save_errors = sim.save_errors;
            self.seen_exists = sim.start.setup_exists;
            match self.saving.take() {
                Some(name) if exists => self.replace = Some(name),
                _ => self.retry = None,
            }
        }
        out
    }

    /// What the control messages of `intent` are; the state changes as well.
    pub fn handle(&mut self, intent: ToolsIntent, sim: &Sim) -> Vec<ClientMessage> {
        match intent {
            ToolsIntent::Select(number) => {
                self.select(Some(number));
                Vec::new()
            }
            ToolsIntent::ClearSelection => {
                self.select(None);
                Vec::new()
            }
            ToolsIntent::MoveSelection(delta) => {
                self.move_selection(sim, delta);
                Vec::new()
            }
            ToolsIntent::Typed(field, text) => self.typed(sim, field, &text),
            ToolsIntent::Draft(field, text) => {
                self.draft_text(sim, field, &text);
                Vec::new()
            }
            ToolsIntent::Revert(field) => {
                self.fields[field.index()] = FieldState::default();
                self.draft = None;
                Vec::new()
            }
            ToolsIntent::Kind(kind) => self.edit(sim, |library, number| {
                let number = number?;
                Some((fields::with_kind(library, number, kind), number))
            }),
            ToolsIntent::Add => self.edit(sim, |library, _| fields::added(library)),
            ToolsIntent::Copy => self.edit(sim, |library, number| fields::copied(library, number?)),
            ToolsIntent::Remove => {
                self.edit(sim, |library, number| fields::removed(library, number?))
            }
            ToolsIntent::Undo => self.step(sim, true),
            ToolsIntent::Redo => self.step(sim, false),
            other => self.files(other, sim),
        }
    }

    /// The requests about files: Save, Save as, Replace, Discard, New, Load, Reload.
    fn files(&mut self, intent: ToolsIntent, sim: &Sim) -> Vec<ClientMessage> {
        match intent {
            ToolsIntent::Save => self.save(sim),
            ToolsIntent::SaveAs => {
                self.open_save_as(sim);
                Vec::new()
            }
            ToolsIntent::SaveNamed(name) => self.save_named(sim, &name),
            ToolsIntent::ConfirmReplace => {
                self.save_as = None;
                self.replace
                    .take()
                    .map(|name| self.save_message(name, true))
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

    fn select(&mut self, number: Option<u32>) {
        if self.selected != number {
            self.selected = number;
            self.fields
                .iter_mut()
                .for_each(|f| *f = FieldState::default());
            self.draft = None;
        }
    }

    fn move_selection(&mut self, sim: &Sim, delta: i32) {
        let Some(library) = self.current(sim) else {
            return;
        };
        let mut numbers: Vec<u32> = library.tools.iter().map(|tool| tool.number.0).collect();
        numbers.sort_unstable();
        let at = self
            .selected
            .and_then(|number| numbers.iter().position(|n| *n == number));
        let next = match at {
            Some(at) => at
                .saturating_add_signed(delta.signum() as isize)
                .min(numbers.len().saturating_sub(1)),
            None => 0,
        };
        if let Some(number) = numbers.get(next) {
            self.select(Some(*number));
        }
    }

    /// One edit of the whole library: `make` gets the values and the selected number and gives the new values and the tool that is
    /// selected after them (`None`: nothing to do).
    fn edit(
        &mut self,
        sim: &Sim,
        make: impl Fn(&LibraryValues, Option<u32>) -> Option<(LibraryValues, u32)>,
    ) -> Vec<ClientMessage> {
        let Some(library) = self.current(sim) else {
            return Vec::new();
        };
        match make(&library, self.selected) {
            Some((values, selected)) => self.commit(sim, values, Some(selected)),
            None => Vec::new(),
        }
    }

    fn commit(
        &mut self,
        sim: &Sim,
        values: LibraryValues,
        selected: Option<u32>,
    ) -> Vec<ClientMessage> {
        let Some(before) = self.current(sim) else {
            return Vec::new();
        };
        if Self::editable(sim).is_err() || values == before {
            return Vec::new();
        }
        self.history.record(before);
        self.select_after(selected);
        self.send(values)
    }

    fn select_after(&mut self, selected: Option<u32>) {
        self.fields
            .iter_mut()
            .for_each(|f| *f = FieldState::default());
        self.draft = None;
        if selected.is_some() {
            self.selected = selected;
        }
    }

    fn send(&mut self, values: LibraryValues) -> Vec<ClientMessage> {
        self.optimistic = Some(values.clone());
        self.in_flight += 1;
        vec![ClientMessage::SetTools { library: values }]
    }

    fn step(&mut self, sim: &Sim, undo: bool) -> Vec<ClientMessage> {
        let (Some(current), true) = (self.current(sim), Self::editable(sim).is_ok()) else {
            return Vec::new();
        };
        let wanted = if undo {
            self.history.undo(current)
        } else {
            self.history.redo(current)
        };
        match wanted {
            Some(values) => {
                // The selected tool may be gone in the values it goes back to.
                if self
                    .selected
                    .is_some_and(|n| !values.tools.iter().any(|t| t.number == ToolNumber(n)))
                {
                    self.selected = None;
                }
                self.fields
                    .iter_mut()
                    .for_each(|f| *f = FieldState::default());
                self.draft = None;
                self.send(values)
            }
            None => Vec::new(),
        }
    }

    fn typed(&mut self, sim: &Sim, field: ToolField, text: &str) -> Vec<ClientMessage> {
        let Some(library) = self.current(sim) else {
            return Vec::new();
        };
        // The title needs no selected tool.
        let Some(number) = self.selected.or((field == ToolField::Title).then_some(0)) else {
            return Vec::new();
        };
        let outcome = fields::commit_text(&library, number, field, text);
        self.finish_typed(sim, field, text, outcome)
    }

    fn finish_typed(
        &mut self,
        sim: &Sim,
        field: ToolField,
        text: &str,
        outcome: Typed,
    ) -> Vec<ClientMessage> {
        let state = &mut self.fields[field.index()];
        match outcome {
            Typed::Unchanged => {
                *state = FieldState::default();
                self.draft = None;
                Vec::new()
            }
            Typed::Invalid(error) => {
                *state = FieldState {
                    text: Some(text.to_owned()),
                    error: Some(error),
                };
                Vec::new()
            }
            Typed::Send(values, number) => {
                *state = FieldState::default();
                let selected = (field != ToolField::Title).then_some(number);
                self.commit(sim, values, selected)
            }
        }
    }

    /// A keystroke: the field's text is kept, its error shown at once, and the preview follows when the text is valid.
    fn draft_text(&mut self, sim: &Sim, field: ToolField, text: &str) {
        let Some(library) = self.current(sim) else {
            return;
        };
        let number = self.selected.unwrap_or(0);
        let error = match fields::commit_text(&library, number, field, text) {
            Typed::Invalid(error) => Some(error),
            _ => None,
        };
        self.fields[field.index()] = FieldState {
            text: Some(text.to_owned()),
            error,
        };
        if field != ToolField::Title
            && let Some(tool) = self.draft.clone().or_else(|| self.selected_tool(sim))
        {
            self.draft = Some(fields::drafted(&tool, field, text));
        }
    }

    fn save_message(&mut self, name: String, replace: bool) -> ClientMessage {
        self.saving = (!replace).then(|| name.clone());
        ClientMessage::SaveTools { name, replace }
    }

    fn save(&mut self, sim: &Sim) -> Vec<ClientMessage> {
        let Some(library) = &sim.library else {
            return Vec::new();
        };
        match library.name.clone() {
            // Save on the library's own file asks nothing.
            Some(name) => vec![self.save_message(name, true)],
            None => {
                self.open_save_as(sim);
                Vec::new()
            }
        }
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
        vec![self.save_message(name.to_owned(), own)]
    }

    /// Asks "Discard changes?" when the library is unsaved, else does what was asked.
    fn guarded(&mut self, sim: &Sim, pending: Pending) -> Vec<ClientMessage> {
        if Self::editable(sim).is_err() {
            return Vec::new();
        }
        if sim.library_dirty() {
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
}

/// The requests of this frame for the Tools tab, filled by keys and egui.
#[derive(Resource, Default, Debug)]
pub struct ToolsIntents(pub Vec<ToolsIntent>);

/// Whether a request replaces the setup and so asks "Discard changes?" while the library is unsaved.
#[must_use]
pub fn guards(intent: Intent) -> bool {
    matches!(
        intent,
        Intent::Choose(..) | Intent::OpenSetup | Intent::OpenRecent(_)
    )
}

impl ToolsUi {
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

/// Runs the requests of this frame through the Tools tab's state and sends what they become.
pub fn apply_tools_intents(
    mut intents: ResMut<ToolsIntents>,
    sim: Res<Sim>,
    outbox: Res<crate::scene::Outbox>,
    mut ui: ResMut<ToolsUi>,
    mut column: ResMut<crate::left_column::LeftColumn>,
    mut main: ResMut<crate::controls::Intents>,
) {
    for message in ui.sync(&sim) {
        // The link only ends with the app.
        drop(outbox.0.send(message));
    }
    for intent in std::mem::take(&mut intents.0) {
        // A library that has no name needs one: the Tools tab shows the name field.
        if matches!(intent, ToolsIntent::SaveLibraryThenRetry(_)) {
            column.show(crate::left_column::LeftTab::Tools);
        }
        for message in ui.handle(intent, &sim) {
            drop(outbox.0.send(message));
        }
        if let Some(request) = ui.passthrough {
            main.0.push(request);
        }
    }
}

/// The library choice's text: the file name, `unsaved` for one that was never saved, a dot while it has changes.
#[must_use]
pub fn choice_title(sim: &Sim) -> String {
    match &sim.library {
        None => crate::setup_panel::choice(sim, crate::controls::ConfigKind::Tools),
        Some(library) => {
            let name = library.name.as_deref().unwrap_or("unsaved");
            if library.dirty {
                format!("{name} \u{2022}")
            } else {
                name.to_owned()
            }
        }
    }
}
