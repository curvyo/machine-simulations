//! The form of the selected tool and the list's Add, Copy and Remove (spec a9j7, UX notes "Tools tab").

use bevy_egui::egui;
use machsim_core::stream::ToolShape;

use super::icons::{self, Icon, Look};
use super::picker::{SILHOUETTE, silhouette};
use super::theme::{self, ACCENT, ERROR};
use super::widgets::{field_input, label_cell};
use crate::model::Sim;
use crate::tools_edit::{ToolsIntent, ToolsUi};
use crate::tools_fields::{self as fields, ToolField};

/// The label column of the form.
const LABEL: f32 = theme::FORM_LABEL;
/// The width of a short field.
const SHORT: f32 = theme::FIELD_WIDTH;
/// The narrowest the label of the Kind row gets ("Kind" and a little air).
const KIND_LABEL_MIN: f32 = 32.0;
/// Room right of a wide field for its margin.
const WIDE_RESERVE: f32 = theme::SPACE_XL;

/// The list's header: its title and the three buttons.
pub(super) fn list_header(
    ui: &mut egui::Ui,
    sim: &Sim,
    selected: Option<u32>,
    ask: &mut impl FnMut(ToolsIntent),
) {
    let editable = ToolsUi::editable(sim);
    let library = sim.library_values();
    let has_library = library.is_some();
    ui.horizontal(|ui| {
        ui.label(theme::small("TOOLS").color(theme::TEXT_SECONDARY));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let full = library.as_ref().and_then(fields::full);
            let last = library.as_ref().and_then(fields::last_tool);
            let gate = |reason: Option<&'static str>, needs_tool: bool| match (
                editable,
                reason,
                has_library,
                needs_tool && selected.is_none(),
            ) {
                (Err(why), ..) | (_, Some(why), ..) => Err(why),
                (_, _, false, _) => Err("start a library with New"),
                (.., true) => Err("select a tool first"),
                _ => Ok(()),
            };
            // Right to left: Remove, Copy, Add read left to right.
            if icons::button(
                ui,
                Icon::Remove,
                "Remove tool (Delete)",
                Look::Plain,
                gate(last, true),
            )
            .clicked()
            {
                ask(ToolsIntent::Remove);
            }
            if icons::button(
                ui,
                Icon::Copy,
                "Copy tool (Ctrl+D)",
                Look::Plain,
                gate(full, true),
            )
            .clicked()
            {
                ask(ToolsIntent::Copy);
            }
            if icons::button(
                ui,
                Icon::New,
                "Add tool (Insert)",
                Look::Plain,
                gate(full, false),
            )
            .clicked()
            {
                ask(ToolsIntent::Add);
            }
        });
    });
}

/// The library's title field.
pub(super) fn title_row(
    ui: &mut egui::Ui,
    sim: &Sim,
    tools: &mut ToolsUi,
    ask: &mut impl FnMut(ToolsIntent),
) {
    let Some(library) = tools.current(sim) else {
        return;
    };
    field_row(ui, sim, tools, ToolField::Title, &library.name, ask);
}

/// The form of the selected tool; nothing without a selection.
pub(super) fn form(
    ui: &mut egui::Ui,
    sim: &Sim,
    tools: &mut ToolsUi,
    ask: &mut impl FnMut(ToolsIntent),
) {
    let (Some(library), Some(number)) = (tools.current(sim), tools.selected) else {
        return;
    };
    let Some(tool) = library.tools.iter().find(|tool| tool.number.0 == number) else {
        return;
    };
    let kind = tool.kind;
    ui.add_space(theme::SPACE_S);
    ui.label(theme::small(format!("TOOL T{number}")).color(theme::TEXT_SECONDARY));
    for field in ToolField::FORM {
        let shown = fields::shown(&library, number, field);
        match field {
            ToolField::Angle if kind != ToolShape::V => {}
            ToolField::Diameter => {
                kind_row(ui, sim, kind, ask);
                field_row(ui, sim, tools, field, &shown, ask);
            }
            _ => field_row(ui, sim, tools, field, &shown, ask),
        }
    }
}

/// The label's width in the Kind row: the form's label column, less what the three buttons need when the column is narrow.
#[must_use]
pub(super) fn kind_label_width(available: f32) -> f32 {
    let buttons = 3.0 * (theme::KIND_BUTTON + theme::SPACE_XS);
    (available - buttons).clamp(KIND_LABEL_MIN, LABEL)
}

/// Kind: flat, ball, V with the silhouettes of the list.
fn kind_row(ui: &mut egui::Ui, sim: &Sim, current: ToolShape, ask: &mut impl FnMut(ToolsIntent)) {
    let editable = ToolsUi::editable(sim);
    ui.horizontal(|ui| {
        // Tighter spacing, so that the three buttons stay inside the narrowest column.
        ui.spacing_mut().item_spacing.x = theme::SPACE_XS;
        let label = kind_label_width(ui.available_width());
        label_cell(ui, label, theme::secondary("Kind"), egui::Sense::hover());
        for (shape, text) in [
            (ToolShape::Flat, "flat"),
            (ToolShape::Ball, "ball"),
            (ToolShape::V, "V"),
        ] {
            let sense = if editable.is_ok() {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            };
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(theme::KIND_BUTTON, theme::ROW), sense);
            let chosen = shape == current;
            let fill = if chosen {
                Some(theme::BG_PRESSED)
            } else if response.hovered() && editable.is_ok() {
                Some(theme::BG_HOVER)
            } else {
                None
            };
            if let Some(fill) = fill {
                ui.painter()
                    .rect_filled(rect, egui::CornerRadius::same(theme::RADIUS), fill);
            }
            let ink = match (chosen, editable.is_ok()) {
                (_, false) => theme::TEXT_DISABLED,
                (true, _) => theme::TEXT,
                _ => theme::TEXT_SECONDARY,
            };
            silhouette(
                ui.painter(),
                egui::pos2(
                    rect.left() + theme::SPACE_S,
                    rect.center().y - SILHOUETTE.y / 2.0,
                ),
                shape,
                ink,
            );
            ui.painter().text(
                egui::pos2(rect.left() + theme::ROW_TEXT_INDENT, rect.center().y),
                egui::Align2::LEFT_CENTER,
                text,
                theme::font_body(),
                ink,
            );
            if chosen {
                ui.painter().rect_stroke(
                    rect,
                    egui::CornerRadius::same(theme::RADIUS),
                    egui::Stroke::new(1.0, ACCENT),
                    egui::StrokeKind::Inside,
                );
            }
            if response.has_focus() {
                theme::focus_ring(ui.painter(), rect);
            }
            match editable {
                Ok(()) if response.clicked() && !chosen => ask(ToolsIntent::Kind(shape)),
                Err(reason) => {
                    response.on_hover_text(reason);
                }
                Ok(()) => {}
            }
        }
    });
}

/// One labelled field: Enter or leaving it with a valid value sends it, Esc restores it, a wrong text keeps the field with an
/// error border, and each keystroke tells the preview.
fn field_row(
    ui: &mut egui::Ui,
    sim: &Sim,
    tools: &mut ToolsUi,
    field: ToolField,
    shown: &str,
    ask: &mut impl FnMut(ToolsIntent),
) {
    let editable = ToolsUi::editable(sim);
    let index = field.index();
    let wide = matches!(field, ToolField::Title | ToolField::Name);
    let invalid = tools.fields[index].error.is_some();
    let mut text = tools.fields[index]
        .text
        .clone()
        .unwrap_or_else(|| shown.to_owned());
    ui.horizontal(|ui| {
        label_cell(
            ui,
            LABEL,
            theme::secondary(field.label()),
            egui::Sense::hover(),
        );
        let width = if wide {
            (ui.available_width() - WIDE_RESERVE).max(SHORT)
        } else {
            SHORT
        };
        let response = field_input(
            ui,
            egui::Id::new(("tool-field", index)),
            &mut text,
            (editable.is_ok(), invalid),
            (None, width),
        );
        if let Some(unit) = field.unit() {
            ui.label(theme::small(unit).color(theme::TEXT_SECONDARY));
        }
        if let Err(reason) = editable {
            response.on_disabled_hover_text(reason);
            return;
        }
        if response.changed() {
            tools.fields[index].text = Some(text.clone());
            ask(ToolsIntent::Draft(field, text.clone()));
        }
        if response.lost_focus() {
            let (escape, enter) = ui.input(|input| {
                (
                    input.key_pressed(egui::Key::Escape),
                    input.key_pressed(egui::Key::Enter),
                )
            });
            if escape {
                ask(ToolsIntent::Revert(field));
            } else if tools.fields[index].text.is_some() {
                let wrong = tools.fields[index].error.is_some();
                ask(ToolsIntent::Typed(field, text.clone()));
                if wrong && enter {
                    response.request_focus();
                }
            }
        }
    });
    // The limit under its field, in the column of the inputs.
    if let Some(error) = tools.fields[index].error.clone() {
        ui.horizontal(|ui| {
            label_cell(ui, LABEL, egui::RichText::new(""), egui::Sense::hover());
            ui.add(egui::Label::new(theme::small(error).color(ERROR)).wrap());
        });
    }
}

/// The text of an `Error tools` answer, under the form.
pub(super) fn errors(ui: &mut egui::Ui, sim: &Sim) {
    if let Some(error) = &sim.tools_error {
        ui.label(theme::coloured(error, ERROR));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kind_row_fits_every_column_width_the_user_can_drag_to() {
        let (min, max) = theme::LEFT_RANGE;
        // The content is the column less two margins of `SPACE_M`.
        let mut width = min - 2.0 * theme::SPACE_M;
        while width <= max {
            let label = kind_label_width(width);
            let row = label + 3.0 * (theme::KIND_BUTTON + theme::SPACE_XS);
            assert!(row <= width + 1e-3, "{width}: the row is {row} wide");
            width += 1.0;
        }
        assert!((kind_label_width(276.0) - LABEL).abs() < 1e-3);
    }
}
