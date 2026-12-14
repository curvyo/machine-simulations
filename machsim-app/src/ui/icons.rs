//! The icon button and the states of the design system it takes (the shapes are in `icon_shapes`).

use bevy_egui::egui;

use super::theme::{self, Colour};

pub use super::icon_shapes::{Icon, paint};

/// How a button looks at rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// No fill; the icon in the text colour.
    Plain,
    /// A toggle: pressed background and text colour when on, secondary colour when off.
    Toggle(bool),
    /// The primary action: accent fill.
    Primary,
}

/// The fill of a button of `look` in the state of `response`.
fn fill(look: Look, response: &egui::Response, enabled: bool) -> Option<Colour> {
    let pressed = response.is_pointer_button_down_on();
    match (look, enabled) {
        (Look::Primary, true) => Some(if pressed || response.hovered() {
            theme::ACCENT_FILL_ACTIVE
        } else {
            theme::ACCENT_FILL
        }),
        (Look::Primary, false) => Some(theme::BG_RAISED),
        (_, true) if pressed => Some(theme::BG_PRESSED),
        (Look::Toggle(true), true) => Some(theme::BG_PRESSED),
        (_, true) if response.hovered() => Some(theme::BG_HOVER),
        _ => None,
    }
}

/// The colour of the icon of a button of `look`.
fn ink(look: Look, enabled: bool) -> Colour {
    match (look, enabled) {
        (_, false) => theme::TEXT_DISABLED,
        (Look::Primary, true) => theme::TEXT_ON_ACCENT,
        (Look::Toggle(false), true) => theme::TEXT_SECONDARY,
        _ => theme::TEXT,
    }
}

/// An icon button of `look`, with `tooltip` (name and key); disabled with `reason` as its tooltip when `enabled` is an error.
pub fn button(
    ui: &mut egui::Ui,
    icon: Icon,
    tooltip: &str,
    look: Look,
    enabled: Result<(), &str>,
) -> egui::Response {
    labelled(ui, icon, None, tooltip, look, enabled)
}

/// An icon button with a label right of the icon (the primary Start and Continue).
pub fn labelled(
    ui: &mut egui::Ui,
    icon: Icon,
    label: Option<&str>,
    tooltip: &str,
    look: Look,
    enabled: Result<(), &str>,
) -> egui::Response {
    let on = enabled.is_ok();
    let font = theme::font_body();
    let text = label.map(|label| {
        let colour = ink(look, on);
        ui.painter().layout_no_wrap(label.to_owned(), font, colour)
    });
    let width = theme::ICON_BUTTON + text.as_ref().map_or(0.0, |t| t.size().x + theme::SPACE_S);
    let sense = if on {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, theme::ICON_BUTTON), sense);
    if ui.is_rect_visible(rect) {
        if let Some(colour) = fill(look, &response, on) {
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(theme::RADIUS), colour);
        }
        let box_ = egui::Rect::from_min_size(
            egui::pos2(
                rect.left() + (theme::ICON_BUTTON - theme::ICON) / 2.0,
                rect.center().y - theme::ICON / 2.0,
            ),
            egui::Vec2::splat(theme::ICON),
        );
        paint(ui.painter(), box_, icon, ink(look, on));
        if let Some(text) = text {
            ui.painter().galley(
                egui::pos2(
                    rect.left() + theme::ICON_BUTTON,
                    rect.center().y - text.size().y / 2.0,
                ),
                text,
                ink(look, on),
            );
        }
        if response.has_focus() {
            theme::focus_ring(ui.painter(), rect);
        }
    }
    match enabled {
        Ok(()) => response.on_hover_text(tooltip),
        // A disabled icon still says what it is, then why it cannot be used.
        Err(reason) => response.on_hover_ui(|ui| {
            ui.label(tooltip);
            ui.label(theme::secondary(reason));
        }),
    }
}
