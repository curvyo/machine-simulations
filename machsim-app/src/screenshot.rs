//! `--screenshot <png>`: plays the run at full speed to its end (or seeks to `--screenshot-at`), presses the
//! `--screenshot-key` keys, saves one picture and exits.
//!
//! Beside the picture it writes `<png stem>.markers.txt`, the switch tags of the frame it shows
//! (one line per tag and one for the tool tip), when the machine has switches: the screenshot tests count them.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::render_resource::PipelineCache;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::render::{Render, RenderApp, RenderSystems};
use machsim_core::Ns;
use machsim_core::stream::{ClientMessage, Control, LiveState, SpeedFactor};

use crate::controls::{Intent, Intents, key_intent};
use crate::job_edit::{JobIntent, JobUi};
use crate::model::{Connection, Sim};
use crate::pad_edit::PadEdit;
use crate::pad_pick::{PadKind, drag_pad, pad_of, pads_of, with_pad};
use crate::scene::Outbox;
use crate::screenshot_steps::Wait;
pub use crate::screenshot_steps::{JobStep, job_step_named};
use crate::stock_edit::{JobIntents, StockEdit};
use crate::stock_pick::{DragKind, Limits, drag};
use crate::tool_pick::ToolPicker;

/// Frames to wait after the end so that the last positions are drawn. Few: the picture also waits for
/// [`IDLE_FRAMES`] idle frames after this moment, and a software renderer needs 0.3 to 2 s per frame.
pub(crate) const SETTLE_FRAMES: u32 = 6;
/// Rendered frames in a row, counted from the moment the picture is due, in which no pipeline is still compiling: a
/// software renderer (lavapipe) compiles the mesh and gizmo pipelines over seconds while frames keep coming, and a
/// picture taken earlier misses the machine, the stock and the trail.
pub(crate) const IDLE_FRAMES: u32 = 5;
/// Frames a live run waits after `Hello` before it presses its keys.
const KEY_FRAMES: u32 = 20;
/// How long a screenshot run waits for a server to answer before it gives up.
pub const NO_SERVER_AFTER: std::time::Duration = std::time::Duration::from_secs(5);
/// Frames to wait for the file after asking for the picture.
const WRITE_FRAMES: u32 = 600;

/// How many rendered frames in a row ended with no render pipeline waiting for the GPU; the render thread counts, the
/// screenshot run reads.
#[derive(Resource, Clone, Default)]
pub struct RenderIdle(Option<std::sync::Arc<std::sync::atomic::AtomicU32>>);

impl RenderIdle {
    /// The renderer's idle frames; without a renderer (a headless app: `None`) there is no pipeline to wait for.
    pub(crate) fn frames(&self) -> u32 {
        self.0.as_ref().map_or(u32::MAX, |count| {
            count.load(std::sync::atomic::Ordering::Relaxed)
        })
    }

    pub(crate) fn restart(&self) {
        if let Some(count) = &self.0 {
            count.store(0, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// Counts the idle frames of the renderer into [`RenderIdle`].
pub struct RenderIdlePlugin;

impl Plugin for RenderIdlePlugin {
    fn build(&self, app: &mut App) {
        let idle = RenderIdle(Some(std::sync::Arc::default()));
        app.insert_resource(idle.clone());
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .insert_resource(idle)
                .add_systems(Render, count_idle.in_set(RenderSystems::Cleanup));
        }
    }
}

/// After the pipeline queue of this frame was processed: no waiting pipeline means every mesh and gizmo that was
/// queued so far can be drawn.
fn count_idle(cache: Option<Res<PipelineCache>>, idle: Res<RenderIdle>) {
    let Some(cache) = cache else { return };
    if cache.waiting_pipelines().next().is_some() {
        idle.restart();
    } else if let Some(count) = &idle.0 {
        count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
    waiting: Option<(std::time::Instant, Wait)>,
    settled: u32,
    ready_since: Option<std::time::Instant>,
    requested: Option<u32>,
    waiting_since: Option<std::time::Instant>,
}

impl ScreenshotJob {
    /// The steps wait for the run and are made one after the other (a hold, a mount, a picker), also for a recorded run.
    fn scripted(&self) -> bool {
        self.steps.iter().any(|step| {
            matches!(
                step,
                JobStep::WaitHold
                    | JobStep::WaitMounted
                    | JobStep::WaitPressed(_)
                    | JobStep::OpenPicker
                    | JobStep::Pick(_)
                    | JobStep::Continue(_)
                    | JobStep::SetupRow
                    | JobStep::SaveSetup(_)
                    | JobStep::Tools(_)
                    | JobStep::ToolsName(_)
            )
        })
    }

    pub(crate) fn requested(&self) -> Option<u32> {
        self.requested
    }

    pub(crate) fn set_requested(&mut self, requested: Option<u32>) {
        self.requested = requested;
    }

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
    mut selection: (ResMut<StockEdit>, ResMut<JobIntents>, ResMut<JobUi>),
    mut pads: ResMut<PadEdit>,
    mut picker: ResMut<ToolPicker>,
    mut tools: ResMut<crate::tools_edit::ToolsUi>,
    idle: Option<Res<RenderIdle>>,
    mut contexts: Query<&mut bevy_egui::EguiContext, With<bevy_egui::PrimaryEguiContext>>,
) {
    // The picture was asked for in the frame before: the tags that frame drew go beside it.
    if job.requested == Some(0)
        && let Some(mut context) = contexts.iter_mut().next()
    {
        write_markers(context.get_mut(), &job.path);
    }
    // Without a renderer (a headless app) there is no pipeline to wait for.
    let idle = idle.as_deref().cloned().unwrap_or_default();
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
    if sim.live.is_some() || job.scripted() {
        if !script(
            &mut job,
            &sim,
            &outbox,
            (
                &mut selection,
                &mut pads,
                &mut intents,
                &mut picker,
                &mut tools,
            ),
        ) {
            return;
        }
        return live_picture(&mut job, &idle, &mut commands, &mut exit);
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
        idle.restart();
    }
    job.ready_since.get_or_insert_with(std::time::Instant::now);
    if job.requested.is_none() && (job.settled < SETTLE_FRAMES || idle.frames() < IDLE_FRAMES) {
        return;
    }
    picture(&mut job, &mut commands, &mut exit);
}

/// Whether the run is where `wait` waits for it.
fn arrived(wait: Wait, sim: &Sim) -> bool {
    match wait {
        Wait::Time => false,
        Wait::State(state) => sim.live == Some(state),
        Wait::Hold => sim.hold.is_some(),
        Wait::Mounted => sim.programmed.is_some(),
        Wait::Pressed(pressed) => pressed.now(&sim.homing),
    }
}

/// Makes the next step of a live run's script; true when all are made and the run is where the picture is taken.
fn script(
    job: &mut ScreenshotJob,
    sim: &Sim,
    outbox: &Outbox,
    (selection, pads, intents, picker, tools): (
        &mut (ResMut<StockEdit>, ResMut<JobIntents>, ResMut<JobUi>),
        &mut PadEdit,
        &mut Intents,
        &mut ToolPicker,
        &mut crate::tools_edit::ToolsUi,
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
    if let Some((until, wait)) = job.waiting {
        let over = std::time::Instant::now() >= until;
        if !(over || arrived(wait, sim)) {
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
            job.waiting = Some((in_ten_seconds, Wait::State(LiveState::Running)));
        }
        JobStep::Stop => {
            drop(outbox.0.send(ClientMessage::Stop));
            job.waiting = Some((in_ten_seconds, Wait::State(LiveState::Ended)));
        }
        JobStep::Wait(seconds) => {
            let wait = std::time::Duration::from_secs_f64(seconds.max(0.0));
            job.waiting = Some((std::time::Instant::now() + wait, Wait::Time));
        }
        JobStep::SelectPad(kind) => pads.selected = Some(kind),
        JobStep::GhostPad(kind, x, y) => ghost_pad(sim, pads, kind, (x, y)),
        JobStep::MovePad(kind, x, y) => {
            let values = with_pad(&selection.2.current(sim), kind, (x, y));
            selection.1.0.push(JobIntent::Commit(values));
            // The server answers with a new `Hello`; give it a moment before the next step.
            job.waiting = Some((
                std::time::Instant::now() + std::time::Duration::from_millis(500),
                Wait::Time,
            ));
        }
        JobStep::WaitHold => job.waiting = Some((in_thirty_seconds(), Wait::Hold)),
        JobStep::WaitMounted => job.waiting = Some((in_thirty_seconds(), Wait::Mounted)),
        // A homing cycle at real time: the switch may be minutes away.
        JobStep::WaitPressed(pressed) => {
            let in_two_minutes = std::time::Instant::now() + std::time::Duration::from_secs(120);
            job.waiting = Some((in_two_minutes, Wait::Pressed(pressed)));
        }
        JobStep::OpenPicker => picker.open = true,
        JobStep::Pick(tool) => picker.chosen = Some(tool),
        JobStep::Continue(tool) => {
            intents
                .0
                .push(Intent::Continue(tool.or_else(|| picker.selected(sim))));
            job.waiting = Some((
                std::time::Instant::now() + std::time::Duration::from_millis(500),
                Wait::Time,
            ));
        }
        JobStep::SetupRow => selection
            .1
            .0
            .push(JobIntent::Setup(crate::setup_save::SetupIntent::Open)),
        JobStep::SaveSetup(name) => {
            use crate::setup_save::SetupIntent;
            selection.1.0.push(JobIntent::Setup(SetupIntent::Open));
            selection
                .1
                .0
                .push(JobIntent::Setup(SetupIntent::Named(name)));
            selection.1.0.push(JobIntent::Setup(SetupIntent::Keep));
            job.waiting = Some((
                std::time::Instant::now() + std::time::Duration::from_millis(2500),
                Wait::Time,
            ));
        }
        JobStep::Tools(intent) => {
            selection.1.0.push(JobIntent::Tools(intent));
            // The server answers a change with a new `Hello`; give it a moment before the next step.
            job.waiting = Some((
                std::time::Instant::now() + std::time::Duration::from_millis(800),
                Wait::Time,
            ));
        }
        JobStep::ToolsName(text) => tools.save_as = Some(text),
        JobStep::StartTool(tool) => {
            selection.1.0.push(JobIntent::StartTool(tool));
            job.waiting = Some((
                std::time::Instant::now() + std::time::Duration::from_millis(500),
                Wait::Time,
            ));
        }
        other => run_steps(&[other], sim, selection),
    }
    false
}

/// The longest a screenshot run waits for a hold or a mount.
fn in_thirty_seconds() -> std::time::Instant {
    std::time::Instant::now() + std::time::Duration::from_secs(30)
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
    idle: &RenderIdle,
    commands: &mut Commands,
    exit: &mut MessageWriter<AppExit>,
) {
    job.settled += 1;
    if job.ready_since.is_none() {
        idle.restart();
    }
    job.ready_since.get_or_insert_with(std::time::Instant::now);
    if job.requested.is_none() && (job.settled < SETTLE_FRAMES || idle.frames() < IDLE_FRAMES) {
        return;
    }
    picture(job, commands, exit);
}

/// Makes the job edits of the run: selecting selects, the others become one edit of the values as they are now.
fn run_steps(
    steps: &[JobStep],
    sim: &Sim,
    (edit, intents, ui): &mut (ResMut<StockEdit>, ResMut<JobIntents>, ResMut<JobUi>),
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
            JobStep::Frame => ui.frame_boxes = true,
            // The steps of a live run are made by `script`.
            JobStep::SelectPad(_)
            | JobStep::MovePad(..)
            | JobStep::GhostPad(..)
            | JobStep::Start
            | JobStep::Stop
            | JobStep::Wait(_)
            | JobStep::WaitHold
            | JobStep::WaitMounted
            | JobStep::WaitPressed(_)
            | JobStep::OpenPicker
            | JobStep::Pick(_)
            | JobStep::Continue(_)
            | JobStep::StartTool(_)
            | JobStep::SetupRow
            | JobStep::SaveSetup(_)
            | JobStep::Tools(_)
            | JobStep::ToolsName(_) => {}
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

/// Writes the switch tags the latest frame drew to `<picture stem>.markers.txt`; nothing for a machine without switches.
fn write_markers(ctx: &bevy_egui::egui::Context, picture: &std::path::Path) {
    let shown = ctx.data(|data| {
        data.get_temp::<crate::ui::switch_dump::Shown>(crate::ui::switch_dump::shown_id())
    });
    if let Some(shown) = shown {
        let path = picture.with_extension("markers.txt");
        if let Err(error) = std::fs::write(&path, shown.text()) {
            eprintln!("machsim-app: {}: {error}", path.display());
        }
    }
}

/// Asks for the picture once, then ends the app with success when the file is written.
pub(crate) fn picture(
    job: &mut ScreenshotJob,
    commands: &mut Commands,
    exit: &mut MessageWriter<AppExit>,
) {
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
        "log" => return Some(Intent::ToggleLog),
        "enter" => return Some(Intent::ServerPrimary),
        "f" => KeyCode::KeyF,
        "t" => KeyCode::KeyT,
        "s" => KeyCode::KeyS,
        "m" => KeyCode::KeyM,
        "g" => KeyCode::KeyG,
        "p" => KeyCode::KeyP,
        "l" => KeyCode::KeyL,
        "tab" => KeyCode::Tab,
        "0" => KeyCode::Digit0,
        "1" => KeyCode::Digit1,
        "3" => KeyCode::Digit3,
        "7" => KeyCode::Digit7,
        _ => return None,
    };
    key_intent(key, false)
}
