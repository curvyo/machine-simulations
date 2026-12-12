//! The status chip above the 3D view.

use bevy_egui::egui;

use super::SETUP_WIDTH;
use crate::model::Sim;
use crate::readout;

/// Draws the status chip, right of the Setup panel while it is shown so that the chip never covers its heading.
pub(super) fn show(ctx: &egui::Context, sim: &Sim, setup_shown: bool) {
    let chip_x = if setup_shown {
        SETUP_WIDTH + 10.0
    } else {
        10.0
    };
    egui::Area::new("chip".into())
        .fixed_pos(egui::pos2(chip_x, 10.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.label(readout::status(sim));
                if let Some(error) = &sim.error {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                }
            });
        });
}
