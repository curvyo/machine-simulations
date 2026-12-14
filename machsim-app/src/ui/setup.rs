//! The Setup panel with its choices, status, tool table, magazine and warnings.

use bevy_egui::egui;

use super::{ACTIVE, ERROR, LOADED, WARNING, job};
use crate::controls::{ConfigKind, Intent};
use crate::job_edit::{JobIntent, JobUi};
use crate::model::Sim;
use crate::setup_panel::{self, LIVE_ONLY, Status};

/// Draws the left panel: the Job section, then the files and what they hold; its clicks become intents through `ask`
/// and `ask_job`.
pub(super) fn show(
    ui: &mut egui::Ui,
    sim: &Sim,
    (job, picker): (&mut JobUi, &mut crate::tool_pick::ToolPicker),
    ask: &mut impl FnMut(Intent),
    ask_job: &mut impl FnMut(JobIntent),
) {
    job::show(ui, sim, job, ask_job);
    super::tool::show(ui, sim, picker, ask_job);
    ui.separator();
    let enabled = sim.configurable();
    egui::CollapsingHeader::new("Files")
        .id_salt("files")
        .default_open(sim.job.name.is_none())
        .show(ui, |ui| {
            choices(ui, sim, enabled, ask);
            reload(ui, enabled, ask);
            status_line(ui, sim);
        });
    tool_table(ui, sim);
    magazine(ui, sim);
    warnings(ui, sim);
}

/// The drop-downs for machine, tools and material.
fn choices(ui: &mut egui::Ui, sim: &Sim, enabled: bool, ask: &mut impl FnMut(Intent)) {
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
}

/// The Reload button, live only as the choices are.
fn reload(ui: &mut egui::Ui, enabled: bool, ask: &mut impl FnMut(Intent)) {
    let reload = ui
        .add_enabled(enabled, egui::Button::new("Reload"))
        .on_hover_text("R");
    if !enabled {
        reload.on_disabled_hover_text(LIVE_ONLY);
    } else if reload.clicked() {
        ask(Intent::Reload);
    }
}

/// The status line of the configuration and the active change.
fn status_line(ui: &mut egui::Ui, sim: &Sim) {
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
}

/// The tool table; the current tool is drawn in the active colour.
fn tool_table(ui: &mut egui::Ui, sim: &Sim) {
    ui.separator();
    ui.strong("Tool table");
    egui::ScrollArea::horizontal()
        .id_salt("tool-table")
        .show(ui, |ui| tool_grid(ui, sim));
}

/// The rows of the tool table; the gauge length (spec n030) comes before the flutes and the cutting length, which are
/// only shown, so that it stays in view in the narrow panel.
fn tool_grid(ui: &mut egui::Ui, sim: &Sim) {
    ui.spacing_mut().item_spacing.x = 6.0;
    egui::Grid::new("tools")
        .num_columns(6)
        .striped(true)
        .show(ui, |ui| {
            for heading in ["Tool", "Name", "Shape", "Gauge", "Flutes", "Length"] {
                ui.weak(heading);
            }
            ui.end_row();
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
                    &row.gauge,
                    &row.flutes,
                    &row.length,
                ] {
                    cell(ui, text);
                }
                ui.end_row();
            }
        });
}

/// The magazine slots, shown only when there are any.
fn magazine(ui: &mut egui::Ui, sim: &Sim) {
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
}

/// The warnings about the configuration in a scroll area.
fn warnings(ui: &mut egui::Ui, sim: &Sim) {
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
