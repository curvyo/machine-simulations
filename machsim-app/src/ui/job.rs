//! The Job section of the left panel: the job choice, saving, the questions it asks, and the stock fields.

use bevy_egui::egui;
use machsim_core::job::StockField;

use super::ERROR;
use crate::job_edit::{JobIntent, JobUi, Typed, commit_text, index_of};
use crate::job_panel;
use crate::model::Sim;

/// Width of a number field.
const FIELD_WIDTH: f32 = 68.0;
/// Height of a number field and of its label.
const FIELD_HEIGHT: f32 = 22.0;
/// Width of the label left of a field, and of the one right of the first field of a row.
const LABEL_WIDTH: f32 = 58.0;
const LABEL_WIDTH_RIGHT: f32 = 40.0;
/// Room at the right of a field for its unit.
const UNIT_ROOM: i8 = 26;

/// Draws the Job section; every request becomes an intent through `ask`.
pub(super) fn show(ui: &mut egui::Ui, sim: &Sim, job: &mut JobUi, ask: &mut impl FnMut(JobIntent)) {
    ui.heading(job_panel::heading(sim));
    let editable = sim.job_editable();
    choice_row(ui, sim, ask);
    save_row(ui, sim, ask);
    questions(ui, job, ask);
    if let Some(error) = &sim.save_error {
        ui.colored_label(ERROR, error);
    }
    stock_section(ui, sim, job, editable, ask);
}

/// The job choice with its New button.
fn choice_row(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(JobIntent)) {
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("job-choice")
            .width(ui.available_width() - 40.0)
            .selected_text(egui::RichText::new(job_panel::title(sim)).strong())
            .show_ui(ui, |ui| {
                for (name, current) in job_panel::entries(sim) {
                    if ui.selectable_label(current, name.clone()).clicked() && !current {
                        ask(JobIntent::Load(name));
                    }
                }
            });
        if ui
            .add_enabled(sim.configurable(), egui::Button::new("+"))
            .on_hover_text("New job")
            .on_disabled_hover_text(crate::setup_panel::LIVE_ONLY)
            .clicked()
        {
            ask(JobIntent::New);
        }
    });
}

/// Save and Save as.
fn save_row(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(JobIntent)) {
    ui.horizontal(|ui| {
        let connected = sim.info.is_some() && sim.connection == crate::model::Connection::Connected;
        if ui
            .add_enabled(connected, egui::Button::new("Save"))
            .on_hover_text("Ctrl+S")
            .clicked()
        {
            ask(JobIntent::Save);
        }
        if ui
            .add_enabled(connected, egui::Button::new("Save as"))
            .on_hover_text("Ctrl+Shift+S")
            .clicked()
        {
            ask(JobIntent::SaveAs);
        }
    });
}

/// The inline questions: discard, the name to save under, replace.
fn questions(ui: &mut egui::Ui, job: &mut JobUi, ask: &mut impl FnMut(JobIntent)) {
    if job.discard.is_some() {
        ui.horizontal(|ui| {
            ui.label("Discard changes?");
            if ui.button("Discard").clicked() {
                ask(JobIntent::Discard);
            }
            if ui.button("Cancel").clicked() {
                ask(JobIntent::CancelDiscard);
            }
        });
    }
    if let Some(name) = job.replace.clone() {
        ui.horizontal(|ui| {
            ui.label(format!("Replace `{name}`?"));
            if ui.button("Replace").clicked() {
                ask(JobIntent::ConfirmReplace);
            }
            if ui.button("Cancel").clicked() {
                ask(JobIntent::CancelSave);
            }
        });
    } else if let Some(text) = &mut job.save_as {
        let response = ui.add(
            egui::TextEdit::singleline(text)
                .hint_text("name")
                .desired_width(ui.available_width() - 8.0),
        );
        response.request_focus();
        if response.lost_focus() {
            if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                ask(JobIntent::CancelSave);
            } else if ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                ask(JobIntent::SaveNamed(text.clone()));
            }
        }
        if let Some(rule) = &job.name_error {
            ui.colored_label(ERROR, format!("a job name is {rule}"));
        }
    }
}

/// The Stock section: five fields and two read-only lines.
fn stock_section(
    ui: &mut egui::Ui,
    sim: &Sim,
    job: &mut JobUi,
    editable: Result<(), &'static str>,
    ask: &mut impl FnMut(JobIntent),
) {
    ui.separator();
    ui.label(egui::RichText::new("STOCK").small().weak());
    let Some(fields) = job_panel::stock_fields(sim) else {
        ui.weak(job_panel::NO_STOCK);
        return;
    };
    // Two fields per row where they pair (X and Y, Length and Width), the thickness alone.
    for row in fields.chunks(2) {
        ui.horizontal(|ui| {
            for (column, (field, label, shown)) in row.iter().enumerate() {
                let width = if column == 0 {
                    LABEL_WIDTH
                } else {
                    LABEL_WIDTH_RIGHT
                };
                ui.add_sized([width, FIELD_HEIGHT], egui::Label::new(*label).truncate());
                field_ui(ui, sim, job, (*field, shown), editable, ask);
            }
        });
    }
    for (index, state) in job.fields.iter().enumerate() {
        if let Some(range) = &state.error {
            ui.colored_label(
                ERROR,
                format!(
                    "{}: {range}",
                    job_panel::label(crate::job_edit::FIELDS[index])
                ),
            );
        }
    }
    if let Some(error) = &sim.job_error {
        ui.colored_label(ERROR, error);
    }
    ui.horizontal(|ui| {
        for line in [job_panel::top_line(sim), job_panel::cell_line(sim)]
            .into_iter()
            .flatten()
        {
            ui.weak(line);
        }
    });
}

/// One number field. Enter or leaving it with a valid value sends it, Esc restores the value, a wrong text keeps
/// the field with an error border and its range below.
fn field_ui(
    ui: &mut egui::Ui,
    sim: &Sim,
    job: &mut JobUi,
    (field, shown): (StockField, &str),
    editable: Result<(), &'static str>,
    ask: &mut impl FnMut(JobIntent),
) {
    let index = index_of(field);
    let invalid = job.fields[index].error.is_some();
    let mut text = job.fields[index]
        .text
        .clone()
        .unwrap_or_else(|| shown.to_owned());
    // The border keeps its width while valid, so that an error does not move the fields next to it.
    let stroke = egui::Stroke::new(
        1.5,
        if invalid {
            ERROR
        } else {
            egui::Color32::TRANSPARENT
        },
    );
    {
        let response = egui::Frame::NONE
            .stroke(stroke)
            .corner_radius(3.0)
            .show(ui, |ui| {
                ui.add_enabled(
                    editable.is_ok(),
                    egui::TextEdit::singleline(&mut text)
                        .min_size(egui::vec2(FIELD_WIDTH, FIELD_HEIGHT - 4.0))
                        .id(egui::Id::new(("job-field", field.key())))
                        .desired_width(FIELD_WIDTH)
                        .horizontal_align(egui::Align::Max)
                        .margin(egui::Margin {
                            left: 4,
                            right: UNIT_ROOM,
                            top: 2,
                            bottom: 2,
                        }),
                )
            })
            .inner;
        ui.painter().text(
            response.rect.right_center() - egui::vec2(5.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            "mm",
            egui::FontId::proportional(11.0),
            ui.visuals().weak_text_color(),
        );
        if let Err(reason) = editable {
            response.clone().on_disabled_hover_text(reason);
            return;
        }
        if response.changed() {
            job.fields[index].text = Some(text.clone());
        }
        if response.lost_focus() {
            let (escape, enter) = ui.input(|input| {
                (
                    input.key_pressed(egui::Key::Escape),
                    input.key_pressed(egui::Key::Enter),
                )
            });
            if escape {
                ask(JobIntent::Revert(field));
            } else {
                let wrong = matches!(
                    commit_text(&job.current(sim), field, &text),
                    Typed::Invalid(_)
                );
                ask(JobIntent::Typed(field, text.clone()));
                if wrong && enter {
                    response.request_focus();
                }
            }
        }
    }
}
