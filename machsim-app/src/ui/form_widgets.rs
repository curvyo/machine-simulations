//! The form widgets of the start screen: a radio row, a check box, an error border.

use bevy_egui::egui;

use super::start::{id, text_cell};
use super::theme;

/// The circle of a radio button, with its dot when it is the chosen one.
pub(super) fn radio_glyph(ui: &egui::Ui, centre: egui::Pos2, selected: bool, enabled: bool) {
    let (ring, dot) = if enabled {
        (theme::TEXT_SECONDARY, theme::ACCENT)
    } else {
        (theme::TEXT_DISABLED, theme::TEXT_DISABLED)
    };
    ui.painter()
        .circle_stroke(centre, theme::RADIO_RADIUS, egui::Stroke::new(1.3, ring));
    if selected {
        ui.painter().circle_filled(centre, theme::RADIO_DOT, dot);
    }
}

/// A radio row: the circle, the label, the state at the right in the small secondary text.
pub(super) fn radio_row(
    ui: &mut egui::Ui,
    label: &str,
    state: Option<&str>,
    selected: bool,
    enabled: bool,
    tooltip: Option<&str>,
) -> bool {
    // Not focusable: the list is one stop of the Tab order.
    let sense = if enabled {
        egui::Sense::CLICK
    } else {
        egui::Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::ROW), sense);
    if response.hovered() && enabled {
        ui.painter().rect_filled(rect, 0.0, theme::BG_HOVER);
    }
    let colour = if enabled {
        theme::TEXT
    } else {
        theme::TEXT_DISABLED
    };
    let centre = rect.left_center() + egui::vec2(theme::RADIO_INSET, 0.0);
    radio_glyph(ui, centre, selected, enabled);
    let state_width = state.map_or(0.0, |_| theme::RADIO_STATE);
    let text = egui::Rect::from_min_max(
        egui::pos2(centre.x + theme::RADIO_LABEL, rect.min.y),
        egui::pos2(rect.max.x - state_width - theme::SPACE_XS, rect.max.y),
    );
    text_cell(ui, text, egui::RichText::new(label).color(colour), false);
    if let Some(state) = state {
        let cell =
            egui::Rect::from_min_max(egui::pos2(rect.max.x - state_width, rect.min.y), rect.max);
        text_cell(
            ui,
            cell,
            theme::small(state).color(if enabled {
                theme::TEXT_SECONDARY
            } else {
                theme::TEXT_DISABLED
            }),
            true,
        );
    }
    let clicked = response.clicked();
    if let Some(tip) = tooltip {
        response.on_hover_text(tip);
    }
    clicked
}

/// A box with its label, a stop of the Tab order named `name`; true when it changed.
pub(super) fn check(ui: &mut egui::Ui, name: &str, label: &str, value: &mut bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), theme::ROW),
        egui::Sense::empty(),
    );
    let response = ui.interact(rect, id(name), egui::Sense::click());
    let boxed = egui::Rect::from_center_size(
        rect.left_center() + egui::vec2(theme::SPACE_S, 0.0),
        egui::Vec2::splat(theme::CHECK_BOX),
    );
    ui.painter().rect_stroke(
        boxed,
        egui::CornerRadius::same(2),
        egui::Stroke::new(1.3, theme::TEXT_SECONDARY),
        egui::StrokeKind::Inside,
    );
    if *value {
        ui.painter().rect_filled(
            boxed.shrink(theme::CHECK_INSET),
            egui::CornerRadius::same(1),
            theme::ACCENT,
        );
    }
    let text = egui::Rect::from_min_max(
        egui::pos2(boxed.max.x + theme::SPACE_S, rect.min.y),
        rect.max,
    );
    text_cell(ui, text, egui::RichText::new(label), false);
    if response.has_focus() {
        theme::focus_ring(ui.painter(), rect);
    }
    if response.clicked() {
        *value = !*value;
        return true;
    }
    false
}

pub(super) fn error_border(ui: &egui::Ui, rect: egui::Rect) {
    ui.painter().rect_stroke(
        rect.expand(1.0),
        egui::CornerRadius::same(theme::RADIUS),
        egui::Stroke::new(1.5, theme::ERROR),
        egui::StrokeKind::Outside,
    );
}
