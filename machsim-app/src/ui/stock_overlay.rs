//! Draws the selection of the stock block over the 3D view: outline, handles, the ghost of a drag, snap guides and the
//! dimension label. Everything is positioned by `stock_pick::View`, so what is drawn is what a press hits.

// Millimetres of a stock fit an f32 far below the resolution a screen shows.
#![allow(clippy::cast_possible_truncation)]

use bevy::math::{Vec2, Vec3};
use bevy_egui::egui;

use super::ACCENT;
use crate::camera::OrbitCamera;
use crate::job_panel::dimension_label;
use crate::model::Sim;
use crate::stock_edit::StockEdit;
use crate::stock_pick::{HANDLE_PX, HANDLES, Handle, Hit, View, handle_point, hit_test};
use machsim_core::job::StockValues;

/// Opacity of the ghost's fill.
const GHOST_ALPHA: u8 = 102;
/// Corners of the block's top in drawing order.
fn corners(stock: &StockValues) -> [(f32, f32); 4] {
    let (x0, y0) = (stock.x.0 as f32, stock.y.0 as f32);
    let (x1, y1) = (x0 + stock.length.0 as f32, y0 + stock.width.0 as f32);
    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

pub(super) fn point(pos: Vec2) -> egui::Pos2 {
    egui::pos2(pos.x, pos.y)
}

/// Paints the overlay into `free`, the part of the window the panels leave for the 3D view (points).
pub(super) fn paint(
    ctx: &egui::Context,
    sim: &Sim,
    edit: &StockEdit,
    camera: &OrbitCamera,
    free: egui::Rect,
) {
    let Some(stock) = sim.job.values.stock else {
        return;
    };
    if free.width() < 1.0 || free.height() < 1.0 || !(edit.selected || edit.ghost.is_some()) {
        return;
    }
    let view = View {
        camera: *camera,
        origin: Vec2::new(free.min.x, free.min.y),
        size: Vec2::new(free.width(), free.height()),
    };
    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("stock-edit"),
        ))
        .with_clip_rect(free);
    let top = stock.top_z.0 as f32;
    let outline = |stock: &StockValues| -> Option<Vec<egui::Pos2>> {
        corners(stock)
            .into_iter()
            .map(|(x, y)| view.project(Vec3::new(x, y, top)).map(point))
            .collect()
    };
    for guide in &edit.guides {
        guide_line(&painter, &view, sim, guide, top);
    }
    if let Some(ghost) = &edit.ghost
        && let Some(points) = outline(ghost)
    {
        let fill = egui::Color32::from_rgba_unmultiplied(0x4C, 0x8D, 0xFF, GHOST_ALPHA);
        painter.add(egui::Shape::convex_polygon(
            points.clone(),
            fill,
            egui::Stroke::new(2.0, ACCENT),
        ));
        if let (Some(kind), Some(corner)) = (edit.label, points.get(2)) {
            label(&painter, *corner, &dimension_label(kind, ghost));
        }
    }
    if edit.selected
        && let Some(mut points) = outline(&stock)
    {
        points.push(points[0]);
        painter.add(egui::Shape::line(points, egui::Stroke::new(2.0, ACCENT)));
        for handle in HANDLES {
            let at = handle_point(&stock, handle);
            if let Some(screen) = view.project(Vec3::new(at.x, at.y, top)) {
                let square =
                    egui::Rect::from_center_size(point(screen), egui::Vec2::splat(HANDLE_PX));
                painter.rect(
                    square,
                    1.0,
                    egui::Color32::WHITE,
                    egui::Stroke::new(1.5, ACCENT),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
}

/// A dashed line along a snap guide, across the travel.
fn guide_line(
    painter: &egui::Painter,
    view: &View,
    sim: &Sim,
    guide: &crate::stock_pick::Guide,
    top: f32,
) {
    let Some(info) = &sim.info else { return };
    let (Some(x), Some(y)) = (info.travel.first(), info.travel.get(1)) else {
        return;
    };
    let at = guide.at as f32;
    let (a, b) = if guide.on_x {
        ((at, y.0 as f32), (at, y.1 as f32))
    } else {
        ((x.0 as f32, at), (x.1 as f32, at))
    };
    if let (Some(a), Some(b)) = (
        view.project(Vec3::new(a.0, a.1, top)),
        view.project(Vec3::new(b.0, b.1, top)),
    ) {
        painter.extend(egui::Shape::dashed_line(
            &[point(a), point(b)],
            egui::Stroke::new(1.5, ACCENT),
            6.0,
            4.0,
        ));
    }
}

/// A small chip with the value being changed, beside `anchor`.
pub(super) fn label(painter: &egui::Painter, anchor: egui::Pos2, text: &str) {
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(12.0),
        egui::Color32::WHITE,
    );
    let rect = egui::Rect::from_min_size(
        anchor + egui::vec2(8.0, -26.0),
        galley.size() + egui::vec2(10.0, 6.0),
    );
    painter.rect_filled(rect, 4.0, egui::Color32::from_rgb(0x26, 0x2A, 0x31));
    painter.galley(
        rect.min + egui::vec2(5.0, 3.0),
        galley,
        egui::Color32::WHITE,
    );
}

/// The mouse cursor over the 3D view: grabbing while a drag goes on, resize arrows over a handle of the selected block,
/// the move cursor over the block (ux-notes "Size and place the block"). `over_ui` is a panel or widget under the pointer.
pub(super) fn cursor(
    ctx: &egui::Context,
    edit: &StockEdit,
    stock: &StockValues,
    camera: &OrbitCamera,
    free: egui::Rect,
    over_ui: bool,
) {
    if edit.drag.is_some() {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        return;
    }
    let Some(at) = ctx
        .pointer_hover_pos()
        .filter(|at| free.contains(*at) && !over_ui)
    else {
        return;
    };
    if !edit.selected || free.width() < 1.0 || free.height() < 1.0 {
        return;
    }
    let view = View {
        camera: *camera,
        origin: Vec2::new(free.min.x, free.min.y),
        size: Vec2::new(free.width(), free.height()),
    };
    match hit_test(&view, stock, Vec2::new(at.x, at.y), true) {
        Some(Hit::Handle(handle)) => ctx.set_cursor_icon(resize_icon(handle)),
        Some(Hit::Body) => ctx.set_cursor_icon(egui::CursorIcon::Move),
        None => {}
    }
}

/// The resize cursor of a handle (as seen in the top view).
fn resize_icon(handle: Handle) -> egui::CursorIcon {
    match handle {
        Handle::West | Handle::East => egui::CursorIcon::ResizeHorizontal,
        Handle::North | Handle::South => egui::CursorIcon::ResizeVertical,
        Handle::SouthWest | Handle::NorthEast => egui::CursorIcon::ResizeNeSw,
        Handle::SouthEast | Handle::NorthWest => egui::CursorIcon::ResizeNwSe,
    }
}
