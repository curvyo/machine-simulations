//! The egui widgets: status chip, readout panel and the bottom bar. They only draw and return requests.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use machsim_core::stream::SpeedFactor;

use crate::camera::View;
use crate::controls::{Intent, Intents, PanelShown, SPEED_STEPS, needs};
use crate::model::{Sim, Trail};
use crate::readout;
use crate::scene::UiHover;
use crate::stock::StockView;

const LIVE_ONLY: &str = "live run: not available";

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
    panel: Res<PanelShown>,
    mut intents: ResMut<Intents>,
    mut hover: ResMut<UiHover>,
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

    egui::Area::new("chip".into())
        .fixed_pos(egui::pos2(10.0, 10.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.label(readout::status(&sim));
                if let Some(error) = &sim.error {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                }
            });
        });

    egui::Panel::bottom("bar").show(&mut viewport, |ui| {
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

    if panel.0 {
        egui::Panel::right("readout")
            .exact_size(190.0)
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
            });
    }

    hover.pointer = ctx.is_pointer_over_egui() || ctx.egui_wants_pointer_input();
    hover.keyboard = ctx.egui_wants_keyboard_input();
    Ok(())
}
