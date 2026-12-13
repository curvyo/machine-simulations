//! `--screenshot <png>`: plays the run at full speed to its end (or seeks to `--screenshot-at`), presses the
//! `--screenshot-key` keys, saves one picture and exits.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use machsim_core::Ns;
use machsim_core::job::StockField;
use machsim_core::stream::{ClientMessage, Control, LiveState, SpeedFactor};

use crate::controls::{Intent, Intents, key_intent};
use crate::job_edit::{JobIntent, JobUi};
use crate::model::{Connection, Sim};
use crate::pad_edit::PadEdit;
use crate::pad_pick::{PadKind, drag_pad, pad_of, pads_of, with_pad};
use crate::scene::Outbox;
use crate::stock_edit::{JobIntents, StockEdit};
use crate::stock_pick::{DragKind, Limits, drag};

/// Frames to wait after the end so that the last positions are drawn.
const SETTLE_FRAMES: u32 = 30;
/// Wall time to wait as well: a software renderer (lavapipe) compiles the mesh pipelines over seconds while frames
/// keep coming, and a picture taken earlier misses the machine and the stock.
const SETTLE_WALL: std::time::Duration = std::time::Duration::from_secs(5);
/// Frames a live run waits after `Hello` before it presses its keys.
const KEY_FRAMES: u32 = 20;
/// How long a screenshot run waits for a server to answer before it gives up.
pub const NO_SERVER_AFTER: std::time::Duration = std::time::Duration::from_secs(5);
/// Frames to wait for the file after asking for the picture.
const WRITE_FRAMES: u32 = 600;

/// A change of the job the screenshot run makes before the picture (spec hzak), as a person would with the panel.
#[derive(Clone, Debug, PartialEq)]
pub enum JobStep {
    /// Select the stock block.
    Select,
    /// Move the block's corner to X, Y (mm), as a drag would.
    Move(f64, f64),
    /// Give the block this length and width (mm), as the handles would.
    Resize(f64, f64),
    /// Show the ghost of a drag that has moved the block's corner to X, Y (mm), with its snapping, guides and label.
    Ghost(f64, f64),
    /// Type this text into a field and leave it.
    Type(StockField, String),
    /// Select the touch plate or the tool setter (spec hzak, part B).
    SelectPad(PadKind),
    /// Move the pad's centre to X, Y (mm), as a drag would.
    MovePad(PadKind, f64, f64),
    /// Show the ghost of a drag that has moved the pad's centre to X, Y (mm), with its snapping and guides.
    GhostPad(PadKind, f64, f64),
    /// Press Start of a live run and wait until it runs.
    Start,
    /// Press Stop of a live run and wait until it has ended.
    Stop,
    /// Wait this many seconds.
    Wait(f64),
    /// Choose the work-zero anchor.
    Anchor(machsim_core::job::Anchor),
}

/// The step a `--screenshot-job` value names: `select`, `move:<x>,<y>`, `resize:<length>,<width>` or
/// `type:<x|y|length|width|thickness>=<text>`.
#[must_use]
pub fn job_step_named(text: &str) -> Option<JobStep> {
    let pair = |value: &str| {
        let (a, b) = value.split_once(',')?;
        Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?))
    };
    match text.split_once(':') {
        None if text == "select" => Some(JobStep::Select),
        Some(("move", value)) => pair(value).map(|(x, y)| JobStep::Move(x, y)),
        Some(("resize", value)) => pair(value).map(|(l, w)| JobStep::Resize(l, w)),
        Some(("ghost", value)) => pair(value).map(|(x, y)| JobStep::Ghost(x, y)),
        Some(("plate", value)) => pair(value).map(|(x, y)| JobStep::MovePad(PadKind::Plate, x, y)),
        Some(("setter", value)) => {
            pair(value).map(|(x, y)| JobStep::MovePad(PadKind::Setter, x, y))
        }
        Some(("ghost-plate", value)) => {
            pair(value).map(|(x, y)| JobStep::GhostPad(PadKind::Plate, x, y))
        }
        Some(("ghost-setter", value)) => {
            pair(value).map(|(x, y)| JobStep::GhostPad(PadKind::Setter, x, y))
        }
        Some(("wait", value)) => value.trim().parse::<f64>().ok().map(JobStep::Wait),
        Some(("anchor", value)) => machsim_core::job::Anchor::from_name(value).map(JobStep::Anchor),
        None if text == "select-plate" => Some(JobStep::SelectPad(PadKind::Plate)),
        None if text == "select-setter" => Some(JobStep::SelectPad(PadKind::Setter)),
        None if text == "start" => Some(JobStep::Start),
        None if text == "stop" => Some(JobStep::Stop),
        Some(("type", value)) => {
            let (key, typed) = value.split_once('=')?;
            let field = crate::job_edit::FIELDS
                .into_iter()
                .find(|f| f.key() == key)?;
            Some(JobStep::Type(field, typed.to_owned()))
        }
        _ => None,
    }
}

/// The state of the screenshot run.
#[derive(Resource)]
pub struct ScreenshotJob {
    /// Where the PNG goes.
    pub path: PathBuf,
    /// Seek here instead of playing to the end.
    pub at: Option<Ns>,
    /// Give up when no server has answered within this time.
    pub no_server_after: std::time::Duration,
    /// Play to the end first, then seek to the start of this program line (spec 8s5x).
    pub line: Option<u32>,
    /// The seek to `line` was sent.
    line_sent: bool,
    /// Requests made once the run is where the picture is taken (keys such as `F`).
    pub keys: Vec<Intent>,
    /// Job edits made at the same moment, in order.
    pub steps: Vec<JobStep>,
    started: bool,
    /// The steps of a live run are made one after the other; this one is next.
    script: usize,
    /// The keys were pressed (live runs).
    keys_pressed: bool,
    /// Frames waited for the keys of a live run.
    waited_frames: u32,
    /// A step waits until this time or this state.
    waiting: Option<(std::time::Instant, Option<machsim_core::stream::LiveState>)>,
    settled: u32,
    ready_since: Option<std::time::Instant>,
    requested: Option<u32>,
    waiting_since: Option<std::time::Instant>,
}

impl ScreenshotJob {
    /// A job that writes `path` at the end of the run, or at `at`.
    #[must_use]
    pub fn new(path: PathBuf, at: Option<Ns>) -> Self {
        ScreenshotJob {
            path,
            at,
            no_server_after: NO_SERVER_AFTER,
            keys: Vec::new(),
            steps: Vec::new(),
            line: None,
            line_sent: false,
            waiting_since: None,
            started: false,
            script: 0,
            keys_pressed: false,
            waited_frames: 0,
            waiting: None,
            settled: 0,
            ready_since: None,
            requested: None,
        }
    }
}

/// Starts the run, waits for its end, takes the picture, ends the app.
pub fn drive(
    mut job: ResMut<ScreenshotJob>,
    sim: Res<Sim>,
    outbox: Res<Outbox>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
    mut intents: ResMut<Intents>,
    mut selection: (ResMut<StockEdit>, ResMut<JobIntents>, Res<JobUi>),
    mut pads: ResMut<PadEdit>,
) {
    if server_gone(&mut job, &sim, &mut exit) {
        return;
    }
    if !job.started {
        if sim.info.is_some() {
            job.started = true;
            start_run(job.at, &sim, &outbox);
        }
        return;
    }
    if let Some(line) = job.line {
        // The run plays to its end, then the click on the line: `SeekLine`; the picture is taken at the line.
        if !job.line_sent {
            if sim.ended {
                job.line_sent = true;
                drop(outbox.0.send(ClientMessage::SeekLine {
                    line: i64::from(line),
                }));
            }
            return;
        }
    }
    // A live run waits in Setup: the steps are the person's actions, one after the other, and the picture follows them.
    if sim.live.is_some() {
        if !script(
            &mut job,
            &sim,
            &outbox,
            (&mut selection, &mut pads, &mut intents),
        ) {
            return;
        }
        return live_picture(&mut job, &mut commands, &mut exit);
    }
    let ready = match (job.line, job.at) {
        (Some(line), _) => sim.line >= line && !sim.ended,
        (None, Some(at)) => sim.at >= at,
        (None, None) => sim.ended,
    };
    if !ready {
        return;
    }
    job.settled += 1;
    if job.ready_since.is_none() {
        intents.0.extend(job.keys.iter().copied());
        run_steps(&job.steps, &sim, &mut selection);
    }
    let since = *job.ready_since.get_or_insert_with(std::time::Instant::now);
    if job.settled < SETTLE_FRAMES || since.elapsed() < SETTLE_WALL {
        return;
    }
    picture(&mut job, &mut commands, &mut exit);
}

/// Makes the next step of a live run's script; true when all are made and the run is where the picture is taken.
fn script(
    job: &mut ScreenshotJob,
    sim: &Sim,
    outbox: &Outbox,
    (selection, pads, intents): (
        &mut (ResMut<StockEdit>, ResMut<JobIntents>, Res<JobUi>),
        &mut PadEdit,
        &mut Intents,
    ),
) -> bool {
    if !job.keys_pressed {
        // The keys (a view) are pressed once, a few frames after `Hello`: the machine's shape is built by then.
        job.waited_frames += 1;
        if job.waited_frames < KEY_FRAMES {
            return false;
        }
        job.keys_pressed = true;
        intents.0.extend(job.keys.iter().copied());
    }
    if let Some((until, state)) = job.waiting {
        let over = std::time::Instant::now() >= until;
        let arrived = state.is_some_and(|state| sim.live == Some(state));
        if !(over || arrived) {
            return false;
        }
        job.waiting = None;
    }
    let Some(step) = job.steps.get(job.script).cloned() else {
        return true;
    };
    job.script += 1;
    let in_ten_seconds = std::time::Instant::now() + std::time::Duration::from_secs(10);
    match step {
        JobStep::Start => {
            drop(outbox.0.send(ClientMessage::Start));
            job.waiting = Some((in_ten_seconds, Some(LiveState::Running)));
        }
        JobStep::Stop => {
            drop(outbox.0.send(ClientMessage::Stop));
            job.waiting = Some((in_ten_seconds, Some(LiveState::Ended)));
        }
        JobStep::Wait(seconds) => {
            let wait = std::time::Duration::from_secs_f64(seconds.max(0.0));
            job.waiting = Some((std::time::Instant::now() + wait, None));
        }
        JobStep::SelectPad(kind) => pads.selected = Some(kind),
        JobStep::GhostPad(kind, x, y) => ghost_pad(sim, pads, kind, (x, y)),
        JobStep::MovePad(kind, x, y) => {
            let values = with_pad(&selection.2.current(sim), kind, (x, y));
            selection.1.0.push(JobIntent::Commit(values));
            // The server answers with a new `Hello`; give it a moment before the next step.
            job.waiting = Some((
                std::time::Instant::now() + std::time::Duration::from_millis(500),
                None,
            ));
        }
        other => run_steps(&[other], sim, selection),
    }
    false
}

/// The ghost a drag of the pad to `(x, y)` would show, as the pointer would make it.
fn ghost_pad(sim: &Sim, pads: &mut PadEdit, kind: PadKind, (x, y): (f64, f64)) {
    let Some(info) = &sim.info else { return };
    let (Some(travel_x), Some(travel_y)) = (info.travel.first(), info.travel.get(1)) else {
        return;
    };
    let Some(pad) = pad_of(&pads_of(&info.probes), kind) else {
        return;
    };
    let limits = Limits {
        x: *travel_x,
        y: *travel_y,
        threshold: 4.7,
        snap: true,
    };
    let delta = (x - pad.centre.0, y - pad.centre.1);
    let (ghost, guides) = drag_pad(&pad, delta, sim.job.values.stock.as_ref(), &limits);
    pads.selected = Some(kind);
    pads.ghost = Some(ghost);
    pads.guides = guides;
}

/// Settles and takes the picture of a live run once its script is done.
fn live_picture(
    job: &mut ScreenshotJob,
    commands: &mut Commands,
    exit: &mut MessageWriter<AppExit>,
) {
    job.settled += 1;
    let since = *job.ready_since.get_or_insert_with(std::time::Instant::now);
    if job.settled < SETTLE_FRAMES || since.elapsed() < SETTLE_WALL {
        return;
    }
    picture(job, commands, exit);
}

/// Makes the job edits of the run: selecting selects, the others become one edit of the values as they are now.
fn run_steps(
    steps: &[JobStep],
    sim: &Sim,
    (edit, intents, ui): &mut (ResMut<StockEdit>, ResMut<JobIntents>, Res<JobUi>),
) {
    let mut values = ui.current(sim);
    let mut changed = false;
    for step in steps {
        match step {
            JobStep::Select => edit.selected = true,
            JobStep::Move(x, y) => {
                if let Some(stock) = &mut values.stock {
                    (stock.x, stock.y) = (machsim_core::Mm(*x), machsim_core::Mm(*y));
                    changed = true;
                }
            }
            JobStep::Resize(length, width) => {
                if let Some(stock) = &mut values.stock {
                    (stock.length, stock.width) =
                        (machsim_core::Mm(*length), machsim_core::Mm(*width));
                    changed = true;
                }
            }
            JobStep::Ghost(x, y) => ghost(sim, edit, (*x, *y)),
            JobStep::Type(field, text) => {
                intents.0.push(JobIntent::Typed(*field, text.clone()));
            }
            JobStep::Anchor(anchor) => intents.0.push(JobIntent::Anchor(*anchor)),
            // The steps of a live run are made by `script`.
            JobStep::SelectPad(_)
            | JobStep::MovePad(..)
            | JobStep::GhostPad(..)
            | JobStep::Start
            | JobStep::Stop
            | JobStep::Wait(_) => {}
        }
    }
    if changed {
        intents.0.push(JobIntent::Commit(values));
    }
}

/// The ghost a drag of the selected block to `(x, y)` would show, as the pointer would make it.
fn ghost(sim: &Sim, edit: &mut StockEdit, (x, y): (f64, f64)) {
    let (Some(stock), Some(info)) = (sim.job.values.stock, &sim.info) else {
        return;
    };
    let (Some(travel_x), Some(travel_y)) = (info.travel.first(), info.travel.get(1)) else {
        return;
    };
    let limits = Limits {
        x: *travel_x,
        y: *travel_y,
        threshold: 4.7,
        snap: true,
    };
    let delta = (x - stock.x.0, y - stock.y.0);
    let dragged = drag(&stock, DragKind::Move, delta, &limits);
    edit.selected = true;
    edit.ghost = Some(dragged.stock);
    edit.guides = dragged.guides;
    edit.label = Some(DragKind::Move);
}

/// Ends the job with an error when the server is gone (for good after the grace time); true when it did.
fn server_gone(job: &mut ScreenshotJob, sim: &Sim, exit: &mut MessageWriter<AppExit>) -> bool {
    if sim.info.is_none() && !matches!(sim.connection, Connection::Connected) {
        let since = *job
            .waiting_since
            .get_or_insert_with(std::time::Instant::now);
        if since.elapsed() >= job.no_server_after {
            if job.started {
                eprintln!(
                    "machsim-app: the server at {} went away",
                    sim.socket.display()
                );
            } else {
                eprintln!("machsim-app: no server at {}", sim.socket.display());
            }
            exit.write(AppExit::error());
            return true;
        }
    } else {
        job.waiting_since = None;
    }
    if job.started && !matches!(sim.connection, Connection::Connected) {
        eprintln!(
            "machsim-app: the server at {} went away",
            sim.socket.display()
        );
        exit.write(AppExit::error());
        return true;
    }
    false
}

/// Sends the seek to the job's time, or plays the run at full speed when there is no time.
fn start_run(at: Option<Ns>, sim: &Sim, outbox: &Outbox) {
    if let Some(at) = at
        && sim.supports(Control::Seek)
    {
        drop(outbox.0.send(ClientMessage::Seek {
            at_ns: i64::try_from(at.0).unwrap_or(i64::MAX),
        }));
    } else if sim.supports(Control::Play) {
        drop(outbox.0.send(ClientMessage::Speed {
            factor: SpeedFactor::Max,
        }));
        drop(outbox.0.send(ClientMessage::Play));
    }
}

/// Asks for the picture once, then ends the app with success when the file is written.
fn picture(job: &mut ScreenshotJob, commands: &mut Commands, exit: &mut MessageWriter<AppExit>) {
    match job.requested {
        None => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(job.path.clone()));
            job.requested = Some(0);
        }
        Some(waited) => {
            if job.path.metadata().is_ok_and(|meta| meta.len() > 0) {
                exit.write(AppExit::Success);
            } else if waited > WRITE_FRAMES {
                eprintln!(
                    "machsim-app: the screenshot {} was not written",
                    job.path.display()
                );
                exit.write(AppExit::error());
            } else {
                job.requested = Some(waited + 1);
            }
        }
    }
}

/// The request of a key named on the command line (`f`, `0`, `1`, `3`, `7`, ...: the letter or digit of the key).
#[must_use]
pub fn key_named(name: &str) -> Option<Intent> {
    let key = match name.to_ascii_lowercase().as_str() {
        "f" => KeyCode::KeyF,
        "t" => KeyCode::KeyT,
        "s" => KeyCode::KeyS,
        "m" => KeyCode::KeyM,
        "0" => KeyCode::Digit0,
        "1" => KeyCode::Digit1,
        "3" => KeyCode::Digit3,
        "7" => KeyCode::Digit7,
        _ => return None,
    };
    key_intent(key, false)
}
