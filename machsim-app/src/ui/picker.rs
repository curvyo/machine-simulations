//! The tool picker widget and the tool silhouettes (spec hzak part C): one button that shows the chosen tool and a list
//! that opens under it.

use bevy_egui::egui;
use machsim_core::stream::ToolShape;

use super::theme::{self, ACCENT, ACTIVE, Colour};
use crate::tool_pick::Choice;

/// Rows of the list that show at once; a longer list scrolls inside this height.
const LIST_ROWS: f32 = 8.0;
/// The silhouette's size in points.
pub(super) const SILHOUETTE: egui::Vec2 = egui::vec2(12.0, 16.0);

/// Paints the tool's silhouette (flat, ball or V) into a 12 x 16 pt box at `at`.
pub(super) fn silhouette(
    painter: &egui::Painter,
    at: egui::Pos2,
    shape: ToolShape,
    colour: Colour,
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
    (fill, colour): (Option<Colour>, Colour),
    sense: egui::Sense,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::ROW), sense);
    if let Some(fill) = fill {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(theme::RADIUS), fill);
    }
    if let Some(choice) = choice {
        silhouette(
            ui.painter(),
            rect.left_center() + egui::vec2(theme::ROW_ICON_INSET, -SILHOUETTE.y / 2.0),
            choice.shape,
            colour,
        );
    }
    ui.painter().text(
        rect.left_center() + egui::vec2(theme::ROW_TEXT_INDENT, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        theme::font_body(),
        colour,
    );
    response
}

/// Where the picker's list opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ListAt {
    /// Not at all: the list belongs to another picker.
    Nowhere,
    /// Under the button, in the flow of the panel (it scrolls with the panel and inside its own height).
    Below,
    /// Above `top` (the top of the card the button is in), so that the card stays readable: the card at the bottom of
    /// the view has no room below it.
    Above(f32),
}

/// The picker: the chosen tool as a button (orange when `differs`), and while `open` its list where `at` says. Returns the tool
/// clicked in the list. A press elsewhere closes the list. Disabled with `reason` as its tooltip.
pub(super) fn show(
    ui: &mut egui::Ui,
    (list, selected): (&[Choice], Option<u32>),
    enabled: Result<(), &'static str>,
    (open, differs, at): (&mut bool, bool, ListAt),
) -> Option<u32> {
    let current = selected.and_then(|number| list.iter().find(|choice| choice.number == number));
    let colour = match (&enabled, differs) {
        (Err(_), _) => theme::TEXT_DISABLED,
        (Ok(()), true) => ACTIVE,
        (Ok(()), false) => theme::TEXT,
    };
    let text = current.map_or("-", |choice| choice.label.as_str());
    let sense = if enabled.is_ok() {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let head = row(ui, current, text, (Some(theme::BG_RAISED), colour), sense);
    chevron(
        ui.painter(),
        head.rect.right_center() - egui::vec2(theme::CHEVRON_INSET, 0.0),
        *open,
        colour,
    );
    // A hairline keeps the button apart from a card of the same colour; an open list has the accent.
    let (width, edge) = if *open && enabled.is_ok() {
        (1.5, ACCENT)
    } else {
        (1.0, theme::LINE)
    };
    ui.painter().rect_stroke(
        head.rect,
        egui::CornerRadius::same(theme::RADIUS),
        egui::Stroke::new(width, edge),
        egui::StrokeKind::Inside,
    );
    if head.has_focus() {
        theme::focus_ring(ui.painter(), head.rect);
    }
    match enabled {
        Err(reason) => {
            head.on_hover_text(reason);
            return None;
        }
        Ok(()) if head.clicked() => *open = !*open,
        Ok(()) => {}
    }
    if !*open || at == ListAt::Nowhere {
        ui.data_mut(|data| data.remove::<Option<u32>>(head.id.with("seen")));
        return None;
    }
    let seen = head.id.with("seen");
    let scroll = |ui: &mut egui::Ui| {
        egui::ScrollArea::vertical()
            .id_salt(head.id.with("list"))
            .max_height(theme::ROW * LIST_ROWS)
            .auto_shrink([false, true])
            .show(ui, |ui| list_rows(ui, list, selected, seen))
    };
    let (chosen, list_rect) = if let ListAt::Above(top) = at {
        // The height is known from the rows, so the list needs no measuring pass to sit above the button.
        #[allow(clippy::cast_precision_loss)]
        let height = theme::ROW * (list.len() as f32).min(LIST_ROWS) + 2.0 * theme::SPACE_XS + 2.0;
        let area = egui::Area::new(head.id.with("floating"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(head.rect.left(), top - height - theme::SPACE_XS))
            .show(ui.ctx(), |ui| {
                theme::card_frame()
                    .inner_margin(egui::Margin::same(theme::MARGIN_XS))
                    .show(ui, |ui| {
                        ui.set_width(head.rect.width() - 2.0 * theme::SPACE_XS - 2.0);
                        scroll(ui).inner
                    })
                    .inner
            });
        (area.inner, area.response.rect)
    } else {
        let scrolled = scroll(ui);
        (scrolled.inner, scrolled.inner_rect)
    };
    let pressed_elsewhere = ui.input(|input| {
        input.pointer.any_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|at| !head.rect.contains(at) && !list_rect.contains(at))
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
    // Rows touch each other: the list's height is its rows times the row height.
    ui.spacing_mut().item_spacing.y = 0.0;
    // The row the keys moved to is brought into view once, not on every frame (the wheel scrolls too).
    let moved = ui.data(|data| data.get_temp::<Option<u32>>(seen)) != Some(selected);
    ui.data_mut(|data| data.insert_temp(seen, selected));
    for choice in list {
        let picked = Some(choice.number) == selected;
        let rect_fill = picked.then_some(theme::BG_HOVER);
        let line = row(
            ui,
            Some(choice),
            &choice.label,
            (rect_fill, theme::TEXT),
            egui::Sense::click(),
        );
        if picked && moved {
            line.scroll_to_me(None);
        }
        if line.hovered() {
            ui.painter().rect_stroke(
                line.rect,
                egui::CornerRadius::same(theme::RADIUS),
                egui::Stroke::new(1.0, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        if line.has_focus() {
            theme::focus_ring(ui.painter(), line.rect);
        }
        if line.clicked() {
            chosen = Some(choice.number);
        }
    }
    chosen
}

/// A small triangle: down when closed, up when open.
pub(super) fn chevron(painter: &egui::Painter, at: egui::Pos2, open: bool, colour: Colour) {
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
