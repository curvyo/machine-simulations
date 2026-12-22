//! The tool library of the Tools tab: one row per tool, and the magazine's slots (spec hzak part D, criterion 43). A click on
//! a row selects the tool for the form (spec a9j7).

use bevy_egui::egui;

use super::{picker, theme};
use crate::model::Sim;
use crate::setup_panel::{self, ToolRow};
use crate::tools_edit::ToolsIntent;

/// Left edge of the number, right of the silhouette.
const NUMBER_AT: f32 = 24.0;
/// Left edge of the size.
const SIZE_AT: f32 = 62.0;

/// One row per tool: its silhouette, number, size and name; the current tool has an accent bar and the active colour, the
/// selected one an accent outline. The hover card of a row shows what the row leaves out: the gauge length, the flutes and the
/// cutting length.
pub(super) fn show(
    ui: &mut egui::Ui,
    sim: &Sim,
    selected: Option<u32>,
    ask: &mut impl FnMut(ToolsIntent),
) {
    let rows = setup_panel::tool_rows(sim);
    if rows.is_empty() {
        ui.label(theme::secondary("Any number: flat 6 mm"));
        return;
    }
    let shapes = crate::tool_pick::choices(sim);
    ui.spacing_mut().item_spacing.y = 0.0;
    // The names start in one column, right of the widest size text.
    let widest = rows
        .iter()
        .map(|row| {
            ui.painter()
                .layout_no_wrap(row.kind_and_size.clone(), theme::font_body(), theme::TEXT)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    let name_at = SIZE_AT + widest + theme::SPACE_M;
    for row in &rows {
        let number = row.number.trim_start_matches('T').parse::<u32>().ok();
        let shape = shapes
            .iter()
            .find(|choice| Some(choice.number) == number)
            .map(|choice| choice.shape);
        let clicked = line(
            ui,
            row,
            (shape, name_at),
            number.is_some() && number == selected,
        );
        if let (true, Some(number)) = (clicked, number) {
            ask(ToolsIntent::Select(number));
        }
    }
}

/// One row; true when it was clicked.
fn line(
    ui: &mut egui::Ui,
    row: &ToolRow,
    (shape, name_at): (Option<machsim_core::stream::ToolShape>, f32),
    selected: bool,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), theme::ROW),
        egui::Sense::click(),
    );
    let colour = if row.current {
        theme::ACTIVE
    } else {
        theme::TEXT
    };
    if response.hovered() {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(theme::RADIUS),
            theme::BG_HOVER,
        );
    }
    if selected {
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(theme::RADIUS),
            egui::Stroke::new(1.5, theme::ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    if row.current {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, egui::vec2(theme::MARKER_BAR, rect.height())),
            0.0,
            theme::ACTIVE,
        );
    }
    if let Some(shape) = shape {
        picker::silhouette(
            ui.painter(),
            egui::pos2(rect.left() + theme::SPACE_S, rect.center().y - 8.0),
            shape,
            colour,
        );
    }
    let font = theme::font_body();
    let at = |x: f32| egui::pos2(rect.left() + x, rect.center().y);
    ui.painter().text(
        at(NUMBER_AT),
        egui::Align2::LEFT_CENTER,
        &row.number,
        font.clone(),
        colour,
    );
    ui.painter().text(
        at(SIZE_AT),
        egui::Align2::LEFT_CENTER,
        &row.kind_and_size,
        font.clone(),
        colour,
    );
    // A name that does not fit is cut with an ellipsis; the hover card has it whole.
    let mut name = egui::text::LayoutJob::simple_singleline(
        row.name.clone(),
        theme::font_body(),
        theme::TEXT_SECONDARY,
    );
    name.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - name_at).max(0.0));
    let name = ui.painter().layout_job(name);
    ui.painter().galley(
        egui::pos2(rect.left() + name_at, rect.center().y - name.size().y / 2.0),
        name,
        theme::TEXT_SECONDARY,
    );
    if response.has_focus() {
        theme::focus_ring(ui.painter(), rect);
    }
    let clicked = response.clicked();
    response.on_hover_ui(|ui| {
        ui.label(format!("{}  {}", row.number, row.name));
        ui.label(theme::secondary(format!("gauge {}", row.gauge)));
        ui.label(theme::secondary(format!("flutes {}", row.flutes)));
        ui.label(theme::secondary(format!("cutting length {}", row.length)));
    });
    clicked
}

/// The magazine's slots; nothing for a manual changer.
pub(super) fn magazine(ui: &mut egui::Ui, sim: &Sim) {
    for (text, active) in setup_panel::magazine_rows(sim) {
        ui.label(theme::coloured(
            text,
            if active { theme::ACTIVE } else { theme::TEXT },
        ));
    }
}
