//! The status chip above the 3D view; it is the button that shows the start screen over a run (spec s9ke part C).

use bevy_egui::egui;

use super::theme;

use crate::controls::Intent;
use crate::model::{Connection, Sim};
use crate::readout;
use crate::server_state;
use crate::start_plugin::run_blocks_open;

/// What the chip's tooltip says while a live run runs or holds.
pub const STOP_FIRST: &str = "stop the run to change the setup";

/// Where `ui::draw` leaves whether the chip's tooltip is to show without a pointer (the screenshot step `hint:chip`).
pub(super) fn hint_id() -> egui::Id {
    egui::Id::new("chip-hint")
}

/// Whether a click on the chip does something: the app is connected to a server that told its setup.
fn clickable(sim: &Sim) -> bool {
    sim.connection == Connection::Connected
        && sim.info.is_some()
        && server_state::card(sim).is_none()
}

/// Draws the status chip, right of the left column (Setup, G-code) that is `left_width` points wide, so that the chip
/// never covers a heading. A click asks for the start screen.
pub(super) fn show(
    ctx: &egui::Context,
    sim: &Sim,
    left_width: f32,
    ask: &mut impl FnMut(Intent),
) -> egui::Rect {
    let chip_x = left_width + theme::SPACE_M;
    let area = egui::Area::new("chip".into())
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(chip_x, theme::SPACE_M))
        .show(ctx, |ui| {
            let background = ui.painter().add(egui::Shape::Noop);
            let framed = theme::card_frame().show(ui, |ui| {
                let text = readout::status(sim);
                let failed = server_state::chip(sim).is_some_and(|(_, error)| error);
                let text = if failed {
                    theme::coloured(text, theme::ERROR)
                } else {
                    egui::RichText::new(text)
                };
                ui.add(egui::Label::new(text).wrap_mode(egui::TextWrapMode::Extend));
                if let Some(error) = &sim.error {
                    ui.label(theme::coloured(error, theme::ERROR));
                }
            });
            let rect = framed.response.rect;
            if clickable(sim) {
                let blocked = run_blocks_open(sim);
                let sense = if blocked {
                    egui::Sense::hover()
                } else {
                    egui::Sense::click()
                };
                let response = ui.interact(rect, egui::Id::new("chip-button"), sense);
                if response.hovered() && !blocked {
                    ui.painter().set(
                        background,
                        egui::Shape::rect_filled(
                            rect,
                            egui::CornerRadius::same(theme::RADIUS),
                            theme::BG_HOVER,
                        ),
                    );
                }
                if blocked && ctx.data(|data| data.get_temp(hint_id())).unwrap_or(false) {
                    response.show_tooltip_text(STOP_FIRST);
                } else if blocked {
                    response.on_hover_text(STOP_FIRST);
                } else if response.clicked() {
                    ask(Intent::ToggleStart);
                }
            }
        });
    area.response.rect
}
