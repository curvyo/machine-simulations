//! The chip `"Preview T<n>"` over the previewed cutter (spec a9j7, UX notes "Preview in the 3D view"): 12 px, secondary text on a
//! raised card, anchored to the spindle at constant screen size. No tint: the active colour means the run's current tool.

// Millimetres of a box fit an f32 far below the resolution a screen shows.
#![allow(clippy::cast_possible_truncation)]

use bevy::math::Vec2;
use bevy_egui::egui;

use super::theme;
use crate::camera::OrbitCamera;
use crate::model::Sim;
use crate::stock_pick::View;
use crate::tool_preview::{ToolPreview, tip};

/// Paints the chip into `free`, the part of the window the panels leave for the 3D view.
pub(super) fn paint(
    ctx: &egui::Context,
    sim: &Sim,
    preview: &ToolPreview,
    camera: &OrbitCamera,
    free: egui::Rect,
) {
    let Some(tool) = &preview.0 else { return };
    if free.width() < 1.0 || free.height() < 1.0 {
        return;
    }
    let view = View {
        camera: *camera,
        origin: Vec2::new(free.min.x, free.min.y),
        size: Vec2::new(free.width(), free.height()),
    };
    // The chip stands at the spindle's gauge line, above the cutter, right of it.
    let Some(at) = view.project(tip(sim.position, tool) + bevy::math::Vec3::Z * 60.0) else {
        return;
    };
    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("preview-chip"),
        ))
        .with_clip_rect(free);
    let text = format!("Preview T{}", tool.number.0);
    let galley = painter.layout_no_wrap(text, theme::font_chip(), theme::TEXT_SECONDARY);
    let size = galley.size() + theme::CHIP_PADDING;
    let mut plate =
        egui::Rect::from_min_size(egui::pos2(at.x + theme::SPACE_M, at.y - size.y / 2.0), size);
    if plate.max.x > free.max.x {
        plate = plate.translate(egui::vec2(free.max.x - plate.max.x, 0.0));
    }
    if plate.min.y < free.min.y {
        plate = plate.translate(egui::vec2(0.0, free.min.y - plate.min.y));
    }
    painter.rect_filled(
        plate,
        egui::CornerRadius::same(theme::RADIUS),
        theme::BG_RAISED,
    );
    painter.galley(
        plate.min + theme::CHIP_PADDING / 2.0,
        galley,
        theme::TEXT_SECONDARY,
    );
}
