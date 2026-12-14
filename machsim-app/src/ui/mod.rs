//! Lays out the egui panels; clicks become intents, nothing else.

mod bar;
mod chip;
pub mod gcode;
mod hold;
pub mod job;
mod pad_overlay;
mod picker;
mod probes;
mod readout_panel;
mod setup;
mod stock_overlay;
mod tool;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::camera::OrbitCamera;
use crate::controls::{Intent, Intents, PanelShown, SetupShown};
use crate::gcode_panel::{self, GcodePanel};
use crate::job_edit::{JobIntent, JobUi};
use crate::model::{Sim, Trail};
use crate::pad_edit::PadEdit;
use crate::scene::{UiHover, ViewRect};
use crate::stock::StockView;
use crate::stock_edit::{JobIntents, StockEdit};
use crate::tool_pick::ToolPicker;

/// Width of the Setup panel in points.
const SETUP_WIDTH: f32 = 300.0;
/// Width of the readout panel in points.
const READOUT_WIDTH: f32 = 190.0;
const ERROR: egui::Color32 = egui::Color32::LIGHT_RED;
const WARNING: egui::Color32 = egui::Color32::YELLOW;
const LOADED: egui::Color32 = egui::Color32::LIGHT_GREEN;
const ACTIVE: egui::Color32 = egui::Color32::from_rgb(255, 140, 0);
/// Selection outline, handles, ghost and snap guides.
const ACCENT: egui::Color32 = egui::Color32::from_rgb(0x4C, 0x8D, 0xFF);
/// The fill of the primary button (Start).
const ACCENT_FILL: egui::Color32 = egui::Color32::from_rgb(0x2F, 0x6F, 0xE0);

/// Draws all panels and collects what the user asked for.
///
/// # Errors
/// Bevy's error when there is no egui context yet.
pub fn draw(
    mut contexts: EguiContexts,
    sim: Res<Sim>,
    trail: Res<Trail>,
    stock: Res<StockView>,
    panels: (Res<PanelShown>, Res<SetupShown>),
    time: Res<Time>,
    mut gcode_panel: ResMut<GcodePanel>,
    mut left_width: Local<f32>,
    mut job: (ResMut<JobUi>, ResMut<JobIntents>),
    mut picker: ResMut<ToolPicker>,
    (edit, pads, camera): (Res<StockEdit>, Res<PadEdit>, Res<OrbitCamera>),
    mut intents: ResMut<Intents>,
    mut hover: ResMut<UiHover>,
    mut view: ResMut<ViewRect>,
) -> Result {
    let ctx = &contexts.ctx_mut()?.clone();
    let mut viewport = background_ui(ctx);
    let mut ask = |intent: Intent| intents.0.push(intent);
    let (job_ui, job_intents) = (&mut *job.0, &mut *job.1);
    let mut ask_job = |intent: JobIntent| job_intents.0.push(intent);

    chip::show(ctx, &sim, *left_width);

    let mut free = ctx.viewport_rect();
    let bar = egui::Panel::bottom("bar").show(&mut viewport, |ui| {
        bar::show(ui, &sim, &trail, &stock, &mut ask);
    });
    free.max.y = free.max.y.min(bar.response.rect.min.y);

    let width = left_panel(
        &mut viewport,
        &sim,
        panels.1.0,
        &mut gcode_panel,
        time.elapsed_secs_f64(),
        (job_ui, &mut picker),
        &mut ask,
        &mut ask_job,
    );
    free.min.x += width;
    *left_width = width;

    if panels.0.0 {
        egui::Panel::right("readout")
            .exact_size(READOUT_WIDTH)
            .show(&mut viewport, |ui| readout_panel::show(ui, &sim, &stock));
        free.max.x -= READOUT_WIDTH;
    }

    hold::show(ctx, &sim, &mut picker, free, &mut ask);
    stock_overlay::paint(ctx, &sim, &edit, &camera, free);
    pad_overlay::paint(ctx, &sim, &pads, &camera, free);
    let rect = view_rect(ctx, free);
    if view.0 != rect {
        view.0 = rect;
    }
    hover.pointer = pointer_on_ui(
        ctx.pointer_hover_pos(),
        free,
        ctx.is_pointer_over_egui() || ctx.egui_wants_pointer_input(),
    );
    if let Some(stock) = job.0.current(&sim).stock {
        stock_overlay::cursor(ctx, &edit, &stock, &camera, free, hover.pointer);
    }
    pad_overlay::cursor(ctx, &sim, &pads, &camera, free, hover.pointer);
    hover.keyboard = ctx.egui_wants_keyboard_input();
    Ok(())
}

/// A `Ui` on the background layer over the whole window, which the panels are added to.
fn background_ui(ctx: &egui::Context) -> egui::Ui {
    egui::Ui::new(
        ctx.clone(),
        "viewport".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    )
}

/// The left side: the column with the G-code panel when the run has a program, else the Setup panel when shown.
/// Returns its width, 0 when there is none.
fn left_panel(
    viewport: &mut egui::Ui,
    sim: &Sim,
    setup_shown: bool,
    gcode_panel: &mut GcodePanel,
    now: f64,
    job: (&mut JobUi, &mut ToolPicker),
    ask: &mut impl FnMut(Intent),
    ask_job: &mut impl FnMut(JobIntent),
) -> f32 {
    if gcode_panel.visible(sim) {
        let (low, high) = gcode_panel::WIDTH_RANGE;
        let column = egui::Panel::left("left")
            .resizable(true)
            .default_size(gcode_panel.width)
            .size_range(low..=high)
            .show(viewport, |ui| {
                left_column(ui, sim, setup_shown, gcode_panel, now, job, ask, ask_job);
            });
        let width = column.response.rect.width();
        gcode_panel.width = width;
        width
    } else if setup_shown {
        egui::Panel::left("setup")
            .exact_size(SETUP_WIDTH)
            .show(viewport, |ui| setup::show(ui, sim, job, ask, ask_job));
        SETUP_WIDTH
    } else {
        0.0
    }
}

/// The left column with the G-code panel: Setup on top (when shown) in at most 45 percent of the height, the program
/// below with the rest.
fn left_column(
    ui: &mut egui::Ui,
    sim: &Sim,
    setup_shown: bool,
    panel: &mut GcodePanel,
    now: f64,
    job: (&mut JobUi, &mut ToolPicker),
    ask: &mut impl FnMut(Intent),
    ask_job: &mut impl FnMut(JobIntent),
) {
    if setup_shown {
        let height = ui.available_height() * 0.45;
        egui::ScrollArea::vertical()
            .id_salt("left-setup")
            .max_height(height)
            .show(ui, |ui| setup::show(ui, sim, job, ask, ask_job));
        ui.separator();
    }
    gcode::show(ui, sim, panel, now, ask);
}

/// Whether a mouse press at `pointer` belongs to egui: egui says so, or the pointer is outside the `free` rect the
/// panels leave for the 3D view. The second test is needed because egui only knows that a widget uses the pointer
/// after the press, which is one frame too late for the camera, and ignores the background layer the panels live on.
#[must_use]
pub fn pointer_on_ui(pointer: Option<egui::Pos2>, free: egui::Rect, egui_says: bool) -> bool {
    egui_says || pointer.is_some_and(|pos| !free.contains(pos))
}

/// The part of the window the panels leave for the 3D view, in physical pixels (`None` when empty).
fn view_rect(ctx: &egui::Context, free: egui::Rect) -> Option<(UVec2, UVec2)> {
    // What the panels leave is the 3D view, so that a framed box is never behind a panel.
    let free = free * ctx.pixels_per_point();
    // Pixel coordinates of a window are far inside u32; negative or empty rects give no viewport.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (free.width() >= 1.0 && free.height() >= 1.0).then(|| {
        (
            UVec2::new(free.min.x.max(0.0) as u32, free.min.y.max(0.0) as u32),
            UVec2::new(free.width() as u32, free.height() as u32),
        )
    })
}
