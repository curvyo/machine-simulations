//! The Hold card: where the run asks which tool goes in (spec hzak part C, criterion 38).

use bevy_egui::egui;
use machsim_core::stream::HoldReason;

use super::picker::{self, ListAt};
use super::theme;
use super::widgets::label_cell;
use crate::controls::Intent;
use crate::model::{HoldShown, Sim};
use crate::tool_pick::{self, ToolPicker};

/// Width of the card in points.
const WIDTH: f32 = 400.0;
/// Width of the label column of the card.
const CARD_LABEL: f32 = 110.0;
/// Room between the card and the bar.
const GAP: f32 = theme::SPACE_L;

/// The title of the card.
fn title(hold: &HoldShown) -> String {
    match (hold.reason, hold.line) {
        (HoldReason::ToolChange, _) => "Tool change".to_owned(),
        (HoldReason::ProgramPause, Some(line)) => format!("Program paused, line {line}"),
        (HoldReason::ProgramPause, None) => "Program paused".to_owned(),
        (HoldReason::FeedHold, _) => "Feed hold".to_owned(),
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
            theme::card_frame()
                .inner_margin(egui::Margin::same(theme::MARGIN_M))
                .show(ui, |ui| {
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
    let sender = sim.sender.is_some();
    let top = ui.cursor().top();
    ui.label(egui::RichText::new(title(&hold)).heading());
    let list = tool_pick::choices(sim);
    if let Some(program) = hold.to {
        ui.horizontal(|ui| {
            label_cell(
                ui,
                CARD_LABEL,
                theme::secondary("Program asks for"),
                egui::Sense::hover(),
            );
            let shape = list.iter().find(|choice| choice.number == program);
            let (rect, _) = ui.allocate_exact_size(picker::SILHOUETTE, egui::Sense::hover());
            if let Some(choice) = shape {
                picker::silhouette(ui.painter(), rect.min, choice.shape, theme::TEXT);
            }
            ui.label(shape.map_or_else(|| format!("T{program}"), |choice| choice.full.clone()));
        });
    }
    // A feed hold has no tool: only the sender can end it.
    if sender && hold.reason == HoldReason::FeedHold {
        ui.label(theme::secondary(SENDER_CONTINUES));
        return;
    }
    let selected = picker_state.selected(sim);
    let differs = tool_pick::differs(&hold, selected);
    ui.horizontal(|ui| {
        label_cell(
            ui,
            CARD_LABEL,
            theme::secondary(if sender { "Mounted tool" } else { "Mount" }),
            egui::Sense::hover(),
        );
        ui.vertical(|ui| {
            let chosen = picker::show(
                ui,
                (&list, selected),
                Ok(()),
                (
                    &mut picker_state.open,
                    differs,
                    ListAt::Above(top - f32::from(theme::MARGIN_M)),
                ),
            );
            if chosen.is_some() {
                picker_state.chosen = chosen;
                if sender && let Some(tool) = chosen {
                    // Cycle start belongs to the sender: picking a tool says which one is mounted.
                    ask(Intent::Mount(tool));
                }
            }
        });
    });
    if sender {
        ui.label(theme::secondary(SENDER_CONTINUES));
        return;
    }
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let go = ui.add(
                egui::Button::new(theme::on_accent("Continue"))
                    .fill(theme::ACCENT_FILL)
                    .min_size(egui::vec2(theme::CONTINUE_WIDTH, theme::ROW)),
            );
            ui.label(theme::small("Enter"));
            if go.clicked() {
                ask(Intent::Continue(selected));
            }
        });
    });
}

/// The line that replaces the Continue button with the sender source.
pub const SENDER_CONTINUES: &str = "Continue with cycle start in your sender";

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
    fn the_title_names_a_tool_change_the_line_of_the_pause_or_a_feed_hold() {
        assert_eq!(title(&shown(HoldReason::FeedHold, None)), "Feed hold");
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
