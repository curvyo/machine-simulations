//! The status chip above the 3D view.

use bevy_egui::egui;

use super::theme;

use crate::model::Sim;
use crate::readout;

/// Draws the status chip, right of the left column (Setup, G-code) that is `left_width` points wide, so that the chip
/// never covers a heading.
pub(super) fn show(ctx: &egui::Context, sim: &Sim, left_width: f32) {
    let chip_x = left_width + theme::SPACE_M;
    egui::Area::new("chip".into())
        .fixed_pos(egui::pos2(chip_x, theme::SPACE_M))
        .show(ctx, |ui| {
            theme::card_frame().show(ui, |ui| {
                ui.add(
                    egui::Label::new(readout::status(sim)).wrap_mode(egui::TextWrapMode::Extend),
                );
                if let Some(error) = &sim.error {
                    ui.label(theme::coloured(error, theme::ERROR));
                }
            });
        });
}
