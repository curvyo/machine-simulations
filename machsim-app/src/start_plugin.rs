//! Connects the start screen to the stream: shows it for an idle server, sends `Open`, remembers the setup that opened and
//! closes the screen at the `Hello` that follows (spec s9ke part B).

use std::path::PathBuf;

use bevy::prelude::*;
use machsim_core::recent::RecentSetup;
use machsim_core::stream::{ClientMessage, LiveState, Source};

use crate::clock::now_secs;
use crate::controls::{Intent, Intents};
use crate::model::{Connection, Sim};
use crate::recent_file;
use crate::scene::{Outbox, apply_intents};
use crate::start_open::{recent_missing, recent_open};
use crate::start_screen::StartScreen;
use crate::start_switch::loses_work;

/// Where the recent setups are kept; `None` keeps them in memory only.
#[derive(Resource, Clone, Debug, Default)]
pub struct RecentPath(pub Option<PathBuf>);

/// The last `Open` this app sent, for a server that is restarted idle.
#[derive(Resource, Debug, Default)]
pub struct LastOpen {
    /// The message.
    pub message: Option<ClientMessage>,
    /// The next `Hello` of an idle server is answered with it (the app restarted the server).
    pub resend: bool,
}

/// The keys of the start screen, with when each acts. A test lists them for duplicates (spec 8s5x criterion 23).
pub const START_KEYS: [(&str, &str); 12] = [
    (
        "Ctrl+O",
        "open the start screen (connected; not while a live run runs or holds)",
    ),
    (
        "Enter",
        "Open, or the recent setup that has the focus (the start screen is shown)",
    ),
    (
        "Esc",
        "answer Discard changes? with Cancel; else empty the search; else close the screen when a run exists",
    ),
    ("/", "focus the search (the start screen is shown)"),
    (
        "Tab",
        "next of Recent, Search, filters, machine list, Controller, Play, Sender port, Open",
    ),
    ("Shift+Tab", "previous of the same"),
    ("Up", "previous row of the focused list"),
    ("Down", "next row of the focused list"),
    ("Space", "choose the row or box that has the focus"),
    (
        "a letter or digit",
        "goes into the search (the machine list has the focus)",
    ),
    ("Shift+L", "show or hide the Server log"),
    ("Enter ", "Start server or Restart server (a card is shown)"),
];

/// The widgets that take the keyboard, in the order Tab visits them.
pub const TAB_ORDER: [&str; 11] = [
    "start-recent",
    "start-search",
    "start-filters",
    "start-machines",
    "start-controllers",
    "start-play",
    "start-path",
    "start-tcp",
    "start-pty",
    "start-network",
    "start-open",
];

/// Adds the systems of the start screen.
pub struct StartPlugin;

impl Plugin for StartPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StartScreen>()
            .init_resource::<RecentPath>()
            .init_resource::<LastOpen>()
            .add_systems(
                Update,
                (
                    start_sync.after(crate::scene::drain_inbox),
                    start_intents
                        .after(crate::scene_input::keys_to_intents)
                        .before(crate::server_plugin::serve_intents)
                        .before(apply_intents),
                ),
            );
    }
}

/// Whether the connected server has a run (`Hello.run`), or at least a source.
fn has_run(sim: &Sim) -> bool {
    sim.info
        .as_ref()
        .is_some_and(|info| info.source != Source::None)
}

/// A live run that runs or holds cannot be replaced (spec s9ke criterion 41).
#[must_use]
pub fn run_blocks_open(sim: &Sim) -> bool {
    matches!(sim.live, Some(LiveState::Running | LiveState::Held)) && sim.info.is_some()
}

/// Shows the screen for an idle server, applies the answer of the last `Open`, closes it when the server has no connection.
fn start_sync(
    sim: Res<Sim>,
    mut screen: ResMut<StartScreen>,
    path: Res<RecentPath>,
    mut last: ResMut<LastOpen>,
    outbox: Res<Outbox>,
    mut seen: Local<(u32, u32, bool, u32, u32)>,
) {
    if !seen.2 {
        seen.2 = true;
        if let Some(file) = &path.0 {
            screen.recent = recent_file::load(file);
        }
    }
    if sim.connection != Connection::Connected {
        if screen.shown {
            screen.close();
        }
        return;
    }
    if sim.start.open_errors != seen.1 {
        seen.1 = sim.start.open_errors;
        if let Some(text) = sim.start.open_error.clone() {
            screen.refuse(&text);
        }
    }
    if sim.start.config_errors != seen.4 {
        seen.4 = sim.start.config_errors;
        // A machine switch (`Configure`) the server refuses, such as a machine whose setter needs another controller.
        if screen.opening
            && let Some(text) = sim.start.config_error.clone()
        {
            screen.refuse(&text);
        }
    }
    if sim.start.running_errors != seen.3 {
        seen.3 = sim.start.running_errors;
        // The server refuses an `Open` while a live run runs or holds: the button must not stay on "Opening".
        if screen.opening
            && let Some(text) = sim.start.running_error.clone()
        {
            screen.refuse(&text);
        }
    }
    if sim.hello_serial == seen.0 {
        return;
    }
    seen.0 = sim.hello_serial;
    if has_run(&sim) {
        last.resend = false;
        if screen.opening {
            // The job the new run has (the one kept, or the one the recent setup names) is part of the setup.
            let job = sim.job.name.clone();
            let pending = screen.pending.take().map(|setup| RecentSetup {
                job: setup.job.or(job),
                ..setup
            });
            if let (Some(setup), Some(file)) = (pending.clone(), &path.0) {
                screen.recent = recent_file::push(file, &screen.recent, setup);
            } else if let Some(setup) = pending {
                screen.recent = machsim_core::recent::remember(&screen.recent, setup);
            }
            screen.close();
        }
    } else if let (true, Some(message)) = (last.resend, last.message.clone()) {
        // The server was restarted and is idle: it gets the setup it had.
        last.resend = false;
        screen.shown = true;
        screen.pending = None;
        screen.opening = outbox.0.send(message).is_ok();
    } else {
        screen.shown = true;
        screen.opening = false;
        screen.pending = None;
        // No run exists: what the screen was opened over is gone with it.
        screen.base = None;
        screen.tcp_kept = None;
        screen.prepare();
        if let Some(first) = screen.recent.first().cloned()
            && recent_missing(&first, &sim).is_none()
            && screen.machine.is_none()
        {
            screen.take_recent(&first);
        }
    }
}

/// Opens, and shows or hides, the screen on request.
fn start_intents(
    mut intents: ResMut<Intents>,
    sim: Res<Sim>,
    mut screen: ResMut<StartScreen>,
    outbox: Res<Outbox>,
    mut last: ResMut<LastOpen>,
) {
    let mine = |intent: &Intent| {
        matches!(
            intent,
            Intent::OpenSetup
                | Intent::OpenRecent(_)
                | Intent::ToggleStart
                | Intent::ServerPrimary
                | Intent::ChangeMachine
                | Intent::ConfirmDiscard
                | Intent::CancelDiscard
        )
    };
    let asked: Vec<Intent> = intents.0.iter().copied().filter(mine).collect();
    for intent in asked {
        match intent {
            // Enter belongs to the screen while it is shown; otherwise to the cards (the server plugin).
            Intent::ServerPrimary if screen.shown => {
                intents.0.retain(|other| *other != Intent::ServerPrimary);
                let first = screen.recent_focus.then_some(screen.recent_row).flatten();
                send(&sim, &mut screen, &outbox, &mut last, (first, false));
            }
            Intent::OpenSetup => {
                intents.0.retain(|other| *other != Intent::OpenSetup);
                send(&sim, &mut screen, &outbox, &mut last, (None, false));
            }
            Intent::OpenRecent(index) => {
                intents
                    .0
                    .retain(|other| !matches!(other, Intent::OpenRecent(_)));
                send(&sim, &mut screen, &outbox, &mut last, (Some(index), false));
            }
            Intent::ConfirmDiscard => {
                intents.0.retain(|other| *other != Intent::ConfirmDiscard);
                if let Some(recent) = screen.discard.take() {
                    send(&sim, &mut screen, &outbox, &mut last, (recent, true));
                }
            }
            Intent::CancelDiscard => {
                intents.0.retain(|other| *other != Intent::CancelDiscard);
                screen.discard = None;
            }
            Intent::ToggleStart => {
                intents.0.retain(|other| *other != Intent::ToggleStart);
                toggle(&sim, &mut screen, false);
            }
            Intent::ChangeMachine => {
                intents.0.retain(|other| *other != Intent::ChangeMachine);
                toggle(&sim, &mut screen, true);
            }
            _ => {}
        }
    }
}

/// Ctrl+O and a click on the chip: shows the screen with the current setup chosen, or hides it when a run exists to go back
/// to. The Files section's machine button (`machines`) only shows it, with the machine list focused.
fn toggle(sim: &Sim, screen: &mut StartScreen, machines: bool) {
    if sim.connection != Connection::Connected || sim.info.is_none() {
        return;
    }
    if screen.shown {
        if machines {
            screen.ask_machines = true;
        } else if has_run(sim) {
            screen.close();
        }
        return;
    }
    if run_blocks_open(sim) {
        return;
    }
    screen.open_over(sim, machines);
}

/// Sends what the form or the recent setup `recent` asks for: one `Configure` when only the machine of the run changed, else
/// one `Open`. The button reads Opening until the answer. Unsaved work asks "Discard changes?" first, unless `confirmed`.
fn send(
    sim: &Sim,
    screen: &mut StartScreen,
    outbox: &Outbox,
    last: &mut LastOpen,
    (recent, confirmed): (Option<usize>, bool),
) {
    if screen.opening || !screen.shown {
        return;
    }
    let now = now_secs();
    let (open, setup): (ClientMessage, Option<RecentSetup>) = if let Some(index) = recent {
        let Some(setup) = screen.recent.get(index).cloned() else {
            return;
        };
        if recent_missing(&setup, sim).is_some() {
            return;
        }
        screen.take_recent(&setup);
        (recent_open(&setup), Some(RecentSetup { at: now, ..setup }))
    } else {
        let Some(message) = screen.open_message(sim) else {
            return;
        };
        let setup = StartScreen::setup_of(&message, None, now);
        (message, setup)
    };
    // The recent setup keeps what was asked for, not the address a running sender holds.
    let message = if recent.is_some() {
        open.clone()
    } else {
        screen.switch_message(open.clone(), sim)
    };
    if !confirmed {
        // The question is open: Enter or Open again does not answer it.
        if screen.discard.is_some() {
            return;
        }
        if loses_work(sim, &message) {
            screen.discard = Some(recent);
            return;
        }
    }
    if outbox.0.send(message).is_ok() {
        last.message = Some(open);
        screen.opening = true;
        screen.refused = None;
        screen.discard = None;
        screen.pending = setup.map(|setup| screen.without_kept(setup));
    }
}
