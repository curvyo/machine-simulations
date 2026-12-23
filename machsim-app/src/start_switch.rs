//! Switching the setup of a run from the start screen (spec s9ke part C): opening the screen over a run with the run's setup
//! chosen, telling "only the machine changed" (one `Configure`) from every other change (one `Open`), and what asks "Discard
//! changes?" first.
//!
//! Pure, like [`crate::start_screen`]: no egui, no Bevy systems.

use machsim_core::open::listen_address;
use machsim_core::recent::RecentSetup;
use machsim_core::stream::{ClientMessage, Pace, SenderRequest};

use crate::model::Sim;
use crate::start_screen::{Choice, StartScreen};

/// What a choice other than the machine comes to: the controller (or Recording), the pace where the controller lets the
/// customer choose it, and what plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fields {
    /// The controller, or Recording.
    pub choice: Option<Choice>,
    /// The pace, for a controller whose pace is free.
    pub pace: Option<Pace>,
    /// The file or path, or the sender request.
    pub what: What,
}

/// What plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// Nothing is chosen.
    Nothing,
    /// A file of `programs/` or a path.
    File(String),
    /// A sender, as requested.
    Sender(SenderRequest),
}

/// The run the screen was opened over: its machine and its other choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    /// The machine in use (`Hello.config.machine`).
    pub machine: Option<String>,
    /// Everything else.
    pub fields: Fields,
}

impl StartScreen {
    /// The choices other than the machine, as the `Open` would carry them.
    #[must_use]
    pub fn fields(&self, sim: &Sim) -> Fields {
        let what = if self.sender_chosen() {
            What::Sender(self.sender_request())
        } else {
            self.file().map_or(What::Nothing, What::File)
        };
        Fields {
            choice: self.choice,
            pace: self.pace_is_free(sim).then_some(self.pace),
            what,
        }
    }

    /// Shows the screen over a run: the search and the filters are emptied so that the machine in use is in the list, its setup
    /// is chosen, and the keyboard focus goes to the search, or to the machine list when `machines` (the Files section's machine
    /// button).
    pub fn open_over(&mut self, sim: &Sim, machines: bool) {
        self.shown = true;
        self.fresh = true;
        self.opening = false;
        self.pending = None;
        self.tools_pick = None;
        self.search.clear();
        self.filters = crate::start_machines::Filters::default();
        if let (Some(run), Some(info)) = (&sim.start.run, &sim.info) {
            self.prefill(run, info.config.machine.as_deref(), sim);
        }
        self.recent_row = None;
        self.recent_focus = false;
        self.recent_ask = false;
        self.scroll_machine = true;
        (self.ask_search, self.ask_machines) = (!machines, machines);
    }

    /// Remembers the setup the screen was just filled from.
    pub(crate) fn note_base(&mut self, sim: &Sim) {
        self.base = Some(Base {
            machine: self.machine.clone(),
            fields: self.fields(sim),
        });
    }

    /// The run the screen was opened over, while the server still has one: an idle server has nothing to `Configure`.
    #[must_use]
    pub fn base_over_run(&self, sim: &Sim) -> Option<&Base> {
        self.base.as_ref().filter(|_| {
            sim.info
                .as_ref()
                .is_some_and(|info| info.source != machsim_core::stream::Source::None)
        })
    }

    /// The message a press of Open sends: one `Configure` when the screen was opened over a run and only the machine was
    /// changed (and no library was picked), else `open` itself.
    #[must_use]
    pub fn switch_message(&self, open: ClientMessage, sim: &Sim) -> ClientMessage {
        let (Some(base), Some(machine)) = (self.base_over_run(sim), &self.machine) else {
            return open;
        };
        let only_machine = base.machine.as_ref() != Some(machine)
            && base.fields == self.fields(sim)
            && self.tools_pick.is_none();
        if only_machine {
            ClientMessage::Configure {
                machine: Some(machine.clone()),
                tools: None,
                material: None,
                job: None,
            }
        } else {
            open
        }
    }
}

impl StartScreen {
    /// `setup` as the recent file keeps it: the address of a running sender that the empty field stood for is not part of it
    /// (reopening it gets a free port again, spec 2vw2 criterion 30).
    #[must_use]
    pub fn without_kept(&self, mut setup: RecentSetup) -> RecentSetup {
        if self.tcp.trim().is_empty()
            && let Some(sender) = &mut setup.sender
        {
            sender.tcp = None;
        }
        setup
    }
}

/// Whether sending `message` would lose unsaved work: the tool library or its magazine slots (the server replaces both by what
/// the files say on `Open` and `Configure`), or the job's edited values when a job is loaded by name.
#[must_use]
pub fn loses_work(sim: &Sim, message: &ClientMessage) -> bool {
    sim.tools_dirty()
        || (sim.job.dirty && matches!(message, ClientMessage::Open { job: Some(_), .. }))
}

/// The address of the sender run to keep: its bound address, when the request did not name a fixed port.
#[must_use]
pub fn kept_address(request: &SenderRequest, bound: Option<&str>) -> Option<String> {
    let fixed = request
        .tcp
        .as_deref()
        .and_then(listen_address)
        .is_some_and(|address| address.port() != 0);
    if fixed {
        None
    } else {
        bound.map(str::to_owned)
    }
}
