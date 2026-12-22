//! The Job section of the left panel: the job choice, saving, the questions it asks, and the stock fields.

use bevy_egui::egui;
use machsim_core::job::StockField;

use super::icons::{self, Icon, Look};
use super::theme::{self, ERROR};
use super::widgets::{label_cell, number_input, section};
use crate::job_edit::{JobIntent, JobUi, Typed, commit_text, index_of};
use crate::job_panel;
use crate::model::Sim;

/// Draws the Job tab's job part: the job choice, saving, the questions, the stock fields, the work zero and the probes;
/// every request becomes an intent through `ask`.
pub fn show(ui: &mut egui::Ui, sim: &Sim, job: &mut JobUi, ask: &mut impl FnMut(JobIntent)) {
    let editable = sim.job_editable();
    choice_row(ui, sim, ask);
    save_row(ui, sim, ask);
    questions(ui, job, ask);
    // The refusal for an unsaved library is one line with its button, at the Save row it answers; any other error is red.
    super::tool_library::refusal(ui, sim, &mut |intent| ask(JobIntent::Tools(intent)));
    if let Some(error) = sim
        .save_error
        .as_ref()
        .filter(|text| !super::tool_library::is_refusal(text))
    {
        ui.label(theme::coloured(error, ERROR));
    }
    section(ui, "stock", job_panel::stock_title(sim), true, |ui| {
        stock_section(ui, sim, job, editable, ask);
    });
    super::probes::work_zero(ui, sim, editable, ask);
    laser_section(ui, sim, job);
    super::probes::probes(ui, sim, job, editable, ask);
    if super::widgets::section_toggled(ui) {
        job.pending().into_iter().for_each(&mut *ask);
    }
}

/// The Laser section: the machine's power, `S` of full power, curve and air assist, read-only; a value the machine file or
/// the catalog entry does not state is tagged `assumed`. Only on a laser.
fn laser_section(ui: &mut egui::Ui, sim: &Sim, job: &mut JobUi) {
    let rows = job_panel::laser_rows(sim);
    if rows.is_empty() {
        return;
    }
    section(ui, "laser", "Laser", true, |ui| {
        for (label, value, assumed) in rows {
            ui.horizontal(|ui| {
                label_cell(
                    ui,
                    theme::LABEL_WIDTH,
                    theme::secondary(label),
                    egui::Sense::hover(),
                );
                ui.label(theme::mono(value));
                if assumed {
                    ui.label(theme::small("assumed"))
                        .on_hover_text(crate::start_machines::ASSUMED_HINT);
                }
            });
        }
        ui.checkbox(&mut job.frame_boxes, "Frame");
    });
}

/// The width of a column of the power table.
const POWER_COLUMN: f32 = 72.0;
/// The height of a row of the power table; six rows show before it scrolls.
const POWER_ROW: f32 = 18.0;

/// The Power table section: S, watts and counted time of every S that burned, and the totals under it (spec qrdr criterion 27).
/// A section of its own, under the warnings: in the Laser section it pushed them below the fold of a 1280 x 800 window.
pub(super) fn power_section(ui: &mut egui::Ui, sim: &Sim) {
    if job_panel::meter_rows(sim).is_empty() {
        return;
    }
    section(ui, "power", "Power table", true, |ui| power_table(ui, sim));
}

/// One cell of the power table: the text at the right edge of its column.
fn power_cell(ui: &mut egui::Ui, text: egui::RichText) {
    ui.allocate_ui_with_layout(
        egui::vec2(POWER_COLUMN, POWER_ROW),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| ui.label(text),
    );
}

fn power_table(ui: &mut egui::Ui, sim: &Sim) {
    let rows = job_panel::meter_rows(sim);
    // Both grids have the same column width and no spacing, so the heads stand over their numbers.
    egui::Grid::new("power-head")
        .num_columns(3)
        .min_col_width(POWER_COLUMN)
        .spacing([0.0, 0.0])
        .show(ui, |ui| {
            for head in ["S", "W", "s"] {
                power_cell(ui, theme::small(head));
            }
        });
    egui::ScrollArea::vertical()
        .id_salt("power-table")
        .max_height(POWER_ROW * 6.0)
        .auto_shrink([false, true])
        .show_rows(ui, POWER_ROW, rows.len(), |ui, range| {
            egui::Grid::new("power-grid")
                .num_columns(3)
                .min_col_width(POWER_COLUMN)
                .min_row_height(POWER_ROW)
                .spacing([0.0, 0.0])
                .show(ui, |ui| {
                    for row in &rows[range] {
                        for cell in row {
                            power_cell(ui, theme::mono(cell.clone()));
                        }
                        ui.end_row();
                    }
                });
        });
    if let Some(total) = job_panel::meter_total(sim) {
        ui.label(theme::small(total));
    }
}

/// The job choice with its New button.
fn choice_row(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(JobIntent)) {
    let editable = sim.job_editable();
    ui.horizontal(|ui| {
        let width =
            ui.available_width() - theme::ICON_BUTTON - theme::SPACE_S - 2.0 * theme::SPACE_XS;
        let choice = ui
            .add_enabled_ui(editable.is_ok(), |ui| {
                egui::ComboBox::from_id_salt("job-choice")
                    .width(width)
                    .selected_text(egui::RichText::new(job_panel::title(sim)).strong())
                    .show_ui(ui, |ui| {
                        for (name, current) in job_panel::entries(sim) {
                            if super::widgets::option(ui, current, &name).clicked() && !current {
                                ask(JobIntent::Load(name));
                            }
                        }
                    });
            })
            .response;
        if let Err(reason) = editable {
            choice.on_disabled_hover_text(reason);
        }
        let new = icons::button(
            ui,
            Icon::New,
            "New job",
            Look::Plain,
            match (&editable, sim.configurable()) {
                (Err(reason), _) => Err(*reason),
                (Ok(()), false) => Err(crate::setup_panel::LIVE_ONLY),
                (Ok(()), true) => Ok(()),
            },
        );
        if new.clicked() {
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
        let focus = std::mem::take(&mut job.name_focus);
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(text)
                    .hint_text("name")
                    .desired_width(ui.available_width() - theme::SAVE_NAME_RESERVE),
            );
            // Only when the field opens: a field that takes the focus back every frame is a trap.
            if focus {
                response.request_focus();
            }
            if response.lost_focus() {
                if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                    ask(JobIntent::CancelSave);
                } else if ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    ask(JobIntent::SaveNamed(text.clone()));
                }
            }
            if ui.button("Cancel").clicked() {
                ask(JobIntent::CancelSave);
            }
        });
        if let Some(rule) = &job.name_error {
            ui.label(theme::coloured(format!("a job name is {rule}"), ERROR));
        }
    }
}

/// The Stock section's body: five fields and two read-only lines.
fn stock_section(
    ui: &mut egui::Ui,
    sim: &Sim,
    job: &mut JobUi,
    editable: Result<(), &'static str>,
    ask: &mut impl FnMut(JobIntent),
) {
    let Some(fields) = job_panel::stock_fields(sim) else {
        ui.label(theme::secondary(job_panel::NO_STOCK));
        return;
    };
    // Two fields per row where they pair (X and Y, Length and Width), the thickness alone.
    for row in fields.chunks(2) {
        ui.horizontal(|ui| {
            for (column, (field, label, shown)) in row.iter().enumerate() {
                let width = if column == 0 {
                    theme::LABEL_WIDTH
                } else {
                    theme::LABEL_WIDTH_RIGHT
                };
                let name = label_cell(ui, width, theme::secondary(*label), egui::Sense::drag());
                scrub(ui, &name, job, (*field, shown), editable, ask);
                field_ui(ui, sim, job, (*field, shown), editable, ask);
            }
        });
    }
    for (index, state) in job.fields.iter().enumerate() {
        if let Some(range) = &state.error {
            ui.label(theme::coloured(
                format!(
                    "{}: {range}",
                    job_panel::label(crate::job_edit::FIELDS[index])
                ),
                ERROR,
            ));
        }
    }
    if let Some(error) = &sim.job_error {
        ui.label(theme::coloured(error, ERROR));
    }
    ui.horizontal(|ui| {
        for line in [job_panel::top_line(sim), job_panel::cell_line(sim)]
            .into_iter()
            .flatten()
        {
            ui.label(theme::small(line));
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
    let response = number_input(
        ui,
        egui::Id::new(("job-field", field.key())),
        &mut text,
        editable.is_ok(),
        invalid,
    );
    if let Err(reason) = editable {
        response.on_disabled_hover_text(reason);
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
        } else if job.fields[index].text.is_some() {
            // Only text that was typed is an edit; leaving a field untouched sends nothing.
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

/// Dragging a field's name sideways changes its value: 1 mm per 4 px, Shift 10 mm, Alt 0.1 mm per 4 px (ux-notes). The
/// field shows the value while the drag goes on; releasing sends it like Enter does.
fn scrub(
    ui: &egui::Ui,
    name: &egui::Response,
    job: &mut JobUi,
    (field, shown): (StockField, &str),
    editable: Result<(), &'static str>,
    ask: &mut impl FnMut(JobIntent),
) {
    if editable.is_err() {
        return;
    }
    name.clone()
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    let index = index_of(field);
    let id = name.id.with("scrub");
    if name.drag_started() {
        let start = shown.trim().parse::<f64>().unwrap_or(0.0);
        ui.data_mut(|data| data.insert_temp(id, (start, 0.0_f64)));
    }
    if name.dragged() {
        let (step, pixels) = ui.input(|input| {
            let step = if input.modifiers.shift {
                10.0
            } else if input.modifiers.alt {
                0.1
            } else {
                1.0
            };
            (step, f64::from(input.pointer.delta().x))
        });
        let (start, moved) = ui.data_mut(|data| {
            let entry = data.get_temp_mut_or_insert_with(id, || (0.0_f64, 0.0_f64));
            entry.1 += pixels / 4.0 * step;
            *entry
        });
        job.fields[index].text = Some(crate::job_edit::format_mm(start + moved));
    }
    if name.drag_stopped()
        && let Some(text) = job.fields[index].text.clone()
    {
        ask(JobIntent::Typed(field, text));
    }
}
