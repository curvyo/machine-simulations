//! The readout panel: position, spindle, coolant, tool, time, stock. Labels left in the secondary colour, values right.

use bevy_egui::egui;

use super::theme::{self, ACTIVE, WARN};
use crate::gcode_panel;
use crate::model::Sim;
use crate::readout;
use crate::setup_panel;
use crate::stock::StockView;

/// One row: the label left, the value right (monospace for numbers).
fn row(ui: &mut egui::Ui, label: &str, value: egui::RichText) -> egui::Response {
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(theme::secondary(label)).truncate());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(value).truncate())
        })
        .inner
    })
    .inner
}

/// Draws the readout panel of the simulation and the stock; `chosen` is the tool Continue would mount at a hold.
pub(super) fn show(ui: &mut egui::Ui, sim: &Sim, stock: &StockView, chosen: Option<u32>) {
    ui.spacing_mut().item_spacing.y = theme::SPACE_XS;
    let [x, y, z] = readout::axes(sim);
    let laser = readout::laser(sim);
    let axes = if sim.info.as_ref().is_some_and(|info| info.phantom_z) {
        &[("X", x), ("Y", y)][..]
    } else {
        &[("X", x), ("Y", y), ("Z", z)][..]
    };
    for (name, value) in axes {
        row(ui, name, theme::mono(format!("{value} mm")));
    }
    theme::separator(ui);
    if let Some(line) = laser {
        // A laser has no spindle, coolant, tool or stock to cut: one line for the beam and one for the air.
        // Room for two lines: a long value (S with decimals during a ramp) wraps without moving the rows below.
        let height = ui.text_style_height(&egui::TextStyle::Body) * 2.0;
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| ui.label(egui::RichText::new(line)),
        );
        if let Some(air) = readout::air_assist(sim) {
            ui.label(egui::RichText::new(air));
        }
        row(ui, "Time", theme::mono(readout::time_line(sim)));
        footer(ui, sim);
        return;
    }
    row(ui, "Spindle", egui::RichText::new(readout::spindle(sim)));
    row(ui, "Coolant", egui::RichText::new(readout::coolant(sim)));
    tool_rows(ui, sim, chosen);
    row(ui, "Time", theme::mono(readout::time_line(sim)));
    let removed = readout::stock(stock);
    let (short, full) = match removed.split_once(" (") {
        Some((short, _)) => (short.replace("mm^3", "mm\u{b3}"), removed.clone()),
        None => (removed.clone(), removed.clone()),
    };
    row(ui, "Stock", egui::RichText::new(short)).on_hover_text(full);
    footer(ui, sim);
}

/// The lines under the rows: the G-code line, the probe, the travel notes and a running change.
fn footer(ui: &mut egui::Ui, sim: &Sim) {
    if let Some(line) = gcode_panel::readout_line(sim) {
        row_text(ui, &line);
    }
    if let Some(line) = readout::probe(sim) {
        row_text(ui, &line);
    }
    for (label, value, colour) in readout::homing_rows(sim) {
        let text = match colour {
            readout::RowColour::Text => theme::mono(value),
            readout::RowColour::Secondary => theme::mono(value).color(theme::TEXT_SECONDARY),
            readout::RowColour::Ok => theme::mono(value).color(theme::OK),
            readout::RowColour::Error => theme::mono(value).color(theme::ERROR),
        };
        row(ui, label, text);
    }
    for note in readout::travel_notes(sim) {
        ui.add_space(theme::SPACE_XS);
        ui.label(theme::coloured(note, WARN));
    }
    if let Some(line) = setup_panel::change_line(sim) {
        ui.label(theme::coloured(line, ACTIVE));
    }
}

/// The Tool row: the tool in the spindle now. At a hold a row below it says what Continue mounts, in the active colour when
/// that is not what the program asks for.
fn tool_rows(ui: &mut egui::Ui, sim: &Sim, chosen: Option<u32>) {
    row(ui, "Tool", egui::RichText::new(readout::tool(sim)));
    if let Some(next) = readout::chosen(sim, chosen) {
        let differs = sim
            .hold
            .is_some_and(|hold| crate::tool_pick::differs(&hold, chosen));
        let colour = if differs { ACTIVE } else { theme::TEXT };
        row(ui, "Mount next", theme::coloured(next, colour));
    }
}

/// A line of the form `Label: value` split into the two columns of a row; any other line as it is.
fn row_text(ui: &mut egui::Ui, line: &str) {
    match line.split_once(": ") {
        Some((label, value)) => {
            row(ui, label, egui::RichText::new(value));
        }
        None => {
            ui.label(line);
        }
    }
}
