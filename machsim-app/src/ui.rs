//! The egui widgets: status chip, readout panel and the bottom bar. They only draw and return requests.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use machsim_core::stream::SpeedFactor;

use crate::camera::View;
use crate::controls::{ConfigKind, Intent, Intents, PanelShown, SPEED_STEPS, SetupShown, needs};
use crate::model::{Sim, Trail};
use crate::readout;
use crate::scene::{UiHover, ViewRect};
use crate::setup_panel::{self, LIVE_ONLY, Status};
use crate::stock::StockView;

/// Width of the Setup panel in points.
const SETUP_WIDTH: f32 = 300.0;
/// Width of the readout panel in points.
const READOUT_WIDTH: f32 = 190.0;
const ERROR: egui::Color32 = egui::Color32::LIGHT_RED;
const WARNING: egui::Color32 = egui::Color32::YELLOW;
const LOADED: egui::Color32 = egui::Color32::LIGHT_GREEN;
const ACTIVE: egui::Color32 = egui::Color32::from_rgb(255, 140, 0);

fn speed_label(step: Option<f64>) -> String {
    readout::speed(step.map_or(SpeedFactor::Max, SpeedFactor::Factor))
}

/// Draws all panels and collects what the user asked for.
///
/// # Errors
/// Bevy's error when there is no egui context yet.
#[allow(clippy::too_many_lines)]
pub fn draw(
    mut contexts: EguiContexts,
    sim: Res<Sim>,
    trail: Res<Trail>,
    stock: Res<StockView>,
    panels: (Res<PanelShown>, Res<SetupShown>),
    mut intents: ResMut<Intents>,
    mut hover: ResMut<UiHover>,
    mut view: ResMut<ViewRect>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let ctx = &ctx;
    let mut viewport = egui::Ui::new(
        ctx.clone(),
        "viewport".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    let mut ask = |intent: Intent| intents.0.push(intent);

    // Right of the Setup panel while it is shown, so that the chip never covers its heading.
    let chip_x = if panels.1.0 { SETUP_WIDTH + 10.0 } else { 10.0 };
    egui::Area::new("chip".into())
        .fixed_pos(egui::pos2(chip_x, 10.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.label(readout::status(&sim));
                if let Some(error) = &sim.error {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                }
            });
        });

    let mut free = ctx.viewport_rect();
    let bar = egui::Panel::bottom("bar").show(&mut viewport, |ui| {
        ui.horizontal(|ui| {
            let button = |ui: &mut egui::Ui, text: &str, intent: Intent, key: &str| {
                let enabled = needs(intent).is_none_or(|control| sim.supports(control));
                let response = ui
                    .add_enabled(enabled, egui::Button::new(text))
                    .on_hover_text(key);
                if enabled {
                    response
                } else {
                    response.on_disabled_hover_text(LIVE_ONLY)
                }
            };
            let play = if sim.ended {
                "replay"
            } else if sim.playing {
                "pause"
            } else {
                "play"
            };
            if button(ui, play, Intent::PlayPause, "Space").clicked() {
                ask(Intent::PlayPause);
            }
            if button(ui, "restart", Intent::Restart, "Home").clicked() {
                ask(Intent::Restart);
            }

            let seek = sim.supports(machsim_core::stream::Control::Seek);
            let mut fraction = readout::timeline_fraction(&sim);
            let slider = ui.add_enabled(
                seek,
                egui::Slider::new(&mut fraction, 0.0..=1.0).show_value(false),
            );
            if !seek {
                slider.on_disabled_hover_text(LIVE_ONLY);
            } else if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                ask(Intent::SeekFraction(fraction));
            }
            ui.monospace(readout::time_line(&sim));

            ui.separator();
            if button(ui, "-", Intent::SpeedDown, "[").clicked() {
                ask(Intent::SpeedDown);
            }
            let speed_on = sim.supports(machsim_core::stream::Control::Speed);
            ui.add_enabled_ui(speed_on, |ui| {
                egui::ComboBox::from_id_salt("speed")
                    .selected_text(readout::speed(sim.speed))
                    .show_ui(ui, |ui| {
                        for (index, step) in SPEED_STEPS.iter().enumerate() {
                            if ui.selectable_label(false, speed_label(*step)).clicked() {
                                ask(Intent::SpeedStep(index));
                            }
                        }
                    });
            });
            if button(ui, "+", Intent::SpeedUp, "]").clicked() {
                ask(Intent::SpeedUp);
            }

            ui.separator();
            let trail_text = if trail.visible {
                "hide trail"
            } else {
                "show trail"
            };
            if button(ui, trail_text, Intent::ToggleTrail, "T").clicked() {
                ask(Intent::ToggleTrail);
            }
            let mut shown = stock.visible;
            let has_stock = stock.grid.is_some();
            let toggle = ui
                .add_enabled(has_stock, egui::Checkbox::new(&mut shown, "stock"))
                .on_hover_text("S");
            if !has_stock {
                toggle.on_disabled_hover_text("the server runs without stock");
            } else if toggle.changed() {
                ask(Intent::ToggleStock);
            }
            if button(ui, "frame", Intent::Frame, "F").clicked() {
                ask(Intent::Frame);
            }
            if button(ui, "iso", Intent::View(View::Isometric), "0").clicked() {
                ask(Intent::View(View::Isometric));
            }
            if button(ui, "readout", Intent::TogglePanel, "Tab").clicked() {
                ask(Intent::TogglePanel);
            }
        });
    });
    free.max.y = free.max.y.min(bar.response.rect.min.y);

    if panels.1.0 {
        egui::Panel::left("setup")
            .exact_size(SETUP_WIDTH)
            .show(&mut viewport, |ui| setup(ui, &sim, &mut ask));
        free.min.x += SETUP_WIDTH;
    }

    if panels.0.0 {
        egui::Panel::right("readout")
            .exact_size(READOUT_WIDTH)
            .show(&mut viewport, |ui| {
                ui.heading("Readout");
                let [x, y, z] = readout::axes(&sim);
                egui::Grid::new("axes").num_columns(2).show(ui, |ui| {
                    for (name, value) in [("X", x), ("Y", y), ("Z", z)] {
                        ui.label(name);
                        ui.monospace(format!("{value} mm"));
                        ui.end_row();
                    }
                    ui.label("Spindle");
                    ui.label(readout::spindle(&sim));
                    ui.end_row();
                    ui.label("Coolant");
                    ui.label(readout::coolant(&sim));
                    ui.end_row();
                    ui.label("Tool");
                    ui.label(readout::tool(&sim));
                    ui.end_row();
                    ui.label("Time");
                    ui.monospace(readout::time_line(&sim));
                    ui.end_row();
                    ui.label("Stock");
                    ui.label(readout::stock(&stock));
                    ui.end_row();
                });
                if sim.out_of_travel {
                    ui.colored_label(egui::Color32::LIGHT_RED, "outside the travel");
                }
                if let Some(line) = setup_panel::change_line(&sim) {
                    ui.colored_label(ACTIVE, line);
                }
            });
        free.max.x -= READOUT_WIDTH;
    }

    // What the panels leave is the 3D view, so that a framed box is never behind a panel.
    let free = free * ctx.pixels_per_point();
    // Pixel coordinates of a window are far inside u32; negative or empty rects give no viewport.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rect = (free.width() >= 1.0 && free.height() >= 1.0).then(|| {
        (
            UVec2::new(free.min.x.max(0.0) as u32, free.min.y.max(0.0) as u32),
            UVec2::new(free.width() as u32, free.height() as u32),
        )
    });
    if view.0 != rect {
        view.0 = rect;
    }
    hover.pointer = ctx.is_pointer_over_egui() || ctx.egui_wants_pointer_input();
    hover.keyboard = ctx.egui_wants_keyboard_input();
    Ok(())
}

/// The Setup panel: the three drop-downs and Reload, the status line, the tool table, the magazine and the warnings.
fn setup(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(Intent)) {
    ui.heading(setup_panel::heading(sim));
    let enabled = sim.configurable();
    egui::Grid::new("choices").num_columns(2).show(ui, |ui| {
        for (label, kind) in [
            ("Machine", ConfigKind::Machine),
            ("Tools", ConfigKind::Tools),
            ("Material", ConfigKind::Material),
        ] {
            ui.label(label);
            let combo = ui.add_enabled_ui(enabled, |ui| {
                egui::ComboBox::from_id_salt(label)
                    .selected_text(egui::RichText::new(setup_panel::choice(sim, kind)).strong())
                    .show_ui(ui, |ui| {
                        for (index, (name, current)) in
                            setup_panel::entries(sim, kind).into_iter().enumerate()
                        {
                            let text = if current {
                                egui::RichText::new(name).strong()
                            } else {
                                egui::RichText::new(name)
                            };
                            if ui.selectable_label(current, text).clicked() {
                                ask(Intent::Choose(kind, index));
                            }
                        }
                    });
            });
            if !enabled {
                combo.response.on_disabled_hover_text(LIVE_ONLY);
            }
            ui.end_row();
        }
    });
    let reload = ui
        .add_enabled(enabled, egui::Button::new("Reload"))
        .on_hover_text("R");
    if !enabled {
        reload.on_disabled_hover_text(LIVE_ONLY);
    } else if reload.clicked() {
        ask(Intent::Reload);
    }
    let (status, text) = setup_panel::status(sim);
    let colour = match status {
        Status::Loaded => LOADED,
        Status::Error => ERROR,
        Status::Warnings => WARNING,
    };
    ui.colored_label(colour, text);
    if let Some(line) = setup_panel::change_line(sim) {
        ui.colored_label(ACTIVE, line);
    }

    ui.separator();
    ui.strong("Tool table");
    egui::Grid::new("tools")
        .num_columns(5)
        .striped(true)
        .show(ui, |ui| {
            for row in setup_panel::tool_rows(sim) {
                let cell = |ui: &mut egui::Ui, text: &str| {
                    if row.current {
                        ui.colored_label(ACTIVE, text);
                    } else {
                        ui.label(text);
                    }
                };
                for text in [
                    &row.number,
                    &row.name,
                    &row.kind_and_size,
                    &row.flutes,
                    &row.length,
                ] {
                    cell(ui, text);
                }
                ui.end_row();
            }
        });

    let magazine = setup_panel::magazine_rows(sim);
    if !magazine.is_empty() {
        ui.separator();
        ui.strong("Magazine");
        for (text, active) in magazine {
            if active {
                ui.colored_label(ACTIVE, text);
            } else {
                ui.label(text);
            }
        }
    }

    ui.separator();
    ui.strong("Warnings");
    egui::ScrollArea::vertical()
        .max_height(160.0)
        .show(ui, |ui| {
            for line in setup_panel::warning_lines(sim) {
                ui.colored_label(WARNING, line);
            }
        });
}
