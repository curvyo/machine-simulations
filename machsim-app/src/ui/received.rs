//! Draws the Received log of the sender source (spec 2vw2, part A): the rows the sender sent, a realtime entry in the
//! secondary colour, a row the firmware answered with an error in the error colour. The text is `crate::received_panel`.

use bevy_egui::egui;

use super::theme;
use crate::gcode_panel::GcodePanel;
use crate::model::Sim;
use crate::received_panel::{self, ROW_HEIGHT};

/// Height reserved below the rows for the follow toggle.
const FOOTER: f32 = 28.0;

/// Draws the log into `ui`; returns how many rows were laid out.
pub fn show(ui: &mut egui::Ui, sim: &Sim, panel: &mut GcodePanel) -> usize {
    let rows_height = ((ui.available_height() - FOOTER) / ROW_HEIGHT)
        .floor()
        .max(1.0)
        * ROW_HEIGHT;
    let laid_out = rows(ui, sim, panel, rows_height);
    ui.checkbox(&mut panel.follow, "follow")
        .on_hover_text("scroll with the newest line");
    laid_out
}

fn rows(ui: &mut egui::Ui, sim: &Sim, panel: &mut GcodePanel, height: f32) -> usize {
    let total = sim.received.len();
    let (front, back) = sim.received.as_slices();
    let all: Vec<_> = front.iter().chain(back).cloned().collect();
    let digits = received_panel::number_digits(&all);
    let mut area = egui::ScrollArea::vertical()
        .id_salt("received-rows")
        .max_height(height)
        .auto_shrink([false, false]);
    let programmatic = std::mem::take(&mut panel.scroll_to);
    if programmatic {
        // A row index of at most a thousand rows is exact in an f32.
        #[allow(clippy::cast_precision_loss)]
        let offset = panel.first_row as f32 * ROW_HEIGHT;
        area = area.vertical_scroll_offset(offset);
    }
    let mut laid_out = 0;
    let output = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            area.show_rows(ui, ROW_HEIGHT, total, |ui, range| {
                laid_out = range.len();
                for index in range {
                    row(ui, &all[index], digits);
                }
            })
        })
        .inner;
    // Rows are a thousand at most; the offset is non-negative.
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

/// One row: the number right-aligned, the text, and the answer right-aligned when it was an error.
fn row(ui: &mut egui::Ui, row: &crate::model::ReceivedRow, digits: usize) {
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let secondary = received_panel::is_realtime(row);
    let (text_colour, number_colour) = if row.answer.is_some() {
        (theme::ERROR, theme::TEXT_SECONDARY)
    } else if secondary {
        (theme::TEXT_SECONDARY, theme::TEXT_SECONDARY)
    } else {
        (theme::TEXT, theme::TEXT_SECONDARY)
    };
    let number =
        ui.painter()
            .layout_no_wrap(format!("{:>digits$}", row.n), font.clone(), number_colour);
    let text =
        ui.painter()
            .layout_no_wrap(received_panel::row_text(row), font.clone(), text_colour);
    let answer = row.answer.as_ref().map(|answer| {
        ui.painter()
            .layout_no_wrap(answer.clone(), font, theme::ERROR)
    });
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), ROW_HEIGHT),
        egui::Sense::hover(),
    );
    let y = rect.center().y;
    let gap = theme::SPACE_S;
    let number_width = number.size().x;
    ui.painter().galley(
        egui::pos2(rect.left(), y - number.size().y / 2.0),
        number,
        number_colour,
    );
    // The answer takes the right end; the text is cut before it instead of running under it.
    let answer_room = answer.as_ref().map_or(0.0, |galley| galley.size().x + gap);
    let text_room = (rect.width() - number_width - gap - answer_room).max(0.0);
    let clipped = ui.painter().with_clip_rect(egui::Rect::from_min_size(
        egui::pos2(rect.left() + number_width + gap, rect.top()),
        egui::vec2(text_room, rect.height()),
    ));
    clipped.galley(
        egui::pos2(rect.left() + number_width + gap, y - text.size().y / 2.0),
        text,
        text_colour,
    );
    if let Some(answer) = answer {
        ui.painter().galley(
            egui::pos2(rect.right() - answer.size().x, y - answer.size().y / 2.0),
            answer,
            theme::ERROR,
        );
    }
}
