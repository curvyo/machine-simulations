//! The label at the travel box: its size, and how much of it lies below the table (spec mr92 part B, ux-notes "Label").

// Millimetres of a box fit an f32 far below the resolution a screen shows.
#![allow(clippy::cast_possible_truncation)]

use bevy::math::{Vec2, Vec3};
use bevy_egui::egui;

use super::theme;
use crate::camera::OrbitCamera;
use crate::model::Sim;
use crate::stock_pick::View;
use crate::travel_box::travel_label;

/// How far the plate stands above the box's corner on screen (px).
const LIFT: f32 = 8.0;

/// The label's text for the machine `sim` runs; `None` before a `Hello`.
#[must_use]
pub fn text(sim: &Sim) -> Option<String> {
    let info = sim.info.as_ref()?;
    let axis = |index: usize| info.travel.get(index).copied().unwrap_or((0.0, 0.0));
    let (x, y, z) = (axis(0), axis(1), axis(2));
    let min = Vec3::new(x.0 as f32, y.0 as f32, z.0 as f32);
    let max = Vec3::new(x.1 as f32, y.1 as f32, z.1 as f32);
    let top = info.table.top_z.map(|top| top.0 as f32);
    Some(travel_label(min, max, top, !info.phantom_z))
}

/// Where the plate goes: its corner stands `LIFT` above `anchor`, and it slides inside `free`, never under `chip` (the
/// status chip is an opaque card at the view's top left): beside it when the plate fits there, else below it.
/// When no spot is clear of it, the plate covers the least of it.
#[must_use]
pub fn plate_at(
    anchor: egui::Pos2,
    size: egui::Vec2,
    free: egui::Rect,
    chip: egui::Rect,
) -> egui::Rect {
    let wanted = egui::Rect::from_min_size(egui::pos2(anchor.x, anchor.y - LIFT - size.y), size);
    let max_x = (free.max.x - size.x).max(free.min.x);
    let max_y = (free.max.y - size.y).max(free.min.y);
    let inside = |x: f32, y: f32| {
        egui::Rect::from_min_size(
            egui::pos2(x.clamp(free.min.x, max_x), y.clamp(free.min.y, max_y)),
            size,
        )
    };
    // Touching edges do not overlap (`Rect::intersects` counts them).
    let overlaps = |a: egui::Rect, b: egui::Rect| {
        a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
    };
    let plate = inside(wanted.min.x, wanted.min.y);
    let avoid = chip.expand(theme::SPACE_S);
    if !overlaps(plate, avoid) {
        return plate;
    }
    let beside = inside(avoid.max.x, plate.min.y);
    if !overlaps(beside, avoid) {
        return beside;
    }
    let below = inside(plate.min.x, avoid.max.y);
    if !overlaps(below, avoid) {
        return below;
    }
    // The view is too short for a plate under the chip: the first free spot beside it, from the bottom up.
    let aside = inside(avoid.max.x, max_y);
    if !overlaps(aside, avoid) {
        return aside;
    }
    // Nothing is clear of the chip: the spot that covers the least of it.
    let area = |a: egui::Rect| {
        let w = (a.max.x.min(avoid.max.x) - a.min.x.max(avoid.min.x)).max(0.0);
        let h = (a.max.y.min(avoid.max.y) - a.min.y.max(avoid.min.y)).max(0.0);
        w * h
    };
    [inside(max_x, max_y), below, aside]
        .into_iter()
        .min_by(|a, b| area(*a).total_cmp(&area(*b)))
        .unwrap_or(below)
}

/// Paints the label into `free`, the part of the window the panels leave for the 3D view (points); returns its plate.
pub(super) fn paint(
    ctx: &egui::Context,
    sim: &Sim,
    camera: &OrbitCamera,
    free: egui::Rect,
) -> Option<egui::Rect> {
    if free.width() < 1.0 || free.height() < 1.0 {
        return None;
    }
    let (Some(text), Some(info)) = (text(sim), sim.info.as_ref()) else {
        return None;
    };
    let axis = |index: usize| info.travel.get(index).copied().unwrap_or((0.0, 0.0));
    // The box's top back-left corner.
    let corner = Vec3::new(axis(0).0 as f32, axis(1).1 as f32, axis(2).1 as f32);
    let view = View {
        camera: *camera,
        origin: Vec2::new(free.min.x, free.min.y),
        size: Vec2::new(free.width(), free.height()),
    };
    let at = view.project(corner)?;
    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("travel-label"),
        ))
        .with_clip_rect(free);
    let galley = painter.layout_no_wrap(text, theme::font_chip(), theme::TEXT_SECONDARY);
    let size = galley.size() + theme::CHIP_PADDING;
    let chip = ctx
        .memory(|memory| memory.area_rect(egui::Id::new("chip")))
        .unwrap_or(egui::Rect::NOTHING);
    let plate = plate_at(egui::pos2(at.x, at.y), size, free, chip);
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
    Some(plate)
}
