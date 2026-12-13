//! Draws the pads' selection and drag over the 3D view (outline, the ghost of a drag, snap guides, the value chip) and
//! the work-zero marker (spec hzak criteria 28 and 30). Positioned by `stock_pick::View`, like the stock block's.

// Millimetres of a pad fit an f32 far below the resolution a screen shows.
#![allow(clippy::cast_possible_truncation)]

use bevy::math::{Vec2, Vec3};
use bevy_egui::egui;

use super::ACCENT;
use super::stock_overlay::{label, point};
use crate::camera::OrbitCamera;
use crate::job_edit::format_mm;
use crate::model::Sim;
use crate::pad_edit::PadEdit;
use crate::pad_pick::{PadShape, outline, pad_of, pads_of};
use crate::stock_pick::{Guide, View};

/// Opacity of the ghost's fill and of the work-zero marker (60 percent).
const GHOST_ALPHA: u8 = 102;
const MARKER_ALPHA: u8 = 153;
/// Length of the work-zero marker's axis lines (mm).
pub const MARKER_MM: f32 = 20.0;

/// The marker's axes: direction, colour (the axis colours of the machine's gizmo: X red, Y green, Z blue).
const AXES: [(Vec3, [u8; 3]); 3] = [
    (Vec3::X, [0xE5, 0x48, 0x4D]),
    (Vec3::Y, [0x4C, 0xC3, 0x8A]),
    (Vec3::Z, [0x4C, 0x8D, 0xFF]),
];

/// Paints the overlay into `free`, the part of the window the panels leave for the 3D view (points).
pub(super) fn paint(
    ctx: &egui::Context,
    sim: &Sim,
    edit: &PadEdit,
    camera: &OrbitCamera,
    free: egui::Rect,
) {
    if free.width() < 1.0 || free.height() < 1.0 {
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
            egui::Id::new("pad-edit"),
        ))
        .with_clip_rect(free);
    work_zero_marker(&painter, &view, sim);
    let Some(info) = &sim.info else { return };
    let pads = pads_of(&info.probes);
    for guide in &edit.guides {
        if let Some(pad) = edit
            .ghost
            .or_else(|| edit.selected.and_then(|k| pad_of(&pads, k)))
        {
            guide_line(&painter, &view, sim, guide, pad.top_z as f32);
        }
    }
    if let Some(ghost) = &edit.ghost
        && let Some(points) = outline(&view, ghost)
    {
        let fill = egui::Color32::from_rgba_unmultiplied(0x4C, 0x8D, 0xFF, GHOST_ALPHA);
        painter.add(egui::Shape::convex_polygon(
            points.iter().map(|p| point(*p)).collect(),
            fill,
            egui::Stroke::new(2.0, ACCENT),
        ));
        if let Some(corner) = points.get(2) {
            label(&painter, point(*corner), &value_label(ghost));
        }
    }
    if let Some(selected) = edit.selected.and_then(|kind| pad_of(&pads, kind))
        && let Some(points) = outline(&view, &selected)
    {
        let mut line: Vec<egui::Pos2> = points.iter().map(|p| point(*p)).collect();
        line.push(line[0]);
        painter.add(egui::Shape::line(line, egui::Stroke::new(2.0, ACCENT)));
    }
}

/// `X 80  Y 40`, the pad's centre while it is dragged.
fn value_label(pad: &PadShape) -> String {
    format!(
        "X {}  Y {}",
        format_mm(pad.centre.0),
        format_mm(pad.centre.1)
    )
}

/// The marker at the job's work zero: three lines of 20 mm along X, Y and Z in the axis colours at 60 percent.
fn work_zero_marker(painter: &egui::Painter, view: &View, sim: &Sim) {
    let Some(origin) = sim.job.origin_point else {
        return;
    };
    let at = Vec3::new(origin.x.0 as f32, origin.y.0 as f32, origin.z.0 as f32);
    let Some(start) = view.project(at) else {
        return;
    };
    for (direction, [r, g, b]) in AXES {
        if let Some(end) = view.project(at + direction * MARKER_MM) {
            painter.line_segment(
                [point(start), point(end)],
                egui::Stroke::new(
                    3.0,
                    egui::Color32::from_rgba_unmultiplied(r, g, b, MARKER_ALPHA),
                ),
            );
        }
    }
}

/// A dashed line along a snap guide, across the travel, at the pad's height.
fn guide_line(painter: &egui::Painter, view: &View, sim: &Sim, guide: &Guide, top: f32) {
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

/// The cursor over a selected pad: the move cursor, grabbing while it is dragged.
pub(super) fn cursor(
    ctx: &egui::Context,
    sim: &Sim,
    edit: &PadEdit,
    camera: &OrbitCamera,
    free: egui::Rect,
    over_ui: bool,
) {
    if edit.drag.is_some() {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        return;
    }
    let (Some(kind), Some(info)) = (edit.selected, &sim.info) else {
        return;
    };
    let Some(at) = ctx
        .pointer_hover_pos()
        .filter(|at| free.contains(*at) && !over_ui)
    else {
        return;
    };
    if free.width() < 1.0 || free.height() < 1.0 {
        return;
    }
    let view = View {
        camera: *camera,
        origin: Vec2::new(free.min.x, free.min.y),
        size: Vec2::new(free.width(), free.height()),
    };
    if crate::pad_pick::hit_pad(&view, &pads_of(&info.probes), Vec2::new(at.x, at.y)) == Some(kind)
    {
        ctx.set_cursor_icon(egui::CursorIcon::Move);
    }
}
