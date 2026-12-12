//! Draws the G-code panel: numbered rows in a monospace font, the running one highlighted, a status line and the
//! follow toggle. Only the visible rows are laid out. The logic is `crate::gcode_panel`.

use bevy_egui::egui;

use crate::controls::Intent;
use crate::gcode_panel::{self, GcodePanel, ROW_HEIGHT};
use crate::model::Sim;

/// Height reserved below the rows for the status line and the follow toggle.
const FOOTER: f32 = 44.0;
const NUMBER_COLOUR: egui::Color32 = egui::Color32::from_gray(130);
const HOVER_COLOUR: egui::Color32 = egui::Color32::from_rgba_premultiplied(22, 22, 22, 22);

/// Draws the panel into `ui`; a click on a row becomes an intent through `ask`. Returns how many rows were laid out.
pub fn show(
    ui: &mut egui::Ui,
    sim: &Sim,
    panel: &mut GcodePanel,
    now: f64,
    ask: &mut impl FnMut(Intent),
) -> usize {
    ui.horizontal(|ui| {
        ui.heading(gcode_panel::heading(sim));
        ui.weak("program");
    });
    // A whole number of rows, so that the last scroll position does not cut the first row.
    let rows_height = ((ui.available_height() - FOOTER) / ROW_HEIGHT)
        .floor()
        .max(1.0)
        * ROW_HEIGHT;
    let laid_out = rows(ui, sim, panel, rows_height, ask);
    if let Some(text) = panel.status(now) {
        ui.colored_label(egui::Color32::LIGHT_RED, text);
    } else {
        ui.label("");
    }
    ui.checkbox(&mut panel.follow, "follow")
        .on_hover_text("scroll with the running line");
    laid_out
}

/// The scrolling rows; returns how many were laid out.
fn rows(
    ui: &mut egui::Ui,
    sim: &Sim,
    panel: &mut GcodePanel,
    height: f32,
    ask: &mut impl FnMut(Intent),
) -> usize {
    let total = sim.program.len();
    let width = gcode_panel::number_width(total);
    let current = gcode_panel::highlighted(sim);
    let mut area = egui::ScrollArea::both()
        .id_salt("gcode-rows")
        .max_height(height)
        .auto_shrink([false, false]);
    let programmatic = std::mem::take(&mut panel.scroll_to);
    if programmatic {
        // A row index of a program of at most a few hundred thousand lines is exact in an f32.
        #[allow(clippy::cast_precision_loss)]
        let offset = panel.first_row as f32 * ROW_HEIGHT;
        area = area.vertical_scroll_offset(offset);
    }
    let mut laid_out = 0;
    // Rows touch each other: the stride is exactly `ROW_HEIGHT`, which the scroll offsets count in.
    let output = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            area.show_rows(ui, ROW_HEIGHT, total, |ui, range| {
                laid_out = range.len();
                for index in range {
                    row(ui, sim, panel, index, width, current == Some(index), ask);
                }
            })
        })
        .inner;
    // Rows are whole numbers of a few hundred thousand at most; the offset is non-negative.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        panel.visible_rows = (output.inner_rect.height() / ROW_HEIGHT).floor() as usize;
        if !programmatic {
            panel.area_showed((output.state.offset.y / ROW_HEIGHT).round().max(0.0) as usize);
        }
    }
    let wheel = ui.rect_contains_pointer(output.inner_rect)
        && ui.input(|input| input.smooth_scroll_delta != egui::Vec2::ZERO);
    if wheel {
        panel.user_scrolled();
    }
    laid_out
}

/// One row: its number, its text; the running row in the selection colour.
fn row(
    ui: &mut egui::Ui,
    sim: &Sim,
    panel: &mut GcodePanel,
    index: usize,
    number_width: usize,
    running: bool,
    ask: &mut impl FnMut(Intent),
) {
    let line = index + 1;
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let text = gcode_panel::row_text(&sim.program[index]);
    let number = gcode_panel::row_number(line, number_width);
    let colour = ui.visuals().text_color();
    let number_galley = ui
        .painter()
        .layout_no_wrap(number, font.clone(), NUMBER_COLOUR);
    let text_colour = if running {
        egui::Color32::WHITE
    } else {
        colour
    };
    let text_galley = ui.painter().layout_no_wrap(text, font, text_colour);
    let gap = 8.0;
    let wanted = number_galley.size().x + gap + text_galley.size().x;
    let size = egui::vec2(ui.available_width().max(wanted), ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let clickable = gcode_panel::clickable(sim);
    if running {
        ui.painter()
            .rect_filled(rect, 0.0, ui.visuals().selection.bg_fill);
    } else if clickable && response.hovered() {
        ui.painter().rect_filled(rect, 0.0, HOVER_COLOUR);
    }
    let y = rect.center().y;
    ui.painter().galley(
        egui::pos2(rect.left(), y - number_galley.size().y / 2.0),
        number_galley.clone(),
        NUMBER_COLOUR,
    );
    ui.painter().galley(
        egui::pos2(
            rect.left() + number_galley.size().x + gap,
            y - text_galley.size().y / 2.0,
        ),
        text_galley,
        text_colour,
    );
    click(sim, panel, line, response, ask);
}

/// The reaction to the pointer on a row: a click seeks to its line, a row that cannot be clicked says why.
fn click(
    sim: &Sim,
    panel: &mut GcodePanel,
    line: usize,
    response: egui::Response,
    ask: &mut impl FnMut(Intent),
) {
    if gcode_panel::clickable(sim) {
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked()
            && let Some(intent) = panel.click(
                u32::try_from(line).unwrap_or(u32::MAX),
                response.double_clicked(),
            )
        {
            ask(intent);
        }
    } else if let Some(tip) = gcode_panel::row_tooltip(sim) {
        response.on_hover_text(tip);
    }
}
