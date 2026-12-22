//! The job's numbers as the app edits them: typed fields, the undo history, and what each request becomes (spec hzak).
//!
//! No window and no Bevy systems: [`JobUi::handle`] turns a request and the folded stream into control messages.

use bevy::prelude::Resource;
use machsim_core::Mm;
use machsim_core::job::{Anchor, JobValues, StockField, valid_name};
use machsim_core::stream::ClientMessage;

use crate::model::Sim;
pub use crate::pad_field::{PAD_FIELDS, PadField, commit_pad_text, pad_index_of, with_pad_field};
use crate::pad_pick::follow_stock;

/// The undo history keeps at most this many steps.
pub const HISTORY_MAX: usize = 50;
/// The fields of the Stock section, in the order they are shown.
pub const FIELDS: [StockField; 5] = [
    StockField::X,
    StockField::Y,
    StockField::Length,
    StockField::Width,
    StockField::Thickness,
];

/// A number in its shortest form with at most three decimals (`160`, `0.15`, `-2`).
#[must_use]
pub fn format_mm(value: f64) -> String {
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" || text.is_empty() {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// What a typed text becomes.
#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    /// The text is the value already there.
    Unchanged,
    /// The job with the new value.
    Send(JobValues),
    /// Not a number in the field's range; the text says the range.
    Invalid(String),
}

/// The job with `field` set to `value`; the thickness moves only the top (the bottom stays). `None` without a stock.
#[must_use]
pub fn with_field(values: &JobValues, field: StockField, value: f64) -> Option<JobValues> {
    let mut out = values.clone();
    let stock = out.stock.as_mut()?;
    match field {
        StockField::X => stock.x = Mm(value),
        StockField::Y => stock.y = Mm(value),
        StockField::Length => stock.length = Mm(value),
        StockField::Width => stock.width = Mm(value),
        StockField::Thickness => {
            let bottom = stock.top_z.0 - stock.thickness.0;
            stock.thickness = Mm(value);
            stock.top_z = Mm(bottom + value);
        }
    }
    Some(out)
}

/// What `text` typed into `field` means for the job `values`.
#[must_use]
pub fn commit_text(values: &JobValues, field: StockField, text: &str) -> Typed {
    let Some(stock) = &values.stock else {
        return Typed::Unchanged;
    };
    let typed = text.trim().trim_end_matches("mm").trim();
    let Some(value) = typed.parse::<f64>().ok().filter(|v| field.allows(*v)) else {
        return Typed::Invalid(field.range_text());
    };
    // The field shows at most three decimals: the text it showed is no edit, whatever lies behind the rounding.
    if (field.get(stock).0 - value).abs() < 1e-9 || typed == format_mm(field.get(stock).0) {
        return Typed::Unchanged;
    }
    with_field(values, field, value).map_or(Typed::Unchanged, Typed::Send)
}

/// The values before each edit, for Ctrl+Z, and the values undone, for Ctrl+Shift+Z (the job's, or the tool library's).
#[derive(Clone, Debug, PartialEq)]
pub struct History<T = JobValues> {
    undo: Vec<T>,
    redo: Vec<T>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        History {
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

impl<T> History<T> {
    /// An edit is made from `before`: it can be undone, and nothing is left to redo.
    pub fn record(&mut self, before: T) {
        self.undo.push(before);
        if self.undo.len() > HISTORY_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Takes back the last `record`, as when the server refused the edit.
    pub fn rollback(&mut self) {
        self.undo.pop();
    }

    /// The values before the last edit; `current` becomes redoable.
    pub fn undo(&mut self, current: T) -> Option<T> {
        let previous = self.undo.pop()?;
        self.redo.push(current);
        Some(previous)
    }

    /// The values the last undo took back; `current` becomes undoable.
    pub fn redo(&mut self, current: T) -> Option<T> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }

    /// Forgets everything (another job was loaded).
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// Steps that can be undone.
    #[must_use]
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Steps that can be redone.
    #[must_use]
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }
}

/// What a person asked for in the Job panel or with a key.
#[derive(Clone, Debug, PartialEq)]
pub enum JobIntent {
    /// New job values from a drag, a nudge or a field.
    Commit(JobValues),
    /// Text left or confirmed in a field.
    Typed(StockField, String),
    /// Esc in a field.
    Revert(StockField),
    /// Text left or confirmed in a pad field.
    TypedPad(PadField, String),
    /// Esc in a pad field.
    RevertPad(PadField),
    /// A point of the work-zero picker.
    Anchor(Anchor),
    /// The tool in the spindle at the start (spec hzak, part C).
    StartTool(u32),
    /// Stop at a manual tool change (the checkbox).
    Confirm(bool),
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
    /// A new, unsaved job.
    New,
    /// Another job file.
    Load(String),
    /// Read the files again.
    Reload,
    /// Discard in the "Discard changes?" row.
    Discard,
    /// Cancel or Esc in the "Discard changes?" row.
    CancelDiscard,
    /// "Save setup as file" (spec 2vw2 part C).
    Setup(crate::setup_save::SetupIntent),
    /// A request of the Tools tab; the system that runs the intents hands it to [`crate::tools_edit::ToolsUi`].
    Tools(crate::tools_edit::ToolsIntent),
}

/// A request that would lose unsaved changes and waits for the answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    /// A new job.
    New,
    /// This job file.
    Load(String),
    /// Reading the files again.
    Reload,
}

/// What one field shows: its text while it is being edited, and the range when the text is wrong.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldState {
    /// The text the person typed; `None` shows the value of the job.
    pub text: Option<String>,
    /// The range of the field, shown below it while the text is wrong.
    pub error: Option<String>,
}

/// The panel's own state: fields, history, the questions it asks, and what it believes the job to be.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct JobUi {
    /// The five fields of the Stock section.
    pub fields: [FieldState; 5],
    /// The four fields of the Probes section.
    pub pad_fields: [FieldState; 4],
    /// Undo and redo.
    pub history: History,
    /// "Discard changes?" waits for this.
    pub discard: Option<Pending>,
    /// The Laser section's Frame toggle: the travel and marked boxes are drawn (spec qrdr criterion 30).
    pub frame_boxes: bool,
    /// The "Save as" name field is open with this text.
    pub save_as: Option<String>,
    /// "Replace `name`?" waits for an answer.
    pub replace: Option<String>,
    /// The rule of the name field, shown only while the text breaks it.
    pub name_error: Option<String>,
    /// The "Save setup as file" row and its result.
    pub setup_save: crate::setup_save::SetupSave,
    /// What was sent last and no answer has changed yet; the next edit starts from it.
    optimistic: Option<JobValues>,
    /// `SetJob` messages sent whose answer (`Hello`, `Job` or `Error job`) has not come yet.
    in_flight: u32,
    /// The name field has just opened and takes the focus once.
    pub name_focus: bool,
    seen_serial: u32,
    seen_errors: u32,
}

impl JobUi {
    /// The intents that commit every text that was typed and not yet sent: what leaving a field does when the field is
    /// no longer drawn in the frame of the click (another tab, a collapsed section) and cannot report it itself.
    #[must_use]
    pub fn pending(&self) -> Vec<JobIntent> {
        let stock = FIELDS
            .iter()
            .zip(&self.fields)
            .filter_map(|(field, state)| {
                let text = state.text.clone().filter(|_| state.error.is_none())?;
                Some(JobIntent::Typed(*field, text))
            });
        let pads = PAD_FIELDS
            .iter()
            .zip(&self.pad_fields)
            .filter_map(|(field, state)| {
                let text = state.text.clone().filter(|_| state.error.is_none())?;
                Some(JobIntent::TypedPad(*field, text))
            });
        stock.chain(pads).collect()
    }

    /// The job values the next edit starts from.
    #[must_use]
    pub fn current(&self, sim: &Sim) -> JobValues {
        self.optimistic
            .clone()
            .unwrap_or_else(|| sim.job.values.clone())
    }

    /// Follows the stream: a new `Hello` or `Job` ends what was believed, an `Error job` takes the edit back.
    pub fn sync(&mut self, sim: &Sim) {
        if self.seen_serial != sim.job_serial {
            // One answer per `SetJob` (several can arrive in one frame): the values of the last one stay believed
            // until its answer has come.
            let answers = sim.job_serial.wrapping_sub(self.seen_serial);
            self.seen_serial = sim.job_serial;
            self.in_flight = self.in_flight.saturating_sub(answers);
            if self.in_flight == 0 {
                self.optimistic = None;
            }
            for field in self.fields.iter_mut().chain(&mut self.pad_fields) {
                field.text = None;
                field.error = None;
            }
        }
        if self.seen_errors != sim.job_errors {
            let refused = sim.job_errors.wrapping_sub(self.seen_errors);
            self.seen_errors = sim.job_errors;
            self.in_flight = self.in_flight.saturating_sub(refused);
            if self.in_flight == 0 {
                self.optimistic = None;
            }
            for _ in 0..refused {
                self.history.rollback();
            }
        }
    }

    fn send(&mut self, values: JobValues) -> Vec<ClientMessage> {
        self.optimistic = Some(values.clone());
        self.in_flight += 1;
        vec![ClientMessage::SetJob { job: values }]
    }

    fn commit(&mut self, sim: &Sim, values: JobValues) -> Vec<ClientMessage> {
        if sim.job_editable().is_err() || values == self.current(sim) {
            return Vec::new();
        }
        // A plate that lies on the block moves with it, in the same edit.
        let plate = sim
            .info
            .as_ref()
            .and_then(|info| info.probes.plate)
            .map(|plate| (plate.width.0, plate.depth.0));
        let values = follow_stock(&self.current(sim), values, plate);
        self.history.record(self.current(sim));
        self.send(values)
    }

    /// What the control messages of `intent` are; the panel's own state changes as well.
    pub fn handle(&mut self, intent: JobIntent, sim: &Sim) -> Vec<ClientMessage> {
        match intent {
            JobIntent::Commit(values) => self.commit(sim, values),
            JobIntent::Typed(field, text) => self.typed(sim, field, &text),
            JobIntent::Revert(field) => {
                self.fields[index_of(field)] = FieldState::default();
                Vec::new()
            }
            JobIntent::TypedPad(field, text) => self.typed_pad(sim, field, &text),
            JobIntent::Anchor(anchor) => {
                let mut values = self.current(sim);
                values.anchor = anchor;
                self.commit(sim, values)
            }
            JobIntent::StartTool(tool) => {
                let values = crate::tool_pick::with_start_tool(&self.current(sim), tool);
                self.commit(sim, values)
            }
            JobIntent::Confirm(confirm) => {
                let mut values = self.current(sim);
                values.confirm = confirm;
                self.commit(sim, values)
            }
            JobIntent::RevertPad(field) => {
                self.pad_fields[pad_index_of(field)] = FieldState::default();
                Vec::new()
            }
            JobIntent::Undo if sim.job_editable().is_ok() => {
                let current = self.current(sim);
                self.history
                    .undo(current)
                    .map_or_else(Vec::new, |v| self.send(v))
            }
            JobIntent::Redo if sim.job_editable().is_ok() => {
                let current = self.current(sim);
                self.history
                    .redo(current)
                    .map_or_else(Vec::new, |v| self.send(v))
            }
            JobIntent::Undo | JobIntent::Redo => Vec::new(),
            JobIntent::Save => self.save(sim),
            JobIntent::SaveAs => {
                self.save_as = Some(sim.job.name.clone().unwrap_or_default());
                self.name_focus = true;
                Vec::new()
            }
            JobIntent::SaveNamed(name) => self.save_named(sim, &name),
            JobIntent::ConfirmReplace => {
                self.save_as = None;
                self.replace
                    .take()
                    .map(|name| ClientMessage::SaveJob { name })
                    .into_iter()
                    .collect()
            }
            JobIntent::CancelSave => {
                (self.save_as, self.replace, self.name_error) = (None, None, None);
                Vec::new()
            }
            JobIntent::New => self.guarded(sim, Pending::New),
            JobIntent::Load(name) => self.guarded(sim, Pending::Load(name)),
            JobIntent::Reload => self.guarded(sim, Pending::Reload),
            JobIntent::Discard => self
                .discard
                .take()
                .map_or_else(Vec::new, |p| self.perform(p)),
            JobIntent::CancelDiscard => {
                self.discard = None;
                Vec::new()
            }
            JobIntent::Setup(crate::setup_save::SetupIntent::Open)
                if crate::setup_save::can_save(sim).is_err() =>
            {
                Vec::new()
            }
            JobIntent::Tools(_) => Vec::new(),
            JobIntent::Setup(intent) => {
                let listed: &[String] = sim.info.as_ref().map_or(&[], |i| &i.available.scenarios);
                self.setup_save
                    .handle(intent, |name| sim.start.scenario_exists(listed, name))
            }
        }
    }

    fn typed(&mut self, sim: &Sim, field: StockField, text: &str) -> Vec<ClientMessage> {
        let outcome = commit_text(&self.current(sim), field, text);
        let state = &mut self.fields[index_of(field)];
        match outcome {
            Typed::Unchanged => {
                *state = FieldState::default();
                Vec::new()
            }
            Typed::Invalid(range) => {
                *state = FieldState {
                    text: Some(text.to_owned()),
                    error: Some(range),
                };
                Vec::new()
            }
            Typed::Send(values) => {
                *state = FieldState::default();
                self.commit(sim, values)
            }
        }
    }

    fn typed_pad(&mut self, sim: &Sim, field: PadField, text: &str) -> Vec<ClientMessage> {
        let outcome = commit_pad_text(&self.current(sim), field, text);
        let state = &mut self.pad_fields[pad_index_of(field)];
        match outcome {
            Typed::Unchanged => {
                *state = FieldState::default();
                Vec::new()
            }
            Typed::Invalid(range) => {
                *state = FieldState {
                    text: Some(text.to_owned()),
                    error: Some(range),
                };
                Vec::new()
            }
            Typed::Send(values) => {
                *state = FieldState::default();
                self.commit(sim, values)
            }
        }
    }

    fn save(&mut self, sim: &Sim) -> Vec<ClientMessage> {
        match &sim.job.name {
            Some(name) => vec![ClientMessage::SaveJob { name: name.clone() }],
            None => self.handle(JobIntent::SaveAs, sim),
        }
    }

    fn save_named(&mut self, sim: &Sim, name: &str) -> Vec<ClientMessage> {
        if !valid_name(name) {
            self.name_error = Some(machsim_core::job::NAME_RULE.to_owned());
            return Vec::new();
        }
        self.name_error = None;
        if sim.jobs.iter().any(|other| other == name) && sim.job.name.as_deref() != Some(name) {
            self.replace = Some(name.to_owned());
            return Vec::new();
        }
        self.save_as = None;
        vec![ClientMessage::SaveJob {
            name: name.to_owned(),
        }]
    }

    /// Asks "Discard changes?" when the job is unsaved, else does what was asked.
    fn guarded(&mut self, sim: &Sim, pending: Pending) -> Vec<ClientMessage> {
        // A live run's job is fixed and a lost link goes nowhere: the job choice is disabled, and so is this.
        if sim.job_editable().is_err() {
            return Vec::new();
        }
        if sim.job.dirty || sim.library_dirty() {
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
        match pending {
            Pending::New => vec![ClientMessage::NewJob],
            Pending::Reload => vec![ClientMessage::Reload],
            Pending::Load(name) => vec![ClientMessage::Configure {
                machine: None,
                tools: None,
                material: None,
                job: Some(name),
            }],
        }
    }
}

/// The position of `field` in [`FIELDS`].
#[must_use]
pub fn index_of(field: StockField) -> usize {
    FIELDS.iter().position(|f| *f == field).unwrap_or(0)
}
