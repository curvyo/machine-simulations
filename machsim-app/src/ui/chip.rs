//! The status chip above the 3D view.

use bevy_egui::egui;

use super::theme;

use crate::model::Sim;
use crate::readout;
use crate::server_state;

/// Draws the status chip, right of the left column (Setup, G-code) that is `left_width` points wide, so that the chip
/// never covers a heading.
pub(super) fn show(ctx: &egui::Context, sim: &Sim, left_width: f32) -> egui::Rect {
    let chip_x = left_width + theme::SPACE_M;
    let area = egui::Area::new("chip".into())
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(chip_x, theme::SPACE_M))
        .show(ctx, |ui| {
            theme::card_frame().show(ui, |ui| {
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
        });
    area.response.rect
}
