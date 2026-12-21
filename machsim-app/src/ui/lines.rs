//! The line under the chip (and under the Connect strip): the missing switch of a homing axis, a refused `$H`, or the alarm (spec anjs
//! part A1, ux-notes "Lines under the chip"). One at a time, no close button: it goes away with the state it names.

use bevy_egui::egui;

use super::icons::{self, Icon};
use super::theme;
use crate::model::Sim;

/// The height of one line of text in the line (a long text wraps to more).
const MIN_HEIGHT: f32 = 32.0;

/// Draws the line across `free` below `top`; returns the rectangle it took, `None` when there is nothing to say.
pub(super) fn show(
    ctx: &egui::Context,
    sim: &Sim,
    free: egui::Rect,
    top: f32,
) -> Option<egui::Rect> {
    let line = crate::homing_view::line_of(sim)?;
    let (icon, colour) = if line.error {
        (Icon::Error, theme::ERROR)
    } else {
        (Icon::Warning, theme::WARN)
    };
    let area = egui::Area::new("homing-line".into())
        .fixed_pos(egui::pos2(free.min.x, top))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_width(free.width());
            egui::Frame::NONE
                .fill(theme::BG_RAISED)
                .inner_margin(egui::Margin::symmetric(theme::MARGIN_M, 6))
                .show(ui, |ui| {
                    ui.set_width(free.width() - 2.0 * f32::from(theme::MARGIN_M));
                    ui.set_min_height(MIN_HEIGHT - 12.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = theme::SPACE_S;
                        let (rect, _) = ui.allocate_exact_size(
                            egui::Vec2::splat(theme::ICON),
                            egui::Sense::hover(),
                        );
                        icons::paint(ui.painter(), rect, icon, colour);
                        ui.add(
                            egui::Label::new(theme::coloured(line.text.clone(), colour))
                                .wrap_mode(egui::TextWrapMode::Wrap),
                        );
                    });
                });
        });
    Some(area.response.rect)
}
