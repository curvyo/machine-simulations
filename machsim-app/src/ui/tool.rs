//! The Tool section of the Job tab: the tool in the spindle with its picker, and the stop at tool changes (spec hzak
//! part C, criterion 39).

use bevy_egui::egui;
use machsim_core::changer::ChangerKind;

use super::job::{FIELD_HEIGHT, LABEL_WIDTH};
use super::picker;
use crate::job_edit::JobIntent;
use crate::model::Sim;
use crate::tool_pick::{self, Mode, ToolPicker};

/// Draws the section; a tool chosen before the start and the checkbox become job intents through `ask`.
pub(super) fn show(
    ui: &mut egui::Ui,
    sim: &Sim,
    picker_state: &mut ToolPicker,
    ask: &mut impl FnMut(JobIntent),
) {
    let Some(info) = &sim.info else { return };
    ui.separator();
    ui.label(egui::RichText::new("TOOL").small().weak());
    let mode = tool_pick::mode(sim);
    let list = tool_pick::choices(sim);
    ui.horizontal(|ui| {
        ui.add_sized(
            [LABEL_WIDTH + 14.0, FIELD_HEIGHT],
            egui::Label::new("In spindle").truncate(),
        );
        ui.vertical(|ui| {
            let selected = picker_state.selected(sim);
            let enabled = match mode {
                Mode::Fixed(reason) => Err(reason),
                _ => Ok(()),
            };
            let differs = sim
                .hold
                .as_ref()
                .is_some_and(|hold| tool_pick::differs(hold, selected));
            // At a hold the list belongs to the card.
            let chosen = picker::show(
                ui,
                (&list, selected),
                enabled,
                (&mut picker_state.open, differs, mode == Mode::Start),
            );
            if let (Some(tool), Mode::Start) = (chosen, mode) {
                picker_state.chosen = None;
                ask(JobIntent::StartTool(tool));
            }
        });
    });
    if info.changer.kind == ChangerKind::Manual {
        let editable = sim.job_editable();
        let mut confirm = sim.job.values.confirm;
        let response = ui.add_enabled(
            editable.is_ok(),
            egui::Checkbox::new(&mut confirm, "Stop at tool changes"),
        );
        if let Err(reason) = editable {
            response.on_disabled_hover_text(reason);
        } else if response.changed() {
            ask(JobIntent::Confirm(confirm));
        }
    }
}
