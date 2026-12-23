//! What the user can ask for, the key map, and the control messages each request becomes.

use bevy::prelude::{KeyCode, Resource};
use machsim_core::stream::{Available, ClientMessage, ConfigNames, Control, SpeedFactor};

use crate::camera::View;
use crate::model::Sim;

/// The speed steps of the selector, slowest first; `None` is "as fast as possible".
pub const SPEED_STEPS: [Option<f64>; 10] = [
    Some(0.1),
    Some(0.25),
    Some(0.5),
    Some(1.0),
    Some(2.0),
    Some(5.0),
    Some(10.0),
    Some(50.0),
    Some(100.0),
    None,
];

/// Which configuration file a choice is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigKind {
    /// The machine file.
    Machine,
    /// The tool library.
    Tools,
    /// The material.
    Material,
}

impl ConfigKind {
    /// The names of this kind in `Hello.available`.
    #[must_use]
    pub fn available(self, available: &Available) -> &[String] {
        match self {
            ConfigKind::Machine => &available.machines,
            ConfigKind::Tools => &available.tools,
            ConfigKind::Material => &available.materials,
        }
    }

    /// The name of this kind in use; `None` for the built-in one.
    #[must_use]
    pub fn current(self, config: &ConfigNames) -> Option<&str> {
        match self {
            ConfigKind::Machine => config.machine.as_deref(),
            ConfigKind::Tools => config.tools.as_deref(),
            ConfigKind::Material => config.material.as_deref(),
        }
    }
}

/// One thing the user asked for, by key or button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intent {
    /// Play, pause, or replay at the end.
    PlayPause,
    /// Seek to 0.
    Restart,
    /// Seek by this many seconds from the current time.
    SeekBy(f64),
    /// Seek to this simulated time in nanoseconds.
    SeekTo(u64),
    /// Seek to this fraction (0 to 1) of the run (the timeline handle).
    SeekFraction(f64),
    /// One step slower.
    SpeedDown,
    /// One step faster.
    SpeedUp,
    /// This step of [`SPEED_STEPS`].
    SpeedStep(usize),
    /// Show or hide the trail.
    ToggleTrail,
    /// Show or hide the stock.
    ToggleStock,
    /// Show or hide the readout panel.
    TogglePanel,
    /// Frame the whole machine.
    Frame,
    /// A named view.
    View(View),
    /// Use entry `usize` of `Hello.available` of this kind.
    Choose(ConfigKind, usize),
    /// Read the configuration files again.
    Reload,
    /// The Job tab of the left column, or hide the column when it shows the Job tab (`P`).
    ToggleSetup,
    /// The Tools tab (`L`), likewise.
    ToggleTools,
    /// The G-code tab (`G`, spec 8s5x), likewise.
    ToggleGcode,
    /// Seek to the start of this program line (a click on a row of the G-code panel).
    SeekLine(u32),
    /// Show or hide the machine frame (gantry, carriage, Z plate and spindle body).
    ToggleFrame,
    /// Start the live run that waits in Setup (spec hzak, part B).
    Start,
    /// Stop the live run.
    Stop,
    /// Go on after a hold with this tool (`None`: the one the hold suggests; spec hzak, part C).
    Continue(Option<u32>),
    /// Say which tool is mounted at a hold of the sender source (spec 2vw2, part A).
    Mount(u32),
    /// Open or close the list of the tool picker (`C`).
    ToggleToolPicker,
    /// Show or hide the Server log drawer (`Shift+L`; `L` is the Tools tab).
    ToggleLog,
    /// The primary button of the card that is shown: Start server or Restart server (`Enter`).
    ServerPrimary,
    /// Open the setup the start screen has chosen (its Open button).
    OpenSetup,
    /// Reopen this recent setup of the start screen.
    OpenRecent(usize),
    /// Show or hide the start screen (`Ctrl+O`, or a click on the chip).
    ToggleStart,
    /// The Files section's machine button: show the start screen with the machine list focused.
    ChangeMachine,
    /// Discard in the start screen's "Discard changes?" row: send the `Open` that waited.
    ConfirmDiscard,
    /// Cancel or Esc in that row.
    CancelDiscard,
}

/// The requests of this frame, filled by keys and egui, emptied by the `apply_intents` system.
#[derive(Resource, Default, Debug)]
pub struct Intents(pub Vec<Intent>);

/// Whether the readout panel is shown.
#[derive(Resource, Debug)]
pub struct PanelShown(pub bool);

/// The request a key press means; `shift` is held.
#[must_use]
pub fn key_intent(key: KeyCode, shift: bool) -> Option<Intent> {
    let seconds = if shift { 10.0 } else { 1.0 };
    Some(match key {
        KeyCode::Space => Intent::PlayPause,
        KeyCode::Home => Intent::Restart,
        KeyCode::ArrowLeft => Intent::SeekBy(-seconds),
        KeyCode::ArrowRight => Intent::SeekBy(seconds),
        // Comma and period are the keys beside M on a German and a US keyboard; the brackets sit under AltGr on a German one.
        KeyCode::Comma | KeyCode::BracketLeft => Intent::SpeedDown,
        KeyCode::Period | KeyCode::BracketRight => Intent::SpeedUp,
        KeyCode::KeyF => Intent::Frame,
        KeyCode::KeyT => Intent::ToggleTrail,
        KeyCode::KeyS => Intent::ToggleStock,
        KeyCode::Tab => Intent::TogglePanel,
        KeyCode::KeyR => Intent::Reload,
        KeyCode::KeyP => Intent::ToggleSetup,
        KeyCode::KeyL if shift => Intent::ToggleLog,
        KeyCode::KeyL => Intent::ToggleTools,
        KeyCode::Enter | KeyCode::NumpadEnter => Intent::ServerPrimary,
        KeyCode::KeyM => Intent::ToggleFrame,
        KeyCode::KeyG => Intent::ToggleGcode,
        KeyCode::KeyC => Intent::ToggleToolPicker,
        KeyCode::Digit1 => Intent::View(View::Front),
        KeyCode::Digit3 => Intent::View(View::Side),
        KeyCode::Digit7 => Intent::View(View::Top),
        KeyCode::Digit0 => Intent::View(View::Isometric),
        _ => return None,
    })
}

/// The step the speed is exactly at.
fn exact_step(speed: SpeedFactor) -> Option<usize> {
    match speed {
        SpeedFactor::Max => Some(SPEED_STEPS.len() - 1),
        SpeedFactor::Factor(factor) => SPEED_STEPS
            .iter()
            .position(|step| step.is_some_and(|step| (step - factor).abs() < 1e-9)),
    }
}

/// The highest step at or below the speed (a value another client may have set).
fn step_below(speed: SpeedFactor) -> Option<usize> {
    match speed {
        SpeedFactor::Max => Some(SPEED_STEPS.len() - 1),
        SpeedFactor::Factor(factor) => SPEED_STEPS
            .iter()
            .rposition(|step| step.is_some_and(|step| step <= factor)),
    }
}

fn speed_message(step: usize) -> ClientMessage {
    ClientMessage::Speed {
        factor: SPEED_STEPS[step].map_or(SpeedFactor::Max, SpeedFactor::Factor),
    }
}

/// The messages a stream request becomes; empty when the source does not accept it
/// (a live run) or nothing would change (the ends of the speed list).
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
pub fn messages(sim: &Sim, intent: Intent) -> Vec<ClientMessage> {
    let supports = |control| sim.supports(control);
    match intent {
        // Space starts a live run in Setup or Ended; a live run has no clock to play or pause.
        Intent::Start | Intent::PlayPause if sim.startable() => vec![ClientMessage::Start],
        // At a hold of the sender source cycle start belongs to the sender: Space does nothing, Mount says the tool.
        Intent::Mount(tool) if sim.hold.is_some() && supports(Control::Mount) => {
            vec![ClientMessage::Mount { tool }]
        }
        Intent::PlayPause | Intent::Continue(_) if sim.sender.is_some() => Vec::new(),
        // At a hold Space goes on with what the hold suggests.
        Intent::PlayPause if sim.hold.is_some() => vec![ClientMessage::Continue { tool: None }],
        Intent::Continue(tool) if sim.hold.is_some() => vec![ClientMessage::Continue { tool }],
        Intent::Stop if sim.stoppable() => vec![ClientMessage::Stop],
        Intent::PlayPause if supports(Control::Play) && supports(Control::Pause) => {
            if sim.ended {
                // "replay": back to the start, then play.
                vec![ClientMessage::Seek { at_ns: 0 }, ClientMessage::Play]
            } else if sim.playing {
                vec![ClientMessage::Pause]
            } else {
                vec![ClientMessage::Play]
            }
        }
        Intent::Restart if supports(Control::Seek) => vec![ClientMessage::Seek { at_ns: 0 }],
        Intent::SeekBy(seconds) if supports(Control::Seek) => {
            // Times are far below 2^63 ns; the sum is cut at 0 here and by the server at the end.
            let at = (sim.at.0 as f64 + seconds * 1e9).max(0.0);
            vec![ClientMessage::Seek { at_ns: at as i64 }]
        }
        Intent::SeekTo(at) if supports(Control::Seek) => vec![ClientMessage::Seek {
            at_ns: i64::try_from(at).unwrap_or(i64::MAX),
        }],
        Intent::SeekFraction(fraction) if supports(Control::Seek) => {
            let total = sim
                .info
                .as_ref()
                .and_then(|info| info.duration)
                .map_or(0, |d| d.0);
            // A fraction of a time far below 2^53 ns.
            let at = (fraction.clamp(0.0, 1.0) * total as f64) as i64;
            vec![ClientMessage::Seek { at_ns: at }]
        }
        Intent::SpeedDown if supports(Control::Speed) => {
            let target = match exact_step(sim.speed) {
                Some(0) => None,
                Some(index) => Some(index - 1),
                None => step_below(sim.speed),
            };
            target.map(speed_message).into_iter().collect()
        }
        Intent::SpeedUp if supports(Control::Speed) => {
            let target = match exact_step(sim.speed) {
                Some(index) => Some(index + 1),
                None => Some(step_below(sim.speed).map_or(0, |index| index + 1)),
            };
            target
                .filter(|index| *index < SPEED_STEPS.len())
                .map(speed_message)
                .into_iter()
                .collect()
        }
        Intent::SpeedStep(step) if supports(Control::Speed) && step < SPEED_STEPS.len() => {
            vec![speed_message(step)]
        }
        Intent::Choose(kind, index) if sim.configurable() => configure(sim, kind, index),
        Intent::Reload if sim.configurable() => vec![ClientMessage::Reload],
        Intent::SeekLine(line) if supports(Control::SeekLine) => {
            vec![ClientMessage::SeekLine {
                line: i64::from(line),
            }]
        }
        _ => Vec::new(),
    }
}

/// `Configure` with only the chosen name; nothing for the entry in use or an index outside the list.
fn configure(sim: &Sim, kind: ConfigKind, index: usize) -> Vec<ClientMessage> {
    let Some(info) = &sim.info else {
        return Vec::new();
    };
    let Some(name) = kind.available(&info.available).get(index) else {
        return Vec::new();
    };
    if kind.current(&info.config) == Some(name.as_str()) {
        return Vec::new();
    }
    let chosen = Some(name.clone());
    let (machine, tools, material) = match kind {
        ConfigKind::Machine => (chosen, None, None),
        ConfigKind::Tools => (None, chosen, None),
        ConfigKind::Material => (None, None, chosen),
    };
    vec![ClientMessage::Configure {
        machine,
        tools,
        material,
        job: None,
    }]
}

/// Which stream controls a request needs, to grey out its button on a source that lacks them.
#[must_use]
pub fn needs(intent: Intent) -> Option<Control> {
    match intent {
        Intent::PlayPause => Some(Control::Play),
        Intent::Restart | Intent::SeekBy(_) | Intent::SeekTo(_) | Intent::SeekFraction(_) => {
            Some(Control::Seek)
        }
        Intent::SpeedDown | Intent::SpeedUp | Intent::SpeedStep(_) => Some(Control::Speed),
        Intent::SeekLine(_) => Some(Control::SeekLine),
        Intent::Start => Some(Control::Start),
        Intent::Stop => Some(Control::Stop),
        _ => None,
    }
}
