//! The state of the start screen and what choosing does to it (spec s9ke part B): the selected machine, the controller,
//! what plays, the sender fields, the recent setups, and the answer of the last `Open`.
//!
//! Pure: no egui, no Bevy systems. The panel draws this state; the plugin sends the `Open` it makes.

use bevy::prelude::Resource;
use machsim_core::open::OpenField;
use machsim_core::recent::RecentSetup;
use machsim_core::stream::{ControllerId, Pace, RunInfo};

use crate::model::Sim;
use crate::start_machines::{Filters, Row, rows, visible};

/// What the controller section has chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// A live run on this controller.
    Controller(ControllerId),
    /// A recorded run.
    Recording,
}

/// What plays on a controller.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Play {
    /// Nothing chosen yet.
    #[default]
    Nothing,
    /// "Nothing: a sender connects".
    Sender,
    /// A file of `programs/` (or of the recordings).
    File(String),
}

/// The answer of a refused `Open`: the text and the field it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// The server's text.
    pub text: String,
    /// The part of the screen that gets the error border.
    pub field: Option<OpenField>,
}

/// The start screen.
// Each switch (shown, the pty and network boxes, opening, the recent focus, fresh) is a fact of its own.
#[allow(clippy::struct_excessive_bools)]
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct StartScreen {
    /// The screen is shown.
    pub shown: bool,
    /// The search text.
    pub search: String,
    /// The filters of the machine list.
    pub filters: Filters,
    /// The machine chosen: a file stem or `db:<id>`.
    pub machine: Option<String>,
    /// The controller, or Recording.
    pub choice: Option<Choice>,
    /// Real time or fast; only grblHAL lets the customer choose.
    pub pace: Pace,
    /// What plays.
    pub play: Play,
    /// The Path field: an absolute path of a program or a recording.
    pub path: String,
    /// The sender's TCP address as typed; empty is `127.0.0.1` with a free port.
    pub tcp: String,
    /// A pty as well.
    pub pty: bool,
    /// The sender port may be reachable from the network.
    pub network: bool,
    /// The recent setups, newest first.
    pub recent: Vec<RecentSetup>,
    /// The recent setup that is selected.
    pub recent_row: Option<usize>,
    /// Enter opens the selected recent setup (the recent list has the focus).
    pub recent_focus: bool,
    /// The recent list is to get the keyboard focus: asked of egui each frame until it has it (a screen that was just
    /// prepared).
    pub recent_ask: bool,
    /// An `Open` was sent and has not been answered.
    pub opening: bool,
    /// The last refusal, until the next change.
    pub refused: Option<Refused>,
    /// The setup the last `Open` asked for, remembered when it succeeds.
    pub pending: Option<RecentSetup>,
    /// The screen was shown for the server's idle state and not yet prepared (selection, focus).
    pub fresh: bool,
    /// The row whose disabled-row tooltip is shown without hovering (the screenshot step `hint`).
    pub hint: Option<String>,
    /// A library picked in the Tools drop-down for this `Open` only; none while the machine's own (or the one in use) applies.
    pub tools_pick: Option<String>,
    /// The setup of the run the screen was opened over (spec s9ke part C): what "only the machine changed" is measured against.
    pub base: Option<crate::start_switch::Base>,
    /// "Discard changes?" is asked of the `Open` that would lose unsaved work: the recent setup it is for, or `None` for the form.
    pub discard: Option<Option<usize>>,
    /// The search field is to get the keyboard focus (the screen was opened over a run): asked each frame until it has it.
    pub ask_search: bool,
    /// The machine list is to get the keyboard focus (the Files section's machine button).
    pub ask_machines: bool,
    /// The machine list scrolls the selected machine into view once more (the screen was opened over a run).
    pub scroll_machine: bool,
    /// The address the sender run holds now, used when the TCP field is empty: the same address keeps the bound port.
    pub tcp_kept: Option<String>,
}

impl Default for StartScreen {
    fn default() -> StartScreen {
        StartScreen {
            shown: false,
            search: String::new(),
            filters: Filters::default(),
            machine: None,
            choice: None,
            pace: Pace::RealTime,
            play: Play::Nothing,
            path: String::new(),
            tcp: String::new(),
            pty: false,
            network: false,
            recent: Vec::new(),
            recent_row: None,
            recent_focus: false,
            recent_ask: false,
            opening: false,
            refused: None,
            pending: None,
            fresh: false,
            hint: None,
            tools_pick: None,
            base: None,
            discard: None,
            ask_search: false,
            ask_machines: false,
            scroll_machine: false,
            tcp_kept: None,
        }
    }
}

impl StartScreen {
    /// A change of any choice takes the error away.
    fn changed(&mut self) {
        self.refused = None;
        self.recent_focus = false;
        self.discard = None;
    }

    /// The search text changed.
    pub fn set_search(&mut self, text: String) {
        self.search = text;
        self.changed();
    }

    /// Empties the search and the filters (the Clear filters button).
    pub fn clear_filters(&mut self) {
        self.search.clear();
        self.filters = Filters::default();
    }

    /// Chooses the machine of row `id` (the default combination of an entry with variants); the controller keeps its
    /// choice, the machine's own is preselected when none is.
    pub fn select_machine(&mut self, id: &str, sim: &Sim) {
        self.changed();
        let row = rows(sim).into_iter().find(|row| row.id == id);
        // The row already chosen keeps its combination: a click on it must not drop the variants picked.
        let kept = self
            .machine
            .as_deref()
            .filter(|machine| row.as_ref().is_some_and(|row| row.holds(machine)))
            .map(str::to_owned);
        let machine = kept.unwrap_or_else(|| {
            row.map_or_else(|| id.to_owned(), |row| row.default_machine().to_owned())
        });
        // The library picked for this Open goes back to the machine's own when another machine is chosen.
        if self.machine.as_deref().map(crate::start_tools::memory_name)
            != Some(crate::start_tools::memory_name(&machine))
        {
            self.tools_pick = None;
        }
        self.machine = Some(machine);
        if self.choice.is_none() {
            self.choice = self.preferred_controller(sim);
        }
        self.keep_play_valid(sim);
    }

    /// Chooses variant `variant` on axis `axis` of the selected entry; the machine becomes that combination.
    pub fn choose_variant(&mut self, axis: usize, variant: &str, sim: &Sim) {
        let Some(machine) = self.machine.clone() else {
            return;
        };
        let Some(row) = self.selected_row(sim) else {
            return;
        };
        if let Some(combo) = row.with_choice(&machine, axis, variant) {
            self.changed();
            self.machine = Some(combo.id.clone());
        }
    }

    /// The row of the selected machine, if the lists have it: for a combination the row of its entry.
    #[must_use]
    pub fn selected_row(&self, sim: &Sim) -> Option<Row> {
        let id = self.machine.as_deref()?;
        rows(sim).into_iter().find(|row| row.holds(id))
    }

    /// The controller to preselect for the selected machine: grblHAL for a GRBL or grblHAL entry (when built), none for a file.
    #[must_use]
    pub fn preferred_controller(&self, sim: &Sim) -> Option<Choice> {
        let row = self.selected_row(sim)?;
        row.controller?;
        let built = sim
            .start
            .controllers
            .iter()
            .any(|info| info.name == ControllerId::Grblhal && info.available);
        built.then_some(Choice::Controller(ControllerId::Grblhal))
    }

    /// Chooses a controller or Recording; what played before stays when it still fits.
    pub fn choose(&mut self, choice: Choice, sim: &Sim) {
        self.changed();
        self.choice = Some(choice);
        self.keep_play_valid(sim);
    }

    /// Chooses the pace of a grblHAL run.
    pub fn set_pace(&mut self, pace: Pace) {
        self.changed();
        self.pace = pace;
    }

    /// Chooses a file of the list; the Path field is emptied.
    pub fn choose_file(&mut self, name: &str) {
        self.changed();
        self.play = Play::File(name.to_owned());
        self.path.clear();
    }

    /// Chooses "Nothing: a sender connects".
    pub fn choose_sender(&mut self) {
        self.changed();
        self.play = Play::Sender;
        self.path.clear();
    }

    /// Types in the Path field; the list row is deselected.
    pub fn set_path(&mut self, text: String) {
        self.changed();
        if !text.is_empty() {
            self.play = Play::Nothing;
        }
        self.path = text;
    }

    /// Keeps the chosen file only while the list for the chosen kind has it, and a sender only for a controller that has one.
    fn keep_play_valid(&mut self, sim: &Sim) {
        let programs = &sim.start.programs;
        self.play = match (&self.play, self.choice) {
            (Play::File(name), Some(Choice::Controller(_))) if programs.gcode.contains(name) => {
                self.play.clone()
            }
            (Play::File(name), Some(Choice::Recording)) if programs.recordings.contains(name) => {
                self.play.clone()
            }
            (Play::Sender, Some(Choice::Controller(id))) if id.sender() => Play::Sender,
            _ => Play::Nothing,
        };
    }

    /// Selects `index` of the recent setups.
    pub fn select_recent(&mut self, index: usize) {
        self.refused = None;
        self.discard = None;
        self.recent_row = Some(index).filter(|index| *index < self.recent.len());
        self.recent_focus = self.recent_row.is_some();
    }

    /// Prepares the screen when it opens for an idle server: the first recent setup is selected and has the focus, so that
    /// Enter reopens yesterday's setup.
    pub fn prepare(&mut self) {
        if self.fresh {
            return;
        }
        self.fresh = true;
        self.refused = None;
        self.opening = false;
        self.select_recent(0);
        self.recent_ask = self.recent_row.is_some();
    }

    /// The screen is closed; the next opening prepares it again.
    pub fn close(&mut self) {
        self.shown = false;
        self.fresh = false;
        self.recent_ask = false;
        self.opening = false;
        self.discard = None;
        self.base = None;
        self.tcp_kept = None;
        self.ask_search = false;
        self.ask_machines = false;
    }

    /// Fills the choices from how the current run was opened (the screen opened over a run).
    pub fn prefill(&mut self, run: &RunInfo, machine: Option<&str>, sim: &Sim) {
        self.refused = None;
        self.tcp_kept = None;
        self.machine = machine.map(str::to_owned);
        self.choice = Some(match run.controller {
            Some(id) => Choice::Controller(id),
            None => Choice::Recording,
        });
        self.pace = run.pace;
        self.path.clear();
        self.play = match (&run.program, &run.recording, &run.sender) {
            (_, _, Some(sender)) => {
                self.tcp = sender.tcp.clone().unwrap_or_default();
                self.pty = sender.pty;
                self.network = sender.open_to_network;
                // A request without a fixed port would bind a new port; the address the run holds is kept instead.
                self.tcp_kept = crate::start_switch::kept_address(
                    sender,
                    sim.sender.as_ref().and_then(|held| held.tcp.as_deref()),
                );
                Play::Sender
            }
            (Some(name), _, _) | (_, Some(name), _) => Play::File(name.clone()),
            _ => Play::Nothing,
        };
        if let Play::File(name) = &self.play {
            let listed = sim.start.programs.gcode.contains(name)
                || sim.start.programs.recordings.contains(name);
            if !listed {
                // A server started with flags names the file as it was typed; an `Open` wants an absolute path.
                self.path = absolute(name);
                self.play = Play::Nothing;
            }
        }
        self.note_base(sim);
    }

    /// The machines in the list now (after the search and the filters).
    #[must_use]
    pub fn visible_rows(&self, sim: &Sim) -> Vec<Row> {
        let all = rows(sim);
        visible(&all, &self.search, &self.filters)
            .into_iter()
            .cloned()
            .collect()
    }
}

/// `name` as an absolute path: a file the server does not list is a path relative to the folder the app (and so the server it
/// started) runs in.
fn absolute(name: &str) -> String {
    let path = std::path::Path::new(name);
    if path.is_absolute() {
        return name.to_owned();
    }
    std::env::current_dir().map_or_else(
        |_| name.to_owned(),
        |dir| dir.join(path).display().to_string(),
    )
}
