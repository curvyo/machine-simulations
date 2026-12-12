//! The readout panel: position, spindle, coolant, tool, time, stock.

use bevy_egui::egui;

use super::ACTIVE;
use crate::gcode_panel;
use crate::model::Sim;
use crate::readout;
use crate::setup_panel;
use crate::stock::StockView;

/// Draws the readout panel of the simulation and the stock.
pub(super) fn show(ui: &mut egui::Ui, sim: &Sim, stock: &StockView) {
    ui.heading("Readout");
    let [x, y, z] = readout::axes(sim);
    egui::Grid::new("axes").num_columns(2).show(ui, |ui| {
        for (name, value) in [("X", x), ("Y", y), ("Z", z)] {
            ui.label(name);
            ui.monospace(format!("{value} mm"));
            ui.end_row();
        }
        ui.label("Spindle");
        ui.label(readout::spindle(sim));
        ui.end_row();
        ui.label("Coolant");
        ui.label(readout::coolant(sim));
        ui.end_row();
        ui.label("Tool");
        ui.label(readout::tool(sim));
        ui.end_row();
        ui.label("Time");
        ui.monospace(readout::time_line(sim));
        ui.end_row();
        ui.label("Stock");
        ui.label(readout::stock(stock));
        ui.end_row();
    });
    if let Some(line) = gcode_panel::readout_line(sim) {
        ui.label(line);
    }
    if let Some(line) = readout::probe(sim) {
        ui.label(line);
    }
    if sim.out_of_travel {
        ui.colored_label(egui::Color32::LIGHT_RED, "outside the travel");
    }
    if let Some(line) = setup_panel::change_line(sim) {
        ui.colored_label(ACTIVE, line);
    }
}
