//! The Hold card: where the run asks which tool goes in (spec hzak part C, criterion 38).

use bevy_egui::egui;
use machsim_core::stream::HoldReason;

use super::{ACCENT_FILL, picker};
use crate::controls::Intent;
use crate::model::{HoldShown, Sim};
use crate::tool_pick::{self, ToolPicker};

/// Width of the card in points.
const WIDTH: f32 = 400.0;
/// Room between the card and the bar.
const GAP: f32 = 16.0;

/// The title of the card.
fn title(hold: &HoldShown) -> String {
    match (hold.reason, hold.line) {
        (HoldReason::ToolChange, _) => "Tool change".to_owned(),
        (HoldReason::ProgramPause, Some(line)) => format!("Program paused, line {line}"),
        (HoldReason::ProgramPause, None) => "Program paused".to_owned(),
    }
}

/// Draws the card centred in `free` (the part of the window the panels leave), above its bottom edge, while the run
/// waits; the picker's choice and Continue become intents through `ask`.
pub(super) fn show(
    ctx: &egui::Context,
    sim: &Sim,
    picker_state: &mut ToolPicker,
    free: egui::Rect,
    ask: &mut impl FnMut(Intent),
) {
    let Some(hold) = sim.hold else { return };
    let screen = ctx.viewport_rect();
    let offset = egui::vec2(
        free.center().x - screen.center().x,
        free.max.y - screen.max.y - GAP,
    );
    egui::Area::new("hold-card".into())
        .anchor(egui::Align2::CENTER_BOTTOM, offset)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(WIDTH);
                card(ui, sim, hold, picker_state, ask);
            });
        });
}

fn card(
    ui: &mut egui::Ui,
    sim: &Sim,
    hold: HoldShown,
    picker_state: &mut ToolPicker,
    ask: &mut impl FnMut(Intent),
) {
    ui.label(egui::RichText::new(title(&hold)).strong());
    let list = tool_pick::choices(sim);
    if let Some(program) = hold.to {
        ui.horizontal(|ui| {
            ui.add_sized(
                [110.0, 24.0],
                egui::Label::new(egui::RichText::new("Program asks for").weak()),
            );
            let shape = list.iter().find(|choice| choice.number == program);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 16.0), egui::Sense::hover());
            if let Some(choice) = shape {
                picker::silhouette(
                    ui.painter(),
                    rect.min,
                    choice.shape,
                    ui.visuals().text_color(),
                );
            }
            ui.label(shape.map_or_else(|| format!("T{program}"), |choice| choice.full.clone()));
        });
    }
    let selected = picker_state.selected(sim);
    let differs = tool_pick::differs(&hold, selected);
    ui.horizontal(|ui| {
        ui.add_sized(
            [110.0, 24.0],
            egui::Label::new(egui::RichText::new("Mount").weak()),
        );
        ui.vertical(|ui| {
            let chosen = picker::show(
                ui,
                (&list, selected),
                Ok(()),
                (&mut picker_state.open, differs, true),
            );
            if chosen.is_some() {
                picker_state.chosen = chosen;
            }
        });
    });
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let go = ui.add(
                egui::Button::new(egui::RichText::new("Continue").color(egui::Color32::WHITE))
                    .fill(ACCENT_FILL)
                    .min_size(egui::vec2(96.0, 26.0)),
            );
            ui.weak("Enter");
            if go.clicked() {
                ask(Intent::Continue(selected));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(reason: HoldReason, line: Option<u32>) -> HoldShown {
        HoldShown {
            reason,
            from: None,
            to: None,
            suggested: None,
            line,
        }
    }

    #[test]
    fn the_title_names_a_tool_change_or_the_line_of_the_pause() {
        assert_eq!(
            title(&shown(HoldReason::ToolChange, Some(3))),
            "Tool change"
        );
        assert_eq!(
            title(&shown(HoldReason::ProgramPause, Some(9))),
            "Program paused, line 9"
        );
        assert_eq!(
            title(&shown(HoldReason::ProgramPause, None)),
            "Program paused"
        );
    }
}
