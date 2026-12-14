//! The tool picker widget and the tool silhouettes (spec hzak part C): one button that shows the chosen tool and a list
//! that opens under it.

use bevy_egui::egui;
use machsim_core::stream::ToolShape;

use super::{ACCENT, ACTIVE};
use crate::tool_pick::Choice;

/// Height of a row of the picker and of its list.
const ROW: f32 = 24.0;
/// Rows of the list that show at once; a longer list scrolls inside this height.
const LIST_ROWS: f32 = 8.0;
/// The silhouette's size in points.
const SILHOUETTE: egui::Vec2 = egui::vec2(12.0, 16.0);

/// Paints the tool's silhouette (flat, ball or V) into a 12 x 16 pt box at `at`.
pub(super) fn silhouette(
    painter: &egui::Painter,
    at: egui::Pos2,
    shape: ToolShape,
    colour: egui::Color32,
) {
    let rect = egui::Rect::from_min_size(at, SILHOUETTE);
    let stroke = egui::Stroke::new(1.5, colour);
    let (left, right, top, bottom) = (
        rect.left() + 2.0,
        rect.right() - 2.0,
        rect.top(),
        rect.bottom(),
    );
    match shape {
        ToolShape::Flat => {
            painter.rect_stroke(
                egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom)),
                0.0,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        ToolShape::Ball => {
            let radius = (right - left) / 2.0;
            let centre = egui::pos2(rect.center().x, bottom - radius);
            painter.line_segment([egui::pos2(left, top), egui::pos2(left, centre.y)], stroke);
            painter.line_segment(
                [egui::pos2(right, top), egui::pos2(right, centre.y)],
                stroke,
            );
            painter.circle_stroke(centre, radius, stroke);
        }
        ToolShape::V => {
            painter.line_segment(
                [egui::pos2(left, top), egui::pos2(rect.center().x, bottom)],
                stroke,
            );
            painter.line_segment(
                [egui::pos2(right, top), egui::pos2(rect.center().x, bottom)],
                stroke,
            );
            painter.line_segment([egui::pos2(left, top), egui::pos2(right, top)], stroke);
        }
    }
}

/// One row: the silhouette, then the label; returns the row's response.
fn row(
    ui: &mut egui::Ui,
    choice: Option<&Choice>,
    text: &str,
    (fill, colour): (Option<egui::Color32>, egui::Color32),
    sense: egui::Sense,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), sense);
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, 4.0, fill);
    }
    if let Some(choice) = choice {
        silhouette(
            ui.painter(),
            rect.left_center() + egui::vec2(6.0, -SILHOUETTE.y / 2.0),
            choice.shape,
            colour,
        );
    }
    ui.painter().text(
        rect.left_center() + egui::vec2(26.0, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(13.0),
        colour,
    );
    response
}

/// The picker: the chosen tool as a button (orange when `differs`), and under it, while `open`, the list in the flow of the
/// panel (it scrolls with the panel and inside its own height). Returns the tool clicked in the list. A press elsewhere
/// closes the list. Disabled with `reason` as its tooltip.
pub(super) fn show(
    ui: &mut egui::Ui,
    (list, selected): (&[Choice], Option<u32>),
    enabled: Result<(), &'static str>,
    (open, differs, show_list): (&mut bool, bool, bool),
) -> Option<u32> {
    let current = selected.and_then(|number| list.iter().find(|choice| choice.number == number));
    let colour = match (&enabled, differs) {
        (Err(_), _) => ui.visuals().weak_text_color(),
        (Ok(()), true) => ACTIVE,
        (Ok(()), false) => ui.visuals().text_color(),
    };
    let text = current.map_or("-", |choice| choice.label.as_str());
    let sense = if enabled.is_ok() {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let head = row(
        ui,
        current,
        text,
        (Some(ui.visuals().widgets.inactive.bg_fill), colour),
        sense,
    );
    chevron(
        ui.painter(),
        head.rect.right_center() - egui::vec2(12.0, 0.0),
        *open,
        colour,
    );
    if *open && enabled.is_ok() {
        ui.painter().rect_stroke(
            head.rect,
            4.0,
            egui::Stroke::new(1.5, ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    match enabled {
        Err(reason) => {
            head.on_hover_text(reason);
            return None;
        }
        Ok(()) if head.clicked() => *open = !*open,
        Ok(()) => {}
    }
    if !(*open && show_list) {
        ui.data_mut(|data| data.remove::<Option<u32>>(head.id.with("seen")));
        return None;
    }
    let scrolled = egui::ScrollArea::vertical()
        .id_salt(head.id.with("list"))
        .max_height(ROW * LIST_ROWS)
        .auto_shrink([false, true])
        .show(ui, |ui| list_rows(ui, list, selected, head.id.with("seen")));
    let chosen = scrolled.inner;
    let pressed_elsewhere = ui.input(|input| {
        input.pointer.any_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|at| !head.rect.contains(at) && !scrolled.inner_rect.contains(at))
    });
    if chosen.is_some() || pressed_elsewhere {
        *open = false;
    }
    chosen
}

/// The rows of the list; returns the one clicked.
fn list_rows(
    ui: &mut egui::Ui,
    list: &[Choice],
    selected: Option<u32>,
    seen: egui::Id,
) -> Option<u32> {
    let mut chosen = None;
    // The row the keys moved to is brought into view once, not on every frame (the wheel scrolls too).
    let moved = ui.data(|data| data.get_temp::<Option<u32>>(seen)) != Some(selected);
    ui.data_mut(|data| data.insert_temp(seen, selected));
    for choice in list {
        let picked = Some(choice.number) == selected;
        let rect_fill = picked.then(|| ui.visuals().widgets.hovered.bg_fill);
        let line = row(
            ui,
            Some(choice),
            &choice.label,
            (rect_fill, ui.visuals().text_color()),
            egui::Sense::click(),
        );
        if picked && moved {
            line.scroll_to_me(None);
        }
        if line.hovered() {
            ui.painter().rect_stroke(
                line.rect,
                4.0,
                egui::Stroke::new(1.0, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        if line.clicked() {
            chosen = Some(choice.number);
        }
    }
    chosen
}

/// A small triangle: down when closed, up when open.
fn chevron(painter: &egui::Painter, at: egui::Pos2, open: bool, colour: egui::Color32) {
    let up = if open { -1.0 } else { 1.0 };
    painter.add(egui::Shape::convex_polygon(
        vec![
            at + egui::vec2(-4.0, -2.0 * up),
            at + egui::vec2(4.0, -2.0 * up),
            at + egui::vec2(0.0, 2.5 * up),
        ],
        colour,
        egui::Stroke::NONE,
    ));
}
