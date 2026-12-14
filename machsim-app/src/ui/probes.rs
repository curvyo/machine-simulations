//! The Work zero and Probes sections of the Job panel: the anchor picker and the plate and setter fields (spec hzak
//! criteria 28 and 30).

use bevy_egui::egui;
use machsim_core::job::Anchor;

use super::job::{FIELD_HEIGHT, FIELD_WIDTH, LABEL_WIDTH, LABEL_WIDTH_RIGHT, UNIT_ROOM};
use super::{ACCENT, ERROR};
use crate::job_edit::{JobIntent, JobUi, PAD_FIELDS, PadField, Typed, commit_pad_text, format_mm};
use crate::model::Sim;

/// Side of the picker's square, and the dot of a point.
const PICKER: egui::Vec2 = egui::vec2(64.0, 44.0);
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
    ui.separator();
    ui.label(egui::RichText::new("WORK ZERO").small().weak());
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
            egui::Stroke::new(1.0, ui.visuals().weak_text_color()),
            egui::StrokeKind::Inside,
        );
        for (anchor, fx, fy) in POINTS {
            let at = square.min + egui::vec2(square.width() * fx, square.height() * fy);
            let hit = egui::Rect::from_center_size(at, egui::Vec2::splat(DOT * 4.0));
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
                ui.visuals().weak_text_color()
            };
            let filled = anchor == current;
            ui.painter().circle(
                at,
                DOT,
                if filled {
                    colour
                } else {
                    ui.visuals().extreme_bg_color
                },
                egui::Stroke::new(1.5, colour),
            );
            if editable.is_ok() && response.clicked() {
                ask(JobIntent::Anchor(anchor));
            }
        }
        ui.vertical(|ui| {
            let machine = ui.add_enabled(
                editable.is_ok(),
                egui::Button::selectable(current == Anchor::Machine, "machine"),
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
    ui.separator();
    ui.label(egui::RichText::new("PROBES").small().weak());
    for (name, row) in [("Plate", &PAD_FIELDS[..2]), ("Setter", &PAD_FIELDS[2..])] {
        if row[0].get(values).is_none() {
            continue;
        }
        ui.horizontal(|ui| {
            ui.add_sized(
                [LABEL_WIDTH, FIELD_HEIGHT],
                egui::Label::new(name).truncate(),
            );
            for field in row {
                ui.add_sized(
                    [LABEL_WIDTH_RIGHT - 24.0, FIELD_HEIGHT],
                    egui::Label::new(field.label()),
                );
                pad_field(ui, sim, job, *field, editable, ask);
            }
        });
    }
    for (index, state) in job.pad_fields.iter().enumerate() {
        if let Some(range) = &state.error {
            // The row's label as shown ("Plate", "Setter"), not the job file's table key.
            let name = if index < 2 { "Plate" } else { "Setter" };
            ui.colored_label(
                ERROR,
                format!("{name} {}: {range}", PAD_FIELDS[index].label()),
            );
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
    let stroke = egui::Stroke::new(
        1.5,
        if invalid {
            ERROR
        } else {
            egui::Color32::TRANSPARENT
        },
    );
    let response = egui::Frame::NONE
        .stroke(stroke)
        .corner_radius(3.0)
        .show(ui, |ui| {
            ui.add_enabled(
                editable.is_ok(),
                egui::TextEdit::singleline(&mut text)
                    .min_size(egui::vec2(FIELD_WIDTH, FIELD_HEIGHT - 4.0))
                    .id(egui::Id::new(("pad-field", field.key(), field.label())))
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
