//! Line icons drawn with egui's painter, and the icon button with the states of the design system.

use bevy_egui::egui;

use super::theme::{self, Colour};

/// An icon of the bar and the panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// A triangle pointing right.
    Play,
    /// Two bars.
    Pause,
    /// An arrow in a circle.
    Replay,
    /// A bar and a triangle pointing left.
    Restart,
    /// A square.
    Stop,
    /// A minus.
    Slower,
    /// A plus.
    Faster,
    /// A path with a dot at its end.
    Trail,
    /// A block.
    Stock,
    /// Four corners.
    Frame,
    /// A cube.
    Iso,
    /// A panel with a column on its right.
    Readout,
    /// A plus: a new job.
    New,
    /// A chevron pointing right: a closed section.
    ChevronRight,
    /// A chevron pointing down: an open section.
    ChevronDown,
}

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

/// The points of the open circle of the replay icon, in unit coordinates.
fn replay_arc() -> Vec<(f32, f32)> {
    (0..=18)
        .map(|step| {
            #[allow(clippy::cast_precision_loss)]
            let angle = (40.0 + 16.0 * step as f32).to_radians();
            (0.5 + 0.36 * angle.cos(), 0.5 - 0.36 * angle.sin())
        })
        .collect()
}

/// Paints `icon` into `rect` (16 x 16 points) in `colour`.
pub fn paint(painter: &egui::Painter, rect: egui::Rect, icon: Icon, colour: Colour) {
    let at = |x: f32, y: f32| rect.min + egui::vec2(x * rect.width(), y * rect.height());
    let stroke = egui::Stroke::new(1.5, colour);
    let line = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    let fill = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::convex_polygon(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            colour,
            egui::Stroke::NONE,
        ));
    };
    match icon {
        Icon::Play => fill(&[(0.25, 0.1), (0.9, 0.5), (0.25, 0.9)]),
        Icon::Pause => {
            for x in [0.2, 0.6] {
                painter.rect_filled(
                    egui::Rect::from_min_max(at(x, 0.12), at(x + 0.2, 0.88)),
                    0.0,
                    colour,
                );
            }
        }
        Icon::Replay => {
            line(&replay_arc());
            fill(&[(0.9, 0.2), (0.9, 0.55), (0.58, 0.4)]);
        }
        Icon::Restart => {
            line(&[(0.2, 0.15), (0.2, 0.85)]);
            fill(&[(0.88, 0.15), (0.35, 0.5), (0.88, 0.85)]);
        }
        Icon::Stop => {
            painter.rect_filled(
                egui::Rect::from_min_max(at(0.2, 0.2), at(0.8, 0.8)),
                0.0,
                colour,
            );
        }
        Icon::Slower => line(&[(0.2, 0.5), (0.8, 0.5)]),
        Icon::Faster | Icon::New => {
            line(&[(0.2, 0.5), (0.8, 0.5)]);
            line(&[(0.5, 0.2), (0.5, 0.8)]);
        }
        Icon::Trail => {
            line(&[(0.1, 0.78), (0.35, 0.35), (0.55, 0.65), (0.8, 0.25)]);
            painter.circle_filled(at(0.86, 0.2), 2.0, colour);
        }
        Icon::Stock => {
            line(&[(0.1, 0.4), (0.7, 0.4), (0.7, 0.9), (0.1, 0.9), (0.1, 0.4)]);
            line(&[(0.1, 0.4), (0.3, 0.12), (0.9, 0.12), (0.7, 0.4)]);
            line(&[(0.9, 0.12), (0.9, 0.62), (0.7, 0.9)]);
        }
        Icon::Frame => {
            for (x, y, dx, dy) in [
                (0.1, 0.1, 1.0, 1.0),
                (0.9, 0.1, -1.0, 1.0),
                (0.1, 0.9, 1.0, -1.0),
                (0.9, 0.9, -1.0, -1.0),
            ] {
                line(&[(x + 0.3 * dx, y), (x, y), (x, y + 0.3 * dy)]);
            }
        }
        Icon::Iso => {
            line(&[
                (0.5, 0.06),
                (0.9, 0.28),
                (0.9, 0.72),
                (0.5, 0.94),
                (0.1, 0.72),
                (0.1, 0.28),
                (0.5, 0.06),
            ]);
            line(&[(0.1, 0.28), (0.5, 0.5), (0.9, 0.28)]);
            line(&[(0.5, 0.5), (0.5, 0.94)]);
        }
        Icon::Readout => {
            painter.rect_stroke(
                egui::Rect::from_min_max(at(0.1, 0.15), at(0.9, 0.85)),
                1.0,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.rect_filled(
                egui::Rect::from_min_max(at(0.6, 0.15), at(0.9, 0.85)),
                0.0,
                colour,
            );
        }
        Icon::ChevronRight => line(&[(0.35, 0.2), (0.7, 0.5), (0.35, 0.8)]),
        Icon::ChevronDown => line(&[(0.2, 0.35), (0.5, 0.7), (0.8, 0.35)]),
    }
}

/// The fill of a button of `look` in the state of `response`.
fn fill(look: Look, response: &egui::Response, enabled: bool) -> Option<Colour> {
    let pressed = response.is_pointer_button_down_on();
    match (look, enabled) {
        (Look::Primary, true) => Some(if pressed || response.hovered() {
            theme::ACCENT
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
        Err(reason) => response.on_hover_text(reason),
    }
}
