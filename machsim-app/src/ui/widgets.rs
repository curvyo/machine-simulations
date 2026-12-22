//! The widgets the panels share: the strip of tabs, a collapsible section, a row of a list, a number field's frame.

use bevy_egui::egui;

use super::icons::{self, Icon};
use super::theme;
use crate::left_column::LeftTab;

/// The strip of tabs with a hairline under it; returns the tab that was clicked. `names` carries each tab's text.
pub(super) fn tabs(
    ui: &mut egui::Ui,
    names: &[(LeftTab, String)],
    current: LeftTab,
) -> Option<LeftTab> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (tab, name) in names {
            let galley = ui
                .painter()
                .layout_no_wrap(name.clone(), theme::font_body(), theme::TEXT);
            let size = egui::vec2(galley.size().x + theme::TAB_PADDING_X, theme::TAB_HEIGHT);
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
            let is_current = *tab == current;
            if response.hovered() && !is_current {
                ui.painter().rect_filled(
                    rect.shrink2(egui::vec2(0.0, theme::TAB_HOVER_INSET)),
                    egui::CornerRadius::same(theme::RADIUS),
                    theme::BG_HOVER,
                );
            }
            let colour = if is_current {
                theme::TEXT
            } else {
                theme::TEXT_SECONDARY
            };
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                name,
                theme::font_body(),
                colour,
            );
            if is_current {
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(rect.left(), rect.bottom() - 2.0),
                        rect.right_bottom(),
                    ),
                    0.0,
                    theme::ACCENT,
                );
            }
            if response.has_focus() {
                theme::focus_ring(ui.painter(), rect);
            }
            if response
                .on_hover_text(format!("{} ({})", tab.name(), tab.key()))
                .clicked()
            {
                clicked = Some(*tab);
            }
        }
    });
    let (line, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(line, 0.0, theme::LINE);
    clicked
}

/// A section: a hairline, a header with a chevron and the upper-case title (and `count` in brackets when there is one), and
/// the body while it is open. Whether it is open is remembered for the session. Returns what `body` returns.
pub(super) fn section<R>(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    default_open: bool,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    // The first section of a tab needs no line above it.
    if ui.min_rect().height() > 1.0 {
        theme::separator(ui);
    }
    let key = egui::Id::new(("section", id));
    let mut open = ui.data_mut(|data| *data.get_persisted_mut_or(key, default_open));
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), theme::ROW),
        egui::Sense::click(),
    );
    if response.hovered() {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(theme::RADIUS),
            theme::BG_HOVER,
        );
    }
    let chevron = egui::Rect::from_min_size(
        egui::pos2(
            rect.left() + theme::SPACE_XS,
            rect.center().y - theme::ICON / 2.0,
        ),
        egui::Vec2::splat(theme::ICON),
    );
    icons::paint(
        ui.painter(),
        chevron,
        if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        },
        theme::TEXT_SECONDARY,
    );
    let galley = ui.painter().layout_no_wrap(
        title.to_uppercase(),
        theme::font_small(),
        theme::TEXT_SECONDARY,
    );
    ui.painter().galley(
        egui::pos2(
            chevron.right() + theme::SPACE_S,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        theme::TEXT_SECONDARY,
    );
    if response.has_focus() {
        theme::focus_ring(ui.painter(), rect);
    }
    if response.clicked() {
        open = !open;
        ui.data_mut(|data| data.insert_persisted(key, open));
        ui.data_mut(|data| data.insert_temp(egui::Id::new(COLLAPSED), true));
    }
    open.then(|| body(ui))
}

const COLLAPSED: &str = "section-toggled";

/// Whether a section header was clicked in this frame (its fields are gone or new, and a typed text cannot report it).
pub(super) fn section_toggled(ui: &egui::Ui) -> bool {
    ui.data_mut(|data| data.remove_temp::<bool>(egui::Id::new(COLLAPSED)))
        .unwrap_or(false)
}

/// A row of a drop-down list: the text, highlighted when it is the current entry.
pub(super) fn option(ui: &mut egui::Ui, current: bool, text: &str) -> egui::Response {
    // The current entry is white on the selection fill: `strong` alone would take the plain text colour.
    let rich = if current {
        theme::coloured(text, theme::TEXT_ON_ACCENT).strong()
    } else {
        egui::RichText::new(text)
    };
    ui.add(egui::Button::selectable(current, rich))
}

/// A number field in a frame that keeps its width when it turns red, with the unit `mm` at its right end. Returns the
/// text edit's response.
pub(super) fn number_input(
    ui: &mut egui::Ui,
    id: egui::Id,
    text: &mut String,
    enabled: bool,
    invalid: bool,
) -> egui::Response {
    field_input(
        ui,
        id,
        text,
        (enabled, invalid),
        (Some("mm"), theme::FIELD_WIDTH),
    )
}

/// A field in a frame that keeps its width when it turns red, with `unit` at its right end (none: a text field). Returns the
/// text edit's response.
pub(super) fn field_input(
    ui: &mut egui::Ui,
    id: egui::Id,
    text: &mut String,
    (enabled, invalid): (bool, bool),
    (unit, width): (Option<&str>, f32),
) -> egui::Response {
    let right = if unit.is_some() {
        theme::UNIT_ROOM
    } else {
        theme::MARGIN_XS
    };
    let stroke = egui::Stroke::new(1.5, if invalid { theme::ERROR } else { theme::NONE });
    let response = egui::Frame::NONE
        .stroke(stroke)
        .corner_radius(egui::CornerRadius::same(theme::RADIUS))
        .show(ui, |ui| {
            ui.add_enabled(
                enabled,
                egui::TextEdit::singleline(text)
                    .min_size(egui::vec2(width, theme::FIELD_HEIGHT))
                    .id(id)
                    .desired_width(width)
                    .horizontal_align(if unit.is_some() {
                        egui::Align::Max
                    } else {
                        egui::Align::Min
                    })
                    .margin(egui::Margin {
                        left: theme::MARGIN_XS,
                        right,
                        top: theme::MARGIN_XXS,
                        bottom: theme::MARGIN_XXS,
                    }),
            )
        })
        .inner;
    if let Some(unit) = unit {
        ui.painter().text(
            response.rect.right_center() - egui::vec2(theme::UNIT_INSET, 0.0),
            egui::Align2::RIGHT_CENTER,
            unit,
            theme::font_small(),
            if enabled {
                theme::TEXT_SECONDARY
            } else {
                theme::TEXT_DISABLED
            },
        );
    }
    if response.has_focus() && !invalid {
        theme::focus_ring(ui.painter(), response.rect);
    }
    response
}

/// A label in a cell `width` wide and one row high, left-aligned and centred vertically; a text that does not fit is cut with
/// an ellipsis (the headless test finds those). Returns the label's response, which carries `sense` for a scrubbable name.
pub(super) fn label_cell(
    ui: &mut egui::Ui,
    width: f32,
    text: egui::RichText,
    sense: egui::Sense,
) -> egui::Response {
    ui.allocate_ui_with_layout(
        egui::vec2(width, theme::ROW),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            // The cell keeps its width however short the text is.
            ui.set_min_size(egui::vec2(width, theme::ROW));
            ui.add(egui::Label::new(text).truncate().sense(sense))
        },
    )
    .inner
}
