//! "Save setup as file" under the Files section (spec 2vw2 part C, ux-notes): the button, the name row, the replace
//! question and the result with the start command.

use bevy_egui::egui;

use super::icons::{self, Icon, Look};
use super::theme::{self, ERROR};
use crate::job_edit::{JobIntent, JobUi};
use crate::model::Sim;
use crate::setup_save::SetupIntent;

/// The button and what hangs under it; its requests become `JobIntent::Setup`.
pub fn show(ui: &mut egui::Ui, sim: &Sim, job: &mut JobUi, ask: &mut impl FnMut(JobIntent)) {
    let now = ui.input(|input| input.time);
    let arrived = job.setup_save.tick(
        sim.start
            .saved
            .as_ref()
            .map(|(n, path)| (*n, path.as_str())),
        sim.start.setup_exists,
        now,
    );
    let enabled = crate::setup_save::can_save(sim);
    let button = ui
        .add_enabled(enabled.is_ok(), egui::Button::new("Save setup as file..."))
        .on_hover_text("Ctrl+Alt+S");
    if let Err(reason) = enabled {
        button.on_disabled_hover_text(reason);
    } else if button.clicked() {
        ask(JobIntent::Setup(SetupIntent::Open));
    }
    if job.setup_save.replace.is_some() {
        replace_row(ui, job, ask);
    } else if job.setup_save.row.is_some() {
        name_row(ui, job, ask);
    }
    if job.setup_save.saved.is_some() {
        result(ui, job, now);
        if arrived {
            // The panel scrolls: a result that came in below the fold is brought into view once.
            ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
        }
        // The result goes by itself after ten seconds.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(1));
    }
}

fn name_row(ui: &mut egui::Ui, job: &mut JobUi, ask: &mut impl FnMut(JobIntent)) {
    let focus = std::mem::take(&mut job.setup_save.focus);
    let Some(text) = &mut job.setup_save.row else {
        return;
    };
    ui.horizontal(|ui| {
        let response = ui.add(
            egui::TextEdit::singleline(text)
                .hint_text("name")
                .desired_width(ui.available_width() - theme::SAVE_NAME_RESERVE),
        );
        if focus {
            response.request_focus();
        }
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ask(JobIntent::Setup(SetupIntent::Cancel));
        } else if ui.button("Save").clicked() || entered {
            ask(JobIntent::Setup(SetupIntent::Named(text.clone())));
        }
    });
    if let Some(rule) = job.setup_save.name_error {
        ui.label(theme::coloured(format!("a setup name is {rule}"), ERROR));
    }
}

fn replace_row(ui: &mut egui::Ui, job: &JobUi, ask: &mut impl FnMut(JobIntent)) {
    let Some(name) = &job.setup_save.replace else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(format!("Replace `{name}`?"));
        if ui.button("Replace").clicked() {
            ask(JobIntent::Setup(SetupIntent::ConfirmReplace));
        }
        if ui.button("Cancel").clicked() {
            ask(JobIntent::Setup(SetupIntent::Cancel));
        }
    });
}

/// The file and the command that starts a server from it, each with a Copy button.
fn result(ui: &mut egui::Ui, job: &mut JobUi, now: f64) {
    let Some(saved) = job.setup_save.saved.clone() else {
        return;
    };
    ui.label(theme::small("SAVED").color(theme::TEXT_SECONDARY));
    for text in [saved.path.clone(), saved.command()] {
        ui.horizontal(|ui| {
            let tip = if job.setup_save.just_copied(&text, now) {
                "Copied"
            } else {
                "Copy"
            };
            if icons::button(ui, Icon::Copy, tip, Look::Plain, Ok(())).clicked() {
                ui.ctx().copy_text(text.clone());
                job.setup_save.copied = Some((text.clone(), now));
            }
            ui.add(
                egui::Label::new(theme::mono(text.as_str()))
                    .selectable(true)
                    .wrap(),
            );
        });
    }
}
