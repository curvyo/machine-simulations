//! `--screenshot-start <png>` with `--start-step <step>`...: does what a person does on the start screen, step by step, and
//! saves one picture at the end (spec s9ke part B criterion 36). The steps change the same state the panel changes.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use machsim_core::stream::{ControllerId, LiveState, Source};

use crate::controls::{Intent, Intents};
use crate::model::Sim;
use crate::screenshot_file::picture;
use crate::start_machines::KindFilter;
use crate::start_screen::{Choice, StartScreen};

/// Frames to wait after a step so that the panel draws what it changed.
const STEP_FRAMES: u32 = 4;
/// Frames to wait after the last step so that the picture is complete; the picture also waits until the renderer
/// has been idle for [`IDLE_FRAMES`] frames (no pipeline still compiling), however long a software renderer takes.
use crate::screenshot::{IDLE_FRAMES, RenderIdle, SETTLE_FRAMES};
/// How long one step may wait for the server before the run gives up.
const STEP_WITHIN: Duration = Duration::from_secs(90);

/// One thing a person does.
#[derive(Clone, Debug, PartialEq)]
pub enum StartStep {
    /// Press Start server on the No server card.
    StartServer,
    /// Type into the search.
    Search(String),
    /// Choose the kind filter.
    Kind(KindFilter),
    /// Choose the machine (a file stem or `db:<id>`).
    Machine(String),
    /// Show the tooltip of a disabled row (a machine id) as if the pointer rested on it.
    Hint(String),
    /// Choose a variant of the chosen entry: its axis name and the variant's id.
    Variant(String, String),
    /// Choose a controller (`grblhal`, ...) or `recording`.
    Controller(String),
    /// Choose a file of the list.
    File(String),
    /// Type in the Path field.
    Path(String),
    /// Choose "Nothing: a sender connects".
    Sender,
    /// Type the sender's TCP address.
    Tcp(String),
    /// Tick the serial device.
    Pty,
    /// Tick "Reachable from the network".
    Network,
    /// Pick this library in the Tools drop-down for the next Open.
    Library(String),
    /// Press Open.
    Open,
    /// Wait until the server has a run (the screen closed after an Open).
    WaitRun,
    /// Wait until the server answered an Open with an error.
    WaitRefusal,
    /// Press Start of the live run and wait until it runs.
    Start,
    /// Press Ctrl+O: show the screen over the run (spec s9ke part C); nothing happens while a live run runs or holds.
    Reopen,
    /// Wait until the live run is in this state.
    WaitLive(LiveState),
    /// Wait until the tool library has unsaved changes.
    WaitTools,
    /// A request of the Tools tab (`tools-...`, as `--screenshot-job` names them), made while a run exists.
    Tools(crate::tools_edit::ToolsIntent),
    /// Wait this many seconds.
    Wait(f64),
}

/// The step a `--start-step` value names.
#[must_use]
pub fn step_named(text: &str) -> Option<StartStep> {
    let (name, value) = text.split_once(':').map_or((text, ""), |(n, v)| (n, v));
    let value = value.to_owned();
    Some(match name {
        "start-server" => StartStep::StartServer,
        "search" => StartStep::Search(value),
        "kind" => StartStep::Kind(match value.as_str() {
            "all" => KindFilter::All,
            "cnc" => KindFilter::Cnc,
            "laser" => KindFilter::Laser,
            _ => return None,
        }),
        "machine" => StartStep::Machine(value),
        "variant" => {
            let (axis, id) = value.split_once(':')?;
            StartStep::Variant(axis.to_owned(), id.to_owned())
        }
        "hint" => StartStep::Hint(value),
        "controller" => StartStep::Controller(value),
        "file" => StartStep::File(value),
        "path" => StartStep::Path(value),
        "sender" => StartStep::Sender,
        "tcp" => StartStep::Tcp(value),
        "pty" => StartStep::Pty,
        "network" => StartStep::Network,
        "library" => StartStep::Library(value),
        "open" => StartStep::Open,
        "wait-run" => StartStep::WaitRun,
        "wait-refusal" => StartStep::WaitRefusal,
        "start" => StartStep::Start,
        "reopen" => StartStep::Reopen,
        "wait-tools" => StartStep::WaitTools,
        "wait-live" => StartStep::WaitLive(match value.as_str() {
            "setup" => LiveState::Setup,
            "running" => LiveState::Running,
            "held" => LiveState::Held,
            "ended" => LiveState::Ended,
            _ => return None,
        }),
        _ if name.starts_with("tools-") => match crate::screenshot::job_step_named(text)? {
            crate::screenshot::JobStep::Tools(intent) => StartStep::Tools(intent),
            _ => return None,
        },
        "wait" => StartStep::Wait(value.parse().ok()?),
        _ => return None,
    })
}

/// The state of the picture of the start screen.
#[derive(Resource)]
pub struct StartShot {
    path: PathBuf,
    steps: Vec<StartStep>,
    at: usize,
    since: Instant,
    pause: u32,
    waiting_until: Option<Instant>,
    settled: u32,
    settling: bool,
    requested: Option<u32>,
}

impl StartShot {
    /// A job that makes `steps` and then writes `path`.
    #[must_use]
    pub fn new(path: PathBuf, steps: Vec<StartStep>) -> StartShot {
        StartShot {
            path,
            steps,
            at: 0,
            since: Instant::now(),
            pause: 0,
            waiting_until: None,
            settled: 0,
            settling: false,
            requested: None,
        }
    }
}

/// The `hint` step's name for the chip's tooltip (the screen is not shown then).
const CHIP: &str = "chip";

fn has_run(sim: &Sim) -> bool {
    sim.info
        .as_ref()
        .is_some_and(|info| info.source != Source::None)
}

/// Whether the step can be made now.
fn ready(step: &StartStep, sim: &Sim, screen: &StartScreen) -> bool {
    match step {
        StartStep::StartServer => {
            crate::server_state::card(sim).is_some_and(|card| card.has_button())
        }
        StartStep::WaitRun => {
            sim.info
                .as_ref()
                .is_some_and(|info| info.source != Source::None)
                && !screen.shown
        }
        StartStep::WaitRefusal => screen.refused.is_some(),
        StartStep::Start => sim.startable(),
        StartStep::Reopen | StartStep::Tools(_) => has_run(sim) && !screen.shown,
        StartStep::WaitLive(state) => sim.live == Some(*state),
        StartStep::WaitTools => sim.tools_dirty(),
        // The tooltip of the chip needs the run the chip is a button of; the other hints a screen.
        StartStep::Hint(id) if id == CHIP => has_run(sim) && !screen.shown,
        StartStep::Wait(_) => true,
        // Every other step is made on the screen, once the idle server's `Hello` and `Catalog` have come.
        _ => screen.shown && sim.start.catalog.is_some(),
    }
}

fn choice_named(text: &str) -> Option<Choice> {
    if text == "recording" {
        return Some(Choice::Recording);
    }
    ControllerId::ALL
        .into_iter()
        .find(|id| id.name() == text)
        .map(Choice::Controller)
}

/// Makes the step; true when it is done (a step that waits for the run says false until it has happened).
fn make(
    step: &StartStep,
    sim: &Sim,
    screen: &mut StartScreen,
    (intents, job_intents): (&mut Intents, &mut crate::stock_edit::JobIntents),
    waiting_until: &mut Option<Instant>,
) -> bool {
    match step {
        StartStep::StartServer => intents.0.push(Intent::ServerPrimary),
        StartStep::Search(text) => screen.set_search(text.clone()),
        StartStep::Kind(kind) => screen.filters.kind = *kind,
        StartStep::Machine(id) => screen.select_machine(id, sim),
        StartStep::Hint(id) => screen.hint = Some(id.clone()),
        StartStep::Variant(axis, id) => {
            let at = screen
                .selected_row(sim)
                .and_then(|row| row.axes.iter().position(|a| a.axis == *axis));
            if let Some(at) = at {
                screen.choose_variant(at, id, sim);
            }
        }
        StartStep::Controller(name) => {
            if let Some(choice) = choice_named(name) {
                screen.choose(choice, sim);
            }
        }
        StartStep::File(name) => screen.choose_file(name),
        StartStep::Path(text) => screen.set_path(text.clone()),
        StartStep::Sender => screen.choose_sender(),
        StartStep::Tcp(text) => text.clone_into(&mut screen.tcp),
        StartStep::Pty => screen.pty = true,
        StartStep::Network => screen.network = true,
        StartStep::Library(name) => screen.tools_pick = Some(name.clone()),
        StartStep::Open => intents.0.push(Intent::OpenSetup),
        StartStep::Start => intents.0.push(Intent::Start),
        StartStep::Reopen => intents.0.push(Intent::ToggleStart),
        StartStep::Tools(intent) => job_intents
            .0
            .push(crate::job_edit::JobIntent::Tools(intent.clone())),
        StartStep::WaitRun
        | StartStep::WaitRefusal
        | StartStep::WaitLive(_)
        | StartStep::WaitTools => {}
        StartStep::Wait(seconds) => {
            let until = *waiting_until
                .get_or_insert_with(|| Instant::now() + Duration::from_secs_f64(*seconds));
            if Instant::now() < until {
                return false;
            }
            *waiting_until = None;
        }
    }
    true
}

/// Makes the steps one after the other, then takes the picture.
pub fn drive(
    mut shot: ResMut<StartShot>,
    sim: Res<Sim>,
    mut screen: ResMut<StartScreen>,
    mut intents: ResMut<Intents>,
    mut job_intents: ResMut<crate::stock_edit::JobIntents>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
    idle: Res<RenderIdle>,
) {
    if shot.pause > 0 {
        shot.pause -= 1;
        return;
    }
    if let Some(step) = shot.steps.get(shot.at).cloned() {
        if ready(&step, &sim, &screen) {
            let mut waiting = shot.waiting_until;
            if make(
                &step,
                &sim,
                &mut screen,
                (&mut intents, &mut job_intents),
                &mut waiting,
            ) {
                shot.at += 1;
                shot.since = Instant::now();
                shot.pause = STEP_FRAMES;
            }
            shot.waiting_until = waiting;
        } else if shot.since.elapsed() > STEP_WITHIN {
            eprintln!("machsim-app: the step {step:?} could not be made within {STEP_WITHIN:?}");
            exit.write(AppExit::error());
        }
        return;
    }
    shot.settled += 1;
    if !shot.settling {
        shot.settling = true;
        idle.restart();
    }
    if shot.requested.is_none() && (shot.settled < SETTLE_FRAMES || idle.frames() < IDLE_FRAMES) {
        return;
    }
    let (path, requested) = (shot.path.clone(), shot.requested);
    let mut job = crate::screenshot::ScreenshotJob::new(path, None);
    job.set_requested(requested);
    picture(&mut job, &mut commands, &mut exit);
    shot.requested = job.requested();
}
