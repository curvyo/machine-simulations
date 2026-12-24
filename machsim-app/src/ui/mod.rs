//! Lays out the egui panels; clicks become intents, nothing else.

mod bar;
mod chip;
mod form_widgets;
pub mod gcode;
mod hold;
mod icon_shapes;
pub mod icons;
pub mod job;
mod lines;
pub mod machine_button;
mod machine_column;
mod pad_overlay;
mod picker;
mod preview_chip;
mod probes;
mod readout_panel;
pub mod received;
pub mod server;
mod setup;
mod setup_column;
mod setup_save;
pub mod start;
mod start_foot;
mod stock_overlay;
pub mod strip;
pub(crate) mod switch_dump;
mod switch_layout;
mod switch_markers;
pub mod theme;
mod tool;
mod tool_form;
mod tool_library;
mod tool_list;
mod tool_machine;
pub mod travel_label;
mod variant_selectors;
mod widgets;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::camera::OrbitCamera;
use crate::controls::{Intent, Intents, PanelShown};
use crate::gcode_panel::GcodePanel;
use crate::job_edit::{JobIntent, JobUi};
use crate::left_column::{LeftColumn, LeftTab};
use crate::model::{Sim, Trail};
use crate::pad_edit::PadEdit;
use crate::scene::{UiHover, ViewRect};
use crate::stock::StockView;
use crate::stock_edit::{JobIntents, StockEdit};
use crate::tool_pick::ToolPicker;
use crate::tools_edit::ToolsUi;

/// What the panels read and change while they are drawn.
pub struct Panels<'a> {
    /// The folded state of the run.
    pub sim: &'a Sim,
    /// The trail, for the toggle's state.
    pub trail: &'a Trail,
    /// The stock, for its toggle and the readout.
    pub stock: &'a StockView,
    /// The left column: open, its tab, its width.
    pub column: &'a mut LeftColumn,
    /// The G-code panel's scrolling state.
    pub gcode: &'a mut GcodePanel,
    /// Wall time in seconds, for the G-code status line.
    pub now: f64,
    /// The job panel's field state.
    pub job: &'a mut JobUi,
    /// The tool picker's state.
    pub picker: &'a mut ToolPicker,
    /// The Tools tab's state (spec a9j7).
    pub tools: &'a mut ToolsUi,
    /// The readout is shown.
    pub readout: bool,
    /// The Connect strip's memory (what the Copy buttons put on the clipboard last).
    pub strip: &'a mut strip::StripState,
}

/// Draws all panels and collects what the user asked for.
///
/// # Errors
/// Bevy's error when there is no egui context yet.
pub fn draw(
    mut contexts: EguiContexts,
    sim: Res<Sim>,
    trail: Res<Trail>,
    stock: Res<StockView>,
    panels: (Res<PanelShown>, ResMut<LeftColumn>),
    time: Res<Time>,
    mut gcode_panel: ResMut<GcodePanel>,
    mut themed: Local<bool>,
    mut job: (ResMut<JobUi>, ResMut<JobIntents>),
    (mut picker, mut strip, mut tools): (
        ResMut<ToolPicker>,
        ResMut<strip::StripState>,
        ResMut<ToolsUi>,
    ),
    preview: Res<crate::tool_preview::ToolPreview>,
    (edit, pads, camera): (Res<StockEdit>, Res<PadEdit>, Res<OrbitCamera>),
    mut intents: ResMut<Intents>,
    mut hover: ResMut<UiHover>,
    mut view: ResMut<ViewRect>,
    (host, drawer, mut start): (
        Option<Res<crate::server_plugin::ServerHost>>,
        Res<crate::server_plugin::LogDrawer>,
        ResMut<crate::start_screen::StartScreen>,
    ),
) -> Result {
    let ctx = &contexts.ctx_mut()?.clone();
    if !*themed {
        theme::apply(ctx);
        *themed = true;
    }
    // The screenshot step `hint:chip` shows the chip's tooltip without a pointer resting on it.
    ctx.data_mut(|data| data.insert_temp(chip::hint_id(), start.hint.as_deref() == Some("chip")));
    let mut ask = |intent: Intent| intents.0.push(intent);
    let job_intents = &mut *job.1;
    let mut ask_job = |intent: JobIntent| job_intents.0.push(intent);
    let (readout, mut column) = (panels.0.0, panels.1);
    let free = layout(
        ctx,
        Panels {
            sim: &sim,
            trail: &trail,
            stock: &stock,
            column: &mut column,
            gcode: &mut gcode_panel,
            now: time.elapsed_secs_f64(),
            job: &mut job.0,
            picker: &mut picker,
            tools: &mut tools,
            readout,
            strip: &mut strip,
        },
        &mut ask,
        &mut ask_job,
    );
    let guard = host.as_ref().map(|host| host.lock());
    let free = server::show(ctx, &sim, guard.as_deref(), drawer.shown, free, &mut ask);
    drop(guard);
    let sheet = start::show(ctx, &sim, &mut start, &mut ask);

    stock_overlay::paint(ctx, &sim, &edit, &camera, free);
    preview_chip::paint(ctx, &sim, &preview, &camera, free);
    let label = travel_label::paint(ctx, &sim, &camera, free);
    switch_markers::paint(ctx, &sim, &camera, free, label);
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
    if let (Some(sheet), Some(pointer)) = (sheet, ctx.pointer_hover_pos()) {
        // The sheet covers the 3D view: a press on it never reaches the camera.
        hover.pointer |= sheet.contains(pointer);
    }
    Ok(())
}

/// Lays out the bar, the left column, the readout, the chip and the Hold card; returns the part of the window they leave
/// for the 3D view. The headless tests call this with a plain egui context.
pub fn layout(
    ctx: &egui::Context,
    panels: Panels<'_>,
    ask: &mut impl FnMut(Intent),
    ask_job: &mut impl FnMut(JobIntent),
) -> egui::Rect {
    let Panels {
        sim,
        trail,
        stock,
        column,
        gcode,
        now,
        job,
        picker,
        tools,
        readout,
        strip,
    } = panels;
    let mut viewport = background_ui(ctx);
    let mut free = ctx.viewport_rect();
    let bar = egui::Panel::bottom("bar")
        .exact_size(theme::BAR_HEIGHT)
        .frame(
            egui::Frame::NONE
                .fill(theme::BG_PANEL)
                .inner_margin(egui::Margin::symmetric(
                    theme::MARGIN_M,
                    theme::BAR_MARGIN_Y,
                )),
        )
        .show(&mut viewport, |ui| {
            bar::show(ui, sim, trail, stock, readout, ask);
        });
    edge(&viewport, bar.response.rect, Edge::Top);
    free.max.y = free.max.y.min(bar.response.rect.min.y);

    let width = left_panel(
        &mut viewport,
        sim,
        column,
        gcode,
        now,
        (job, picker, tools),
        ask,
        ask_job,
    );
    free.min.x += width;

    if readout {
        let panel = egui::Panel::right("readout")
            .exact_size(theme::READOUT_WIDTH)
            .frame(theme::panel_frame())
            .show(&mut viewport, |ui| {
                readout_panel::show(ui, sim, stock, picker.selected(sim));
            });
        edge(&viewport, panel.response.rect, Edge::Left);
        free.max.x -= theme::READOUT_WIDTH;
    }

    let chip = chip::show(ctx, sim, free.min.x, ask);
    let strip_rect = strip::show(
        ctx,
        sim,
        (free, chip.bottom() + theme::SPACE_S),
        (strip, now),
    );
    // The line about a homing axis or an alarm docks under the strip when there is one, else under the chip.
    let under = strip_rect.map_or(chip.bottom() + theme::SPACE_S, |rect| rect.bottom());
    lines::show(ctx, sim, free, under);
    hold::show(ctx, sim, picker, free, ask);
    free
}

/// Which edge of a panel the hairline goes on.
#[derive(Clone, Copy)]
enum Edge {
    Top,
    Left,
    Right,
}

/// The hairline between a panel and the 3D view, drawn on top of the panel's own edge.
fn edge(viewport: &egui::Ui, rect: egui::Rect, side: Edge) {
    let stroke = egui::Stroke::new(1.0, theme::LINE);
    let painter = viewport.painter();
    match side {
        Edge::Top => painter.hline(rect.x_range(), rect.top(), stroke),
        Edge::Left => painter.vline(rect.left(), rect.y_range(), stroke),
        Edge::Right => painter.vline(rect.right(), rect.y_range(), stroke),
    };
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

/// The names on the tabs: the Job tab says when the server is away.
fn tab_names(sim: &Sim) -> Vec<(LeftTab, String)> {
    LeftColumn::tabs(sim)
        .into_iter()
        .map(|tab| {
            let name = match tab {
                LeftTab::Gcode if sim.sender.is_some() => "Received".to_owned(),
                LeftTab::Job if sim.connection == crate::model::Connection::Disconnected => {
                    "Job (Disconnected)".to_owned()
                }
                // An unsaved library is not forgotten while another tab is shown.
                LeftTab::Tools if sim.tools_dirty() => "Tools \u{2022}".to_owned(),
                other => other.name().to_owned(),
            };
            (tab, name)
        })
        .collect()
}

/// The left column: the strip of tabs and the tab's content. Returns its width, 0 when it is hidden.
fn left_panel(
    viewport: &mut egui::Ui,
    sim: &Sim,
    column: &mut LeftColumn,
    gcode: &mut GcodePanel,
    now: f64,
    (job, picker, tools): (&mut JobUi, &mut ToolPicker, &mut ToolsUi),
    ask: &mut impl FnMut(Intent),
    ask_job: &mut impl FnMut(JobIntent),
) -> f32 {
    if !column.open {
        return 0.0;
    }
    let (low, high) = theme::LEFT_RANGE;
    let panel = egui::Panel::left("left")
        .resizable(true)
        .default_size(column.width)
        .size_range(low..=high)
        .frame(egui::Frame::NONE.fill(theme::BG_PANEL))
        .show(viewport, |ui| {
            let current = column.current(sim);
            if let Some(tab) = widgets::tabs(ui, &tab_names(sim), current) {
                // The field being edited is not drawn in this frame and cannot report that it was left.
                if tab != current {
                    job.pending().into_iter().for_each(&mut *ask_job);
                    tools
                        .pending()
                        .into_iter()
                        .for_each(|intent| ask_job(JobIntent::Tools(intent)));
                }
                column.show(tab);
            }
            match column.current(sim) {
                LeftTab::Job => scrolled(ui, "left-job", |ui| {
                    setup::show(ui, sim, (job, tools), ask, ask_job);
                }),
                LeftTab::Tools => scrolled(ui, "left-tools", |ui| {
                    tool::show(ui, sim, (picker, tools), ask_job);
                }),
                LeftTab::Gcode => {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::same(theme::MARGIN_M))
                        .show(ui, |ui| {
                            if sim.sender.is_some() {
                                received::show(ui, sim, gcode);
                            } else {
                                gcode::show(ui, sim, gcode, now, ask);
                            }
                        });
                }
            }
        });
    edge(viewport, panel.response.rect, Edge::Right);
    let width = panel.response.rect.width();
    column.width = width;
    width
}

/// A tab's content in a vertical scroll area with the padding of a panel.
fn scrolled(ui: &mut egui::Ui, id: &str, content: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin::same(theme::MARGIN_M))
                .show(ui, content);
        });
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
