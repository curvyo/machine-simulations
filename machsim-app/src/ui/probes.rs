//! The Work zero and Probes sections of the Job panel: the anchor picker and the plate and setter fields (spec hzak
//! criteria 28 and 30).

use bevy_egui::egui;
use machsim_core::job::Anchor;

use super::theme::{self, ACCENT, ERROR};
use super::widgets::{label_cell, number_input, section};
use crate::job_edit::{JobIntent, JobUi, PAD_FIELDS, PadField, Typed, commit_pad_text, format_mm};
use crate::model::Sim;

/// Side of the picker's square, and the dot of a point.
const PICKER: egui::Vec2 = egui::vec2(72.0, 48.0);
const DOT: f32 = 5.0;

/// The five points of the picker, as fractions of the square (left to right, front at the bottom).
const POINTS: [(Anchor, f32, f32); 5] = [
    (Anchor::BackLeft, 0.0, 0.0),
    (Anchor::BackRight, 1.0, 0.0),
    (Anchor::Centre, 0.5, 0.5),
    (Anchor::FrontLeft, 0.0, 1.0),
    (Anchor::FrontRight, 1.0, 1.0),
];

/// The Work zero section: a square that stands for the block with a point at each corner and the middle, and the
/// machine origin as a choice of its own; the current anchor is filled.
pub(super) fn work_zero(
    ui: &mut egui::Ui,
    sim: &Sim,
    editable: Result<(), &'static str>,
    ask: &mut impl FnMut(JobIntent),
) {
    if sim.job.values.stock.is_none() {
        return;
    }
    section(ui, "work-zero", "Work zero", true, |ui| {
        anchor_picker(ui, sim, editable, ask);
    });
}

/// The picker's square with its five points, and the machine button.
fn anchor_picker(
    ui: &mut egui::Ui,
    sim: &Sim,
    editable: Result<(), &'static str>,
    ask: &mut impl FnMut(JobIntent),
) {
    let current = sim.job.values.anchor;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(
            PICKER + egui::vec2(DOT * 2.0, DOT * 2.0),
            egui::Sense::hover(),
        );
        let square = rect.shrink(DOT);
        ui.painter().rect_stroke(
            square,
            2.0,
            egui::Stroke::new(1.0, theme::TEXT_SECONDARY),
            egui::StrokeKind::Inside,
        );
        for (anchor, fx, fy) in POINTS {
            let at = square.min + egui::vec2(square.width() * fx, square.height() * fy);
            let hit = egui::Rect::from_center_size(at, egui::Vec2::splat(theme::ROW));
            let sense = if editable.is_ok() {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            };
            let response = ui.interact(hit, ui.id().with(("anchor", anchor.name())), sense);
            // A disabled picker is greyed and its tooltip says why, like the `machine` button beside it.
            let response = match editable {
                Ok(()) => response.on_hover_text(anchor.name()),
                Err(reason) => response.on_hover_text(reason),
            };
            let colour = if editable.is_ok() {
                ACCENT
            } else {
                theme::TEXT_DISABLED
            };
            let filled = anchor == current;
            ui.painter().circle(
                at,
                DOT,
                if filled { colour } else { theme::BG_PANEL },
                egui::Stroke::new(1.5, colour),
            );
            if response.has_focus() {
                theme::focus_ring(
                    ui.painter(),
                    egui::Rect::from_center_size(
                        at,
                        egui::Vec2::splat(DOT * 2.0 + theme::DOT_FOCUS_ROOM),
                    ),
                );
            }
            if editable.is_ok() && response.clicked() {
                ask(JobIntent::Anchor(anchor));
            }
        }
        ui.vertical(|ui| {
            let machine = ui.add_enabled(
                editable.is_ok(),
                egui::Button::new("machine").fill(if current == Anchor::Machine {
                    theme::BG_PRESSED
                } else {
                    theme::BG_RAISED
                }),
            );
            if let Err(reason) = editable {
                machine.clone().on_disabled_hover_text(reason);
            }
            if machine.clicked() && current != Anchor::Machine {
                ask(JobIntent::Anchor(Anchor::Machine));
            }
        });
    });
}

/// The Probes section: the plate's and the setter's centre, only for a machine that has them.
pub(super) fn probes(
    ui: &mut egui::Ui,
    sim: &Sim,
    job: &mut JobUi,
    editable: Result<(), &'static str>,
    ask: &mut impl FnMut(JobIntent),
) {
    let values = &sim.job.values;
    if values.plate.is_none() && values.setter.is_none() {
        return;
    }
    section(ui, "probes", "Probes", true, |ui| {
        probe_rows(ui, sim, job, editable, ask);
    });
}

/// The rows of the plate and the setter.
fn probe_rows(
    ui: &mut egui::Ui,
    sim: &Sim,
    job: &mut JobUi,
    editable: Result<(), &'static str>,
    ask: &mut impl FnMut(JobIntent),
) {
    let values = &sim.job.values;
    for (name, row) in [("Plate", &PAD_FIELDS[..2]), ("Setter", &PAD_FIELDS[2..])] {
        if row[0].get(values).is_none() {
            continue;
        }
        ui.horizontal(|ui| {
            label_cell(
                ui,
                theme::LABEL_WIDTH,
                theme::secondary(name),
                egui::Sense::hover(),
            );
            for field in row {
                label_cell(
                    ui,
                    theme::AXIS_LABEL,
                    theme::secondary(field.label()),
                    egui::Sense::hover(),
                );
                pad_field(ui, sim, job, *field, editable, ask);
            }
        });
    }
    for (index, state) in job.pad_fields.iter().enumerate() {
        if let Some(range) = &state.error {
            // The row's label as shown ("Plate", "Setter"), not the job file's table key.
            let name = if index < 2 { "Plate" } else { "Setter" };
            ui.label(theme::coloured(
                format!("{name} {}: {range}", PAD_FIELDS[index].label()),
                ERROR,
            ));
        }
    }
}

/// One number field of a pad: Enter or leaving it with a valid value sends it, Esc restores the value, a wrong text
/// keeps the field with an error border and its range below.
fn pad_field(
    ui: &mut egui::Ui,
    sim: &Sim,
    job: &mut JobUi,
    field: PadField,
    editable: Result<(), &'static str>,
    ask: &mut impl FnMut(JobIntent),
) {
    let index = crate::job_edit::pad_index_of(field);
    let shown = field
        .get(&job.current(sim))
        .map_or_else(String::new, format_mm);
    let invalid = job.pad_fields[index].error.is_some();
    let mut text = job.pad_fields[index].text.clone().unwrap_or(shown);
    let response = number_input(
        ui,
        egui::Id::new(("pad-field", field.key(), field.label())),
        &mut text,
        editable.is_ok(),
        invalid,
    );
    if let Err(reason) = editable {
        response.on_disabled_hover_text(reason);
        return;
    }
    if response.changed() {
        job.pad_fields[index].text = Some(text.clone());
    }
    if response.lost_focus() {
        let (escape, enter) = ui.input(|input| {
            (
                input.key_pressed(egui::Key::Escape),
                input.key_pressed(egui::Key::Enter),
            )
        });
        if escape {
            ask(JobIntent::RevertPad(field));
        } else if job.pad_fields[index].text.is_some() {
            let wrong = matches!(
                commit_pad_text(&job.current(sim), field, &text),
                Typed::Invalid(_)
            );
            ask(JobIntent::TypedPad(field, text.clone()));
            if wrong && enter {
                response.request_focus();
            }
        }
    }
}
