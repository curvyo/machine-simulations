//! The switches of the machine, beside the travel box (spec anjs part A1, ux-notes "3D view: switch markers").
//!
//! A square of 8 x 8 points at constant screen size on the box edge its axis runs along, joined to it by a short tick: X
//! switches on the front top edge, Y switches on the left top edge, Z switches on the front left vertical edge, each at
//! the switch's own coordinate. Released: the secondary colour at the marker alpha; pressed: the OK colour, opaque. A
//! shut-off switch (spec anjs part A2) is a square outlined 1.5 points instead of filled, pressed in the error colour.

// Millimetres of a box fit an f32 far below the resolution a screen shows.
#![allow(clippy::cast_possible_truncation)]

use bevy::math::{Vec2, Vec3};
use bevy_egui::egui;
use machsim_core::switch::{Kind, Switch};

use super::theme;
use crate::camera::OrbitCamera;
use crate::homing_view::tooltip;
use crate::model::Sim;
use crate::stock_pick::View;

/// The side of the square, in points.
pub const SIDE: f32 = 8.0;
/// The length of the tick across the box edge, in points.
const TICK: f32 = 11.0;
/// The stroke of a tick and of a shut-off switch's outline, in points.
const STROKE: f32 = 1.5;

/// Where the marker of `switch` stands in machine coordinates (mm); `None` for an axis beyond Z or a missing travel.
#[must_use]
pub fn anchor(switch: &Switch, travel: &[(f64, f64)]) -> Option<Vec3> {
    let range = |index: usize| travel.get(index).copied();
    let (x, y, z) = (range(0)?, range(1)?, range(2)?);
    let at = switch.at.0 as f32;
    Some(match switch.axis.0 {
        0 => Vec3::new(at, y.0 as f32, z.1 as f32),
        1 => Vec3::new(x.0 as f32, at, z.1 as f32),
        2 => Vec3::new(x.0 as f32, y.0 as f32, at),
        _ => return None,
    })
}

/// The direction the tick leaves the edge in: X switches out of the front face, Y switches out of the left face, Z
/// switches upward. The three differ, because the home switches of a catalog machine all stand within a millimetre of
/// the front left top corner and would otherwise be drawn on one another.
fn outward(switch: &Switch) -> Vec3 {
    match switch.axis.0 {
        0 => Vec3::new(0.0, -1.0, 0.0),
        1 => Vec3::new(-1.0, 0.0, 0.0),
        _ => Vec3::new(0.0, 0.0, 1.0),
    }
}

/// Paints the markers into `free`, the part of the window the panels leave for the 3D view.
pub(super) fn paint(ctx: &egui::Context, sim: &Sim, camera: &OrbitCamera, free: egui::Rect) {
    let Some(info) = &sim.info else { return };
    if info.switches.is_empty() || free.width() < 1.0 || free.height() < 1.0 {
        return;
    }
    let view = View {
        camera: *camera,
        origin: Vec2::new(free.min.x, free.min.y),
        size: Vec2::new(free.width(), free.height()),
    };
    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("switch-markers"),
        ))
        .with_clip_rect(free);
    let mouse = ctx.pointer_hover_pos();
    // (square, pressed, the switch): released ones are painted first so that a pressed one is never covered.
    let mut markers: Vec<(egui::Pos2, egui::Rect, bool, &Switch)> = Vec::new();
    for switch in &info.switches {
        let Some(point) = anchor(switch, &info.travel) else {
            continue;
        };
        let Some(at) = view.project(point) else {
            continue;
        };
        let pressed = sim.homing.pressed.contains(&(switch.axis, switch.end));
        let centre = egui::pos2(at.x, at.y);
        // The tick: from the edge to the square's middle, along where the box's outside is on screen.
        let away =
            view.project(point + outward(switch) * 10.0)
                .map_or(egui::vec2(0.0, 1.0), |out| {
                    let d = egui::vec2(out.x - at.x, out.y - at.y);
                    if d.length() > 0.5 {
                        d.normalized()
                    } else {
                        egui::vec2(0.0, 1.0)
                    }
                });
        let square = centre + away * TICK;
        let rect = egui::Rect::from_center_size(square, egui::Vec2::splat(SIDE));
        markers.push((centre, rect, pressed, switch));
    }
    markers.sort_by_key(|(_, _, pressed, _)| *pressed);
    let mut hovered: Option<(f32, egui::Rect, String)> = None;
    for (centre, rect, pressed, switch) in &markers {
        let stop = switch.kind == Kind::Stop;
        let colour = match (*pressed, stop) {
            (true, false) => theme::OK,
            (true, true) => theme::ERROR,
            (false, _) => theme::TEXT_SECONDARY.gamma_multiply_u8(theme::MARKER_ALPHA),
        };
        painter.line_segment([*centre, rect.center()], egui::Stroke::new(STROKE, colour));
        if stop && !*pressed {
            // Outlined: the 1.5 point stroke stays inside the 8 point square.
            painter.rect_stroke(
                rect.shrink(STROKE / 2.0),
                0.0,
                egui::Stroke::new(STROKE, colour),
                egui::StrokeKind::Middle,
            );
        } else {
            painter.rect_filled(*rect, 0.0, colour);
        }
        if let Some(mouse) = mouse
            && rect.expand(2.0).contains(mouse)
        {
            // The nearest square under the pointer wins, not the one painted last.
            let distance = rect.center().distance(mouse);
            if hovered.as_ref().is_none_or(|(best, ..)| distance < *best) {
                hovered = Some((distance, *rect, tooltip(switch, info.switches_assumed)));
            }
        }
    }
    let hovered = hovered.map(|(_, rect, text)| (rect, text));
    if let Some((rect, text)) = hovered {
        let galley = painter.layout_no_wrap(text, theme::font_chip(), theme::TEXT);
        let size = galley.size() + theme::CHIP_PADDING;
        let mut plate =
            egui::Rect::from_min_size(egui::pos2(rect.min.x, rect.max.y + theme::SPACE_S), size);
        if plate.max.y > free.max.y {
            // No room below: above the square.
            plate = plate.translate(egui::vec2(0.0, rect.min.y - theme::SPACE_S - plate.max.y));
        }
        if plate.max.x > free.max.x {
            plate = plate.translate(egui::vec2(free.max.x - plate.max.x, 0.0));
        }
        if plate.min.x < free.min.x {
            plate = plate.translate(egui::vec2(free.min.x - plate.min.x, 0.0));
        }
        painter.rect_filled(
            plate,
            egui::CornerRadius::same(theme::RADIUS),
            theme::BG_RAISED,
        );
        painter.galley(plate.min + theme::CHIP_PADDING / 2.0, galley, theme::TEXT);
    }
}
