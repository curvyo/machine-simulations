//! The Job tab: the job, the files it uses (machine, tools, material) and the warnings about them.

use bevy_egui::egui;

use super::job;
use super::theme::{self, ACTIVE, ERROR, OK, WARN};
use super::widgets::{label_cell, option, section};
use crate::controls::{ConfigKind, Intent};
use crate::job_edit::{JobIntent, JobUi};
use crate::model::Sim;
use crate::setup_panel::{self, LIVE_ONLY, Status};

/// Draws the Job tab; its clicks become intents through `ask` and `ask_job`.
pub(super) fn show(
    ui: &mut egui::Ui,
    sim: &Sim,
    (job, tools): (&mut JobUi, &mut crate::tools_edit::ToolsUi),
    ask: &mut impl FnMut(Intent),
    ask_job: &mut impl FnMut(JobIntent),
) {
    // The question of a request that came from this tab while the tool library is unsaved.
    super::tool_library::discard_row(ui, tools, &mut |intent| ask_job(JobIntent::Tools(intent)));
    job::show(ui, sim, job, ask_job);
    // The files are the way to a job; once a job is loaded they are out of the way.
    section(ui, "files", "Files", sim.job.name.is_none(), |ui| {
        let enabled = sim.configurable();
        choices(ui, sim, enabled, ask);
        reload(ui, enabled, ask);
        status_line(ui, sim);
    });
    // Outside the collapsing section: Ctrl+Alt+S must show its row whether the section is open or not.
    super::setup_save::show(ui, sim, job, ask_job);
    warnings(ui, sim);
    job::power_section(ui, sim);
}

/// The drop-downs for machine, tools and material.
fn choices(ui: &mut egui::Ui, sim: &Sim, enabled: bool, ask: &mut impl FnMut(Intent)) {
    egui::Grid::new("choices").num_columns(2).show(ui, |ui| {
        for (label, kind) in [
            ("Machine", ConfigKind::Machine),
            ("Tools", ConfigKind::Tools),
            ("Material", ConfigKind::Material),
        ] {
            label_cell(
                ui,
                theme::LABEL_WIDTH,
                theme::secondary(label),
                egui::Sense::hover(),
            );
            // The machine is chosen on the start screen (spec s9ke part C).
            if kind == ConfigKind::Machine {
                super::machine_button::show(ui, sim, ask);
                ui.end_row();
                continue;
            }
            let combo = ui.add_enabled_ui(enabled, |ui| {
                egui::ComboBox::from_id_salt(label)
                    .width(ui.available_width() - theme::ICON)
                    .selected_text(egui::RichText::new(setup_panel::choice(sim, kind)).strong())
                    .show_ui(ui, |ui| {
                        for (index, (name, current)) in
                            setup_panel::entries(sim, kind).into_iter().enumerate()
                        {
                            if option(ui, current, &name).clicked() {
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
        .on_hover_text("Reload the files (R)");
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
        Status::Loaded => OK,
        Status::Error => ERROR,
        Status::Warnings => WARN,
    };
    ui.label(theme::coloured(text, colour));
    if let Some(line) = setup_panel::change_line(sim) {
        ui.label(theme::coloured(line, ACTIVE));
    }
}

/// The warnings about the configuration; the section exists only with warnings.
fn warnings(ui: &mut egui::Ui, sim: &Sim) {
    let lines = setup_panel::warning_lines(sim);
    if lines.is_empty() {
        return;
    }
    let title = format!("Warnings ({})", lines.len());
    section(ui, "warnings", &title, true, |ui| {
        for line in lines {
            ui.label(theme::coloured(line, WARN));
        }
    });
}
