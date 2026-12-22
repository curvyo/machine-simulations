//! The shapes of the line icons, drawn with egui's painter on a 16 x 16 point box.

use bevy_egui::egui;

use super::theme::Colour;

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
    /// Two sheets: copy to the clipboard.
    Copy,
    /// A triangle with an exclamation mark: a warning.
    Warning,
    /// A circle with a cross: an error.
    Error,
    /// A cross: remove.
    Remove,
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

/// A painter, a box and an ink: the shapes are given in unit coordinates of the box.
struct Pen<'a> {
    painter: &'a egui::Painter,
    rect: egui::Rect,
    colour: Colour,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> egui::Pos2 {
        self.rect.min + egui::vec2(x * self.rect.width(), y * self.rect.height())
    }

    fn line(&self, points: &[(f32, f32)]) {
        self.painter.add(egui::Shape::line(
            points.iter().map(|&(x, y)| self.at(x, y)).collect(),
            egui::Stroke::new(1.5, self.colour),
        ));
    }

    fn fill(&self, points: &[(f32, f32)]) {
        self.painter.add(egui::Shape::convex_polygon(
            points.iter().map(|&(x, y)| self.at(x, y)).collect(),
            self.colour,
            egui::Stroke::NONE,
        ));
    }

    fn block(&self, (x0, y0): (f32, f32), (x1, y1): (f32, f32)) {
        self.painter.rect_filled(
            egui::Rect::from_min_max(self.at(x0, y0), self.at(x1, y1)),
            0.0,
            self.colour,
        );
    }
}

/// Paints `icon` into `rect` (16 x 16 points) in `colour`.
pub fn paint(painter: &egui::Painter, rect: egui::Rect, icon: Icon, colour: Colour) {
    let pen = Pen {
        painter,
        rect,
        colour,
    };
    match icon {
        Icon::Play | Icon::Pause | Icon::Replay | Icon::Restart | Icon::Stop => {
            transport(&pen, icon);
        }
        Icon::Slower | Icon::Faster | Icon::New | Icon::ChevronRight | Icon::ChevronDown => {
            marks(&pen, icon);
        }
        Icon::Trail | Icon::Stock | Icon::Frame | Icon::Iso | Icon::Readout => view(&pen, icon),
        Icon::Copy => {
            pen.line(&[(0.1, 0.7), (0.1, 0.1), (0.6, 0.1)]);
            pen.painter.rect_stroke(
                egui::Rect::from_min_max(pen.at(0.3, 0.3), pen.at(0.9, 0.9)),
                1.0,
                egui::Stroke::new(1.5, pen.colour),
                egui::StrokeKind::Inside,
            );
        }
        Icon::Remove => {
            pen.line(&[(0.25, 0.25), (0.75, 0.75)]);
            pen.line(&[(0.75, 0.25), (0.25, 0.75)]);
        }
        Icon::Error => {
            pen.painter.circle_stroke(
                pen.at(0.5, 0.5),
                pen.rect.width() * 0.42,
                egui::Stroke::new(1.5, pen.colour),
            );
            pen.line(&[(0.34, 0.34), (0.66, 0.66)]);
            pen.line(&[(0.66, 0.34), (0.34, 0.66)]);
        }
        Icon::Warning => {
            pen.line(&[(0.5, 0.1), (0.95, 0.88), (0.05, 0.88), (0.5, 0.1)]);
            pen.line(&[(0.5, 0.38), (0.5, 0.62)]);
            pen.painter
                .circle_filled(pen.at(0.5, 0.76), 1.0, pen.colour);
        }
    }
}

/// Play, pause, replay, restart and stop.
fn transport(pen: &Pen, icon: Icon) {
    match icon {
        Icon::Play => pen.fill(&[(0.25, 0.1), (0.9, 0.5), (0.25, 0.9)]),
        Icon::Pause => {
            for x in [0.2, 0.6] {
                pen.block((x, 0.12), (x + 0.2, 0.88));
            }
        }
        Icon::Replay => {
            pen.line(&replay_arc());
            pen.fill(&[(0.9, 0.2), (0.9, 0.55), (0.58, 0.4)]);
        }
        Icon::Restart => {
            pen.line(&[(0.2, 0.15), (0.2, 0.85)]);
            pen.fill(&[(0.88, 0.15), (0.35, 0.5), (0.88, 0.85)]);
        }
        _ => pen.block((0.2, 0.2), (0.8, 0.8)),
    }
}

/// Minus, plus and the chevrons.
fn marks(pen: &Pen, icon: Icon) {
    match icon {
        Icon::Slower => pen.line(&[(0.2, 0.5), (0.8, 0.5)]),
        Icon::Faster | Icon::New => {
            pen.line(&[(0.2, 0.5), (0.8, 0.5)]);
            pen.line(&[(0.5, 0.2), (0.5, 0.8)]);
        }
        Icon::ChevronRight => pen.line(&[(0.35, 0.2), (0.7, 0.5), (0.35, 0.8)]),
        _ => pen.line(&[(0.2, 0.35), (0.5, 0.7), (0.8, 0.35)]),
    }
}

/// The icons of the view: trail, stock, frame, isometric view and readout.
fn view(pen: &Pen, icon: Icon) {
    match icon {
        Icon::Trail => {
            pen.line(&[(0.1, 0.78), (0.35, 0.35), (0.55, 0.65), (0.8, 0.25)]);
            pen.painter
                .circle_filled(pen.at(0.86, 0.2), 2.0, pen.colour);
        }
        Icon::Stock => {
            pen.line(&[(0.1, 0.4), (0.7, 0.4), (0.7, 0.9), (0.1, 0.9), (0.1, 0.4)]);
            pen.line(&[(0.1, 0.4), (0.3, 0.12), (0.9, 0.12), (0.7, 0.4)]);
            pen.line(&[(0.9, 0.12), (0.9, 0.62), (0.7, 0.9)]);
        }
        Icon::Frame => {
            for (x, y, dx, dy) in [
                (0.1, 0.1, 1.0, 1.0),
                (0.9, 0.1, -1.0, 1.0),
                (0.1, 0.9, 1.0, -1.0),
                (0.9, 0.9, -1.0, -1.0),
            ] {
                pen.line(&[(x + 0.3 * dx, y), (x, y), (x, y + 0.3 * dy)]);
            }
        }
        Icon::Iso => {
            pen.line(&[
                (0.5, 0.06),
                (0.9, 0.28),
                (0.9, 0.72),
                (0.5, 0.94),
                (0.1, 0.72),
                (0.1, 0.28),
                (0.5, 0.06),
            ]);
            pen.line(&[(0.1, 0.28), (0.5, 0.5), (0.9, 0.28)]);
            pen.line(&[(0.5, 0.5), (0.5, 0.94)]);
        }
        _ => {
            pen.painter.rect_stroke(
                egui::Rect::from_min_max(pen.at(0.1, 0.15), pen.at(0.9, 0.85)),
                1.0,
                egui::Stroke::new(1.5, pen.colour),
                egui::StrokeKind::Inside,
            );
            pen.block((0.6, 0.15), (0.9, 0.85));
        }
    }
}
