//! The Tools tab: the tool in the spindle with its picker, the stop at tool changes, the tool library and the magazine (spec
//! hzak part C, criterion 39, and part D, criterion 43).

use bevy_egui::egui;
use machsim_core::changer::ChangerKind;

use super::picker::{self, ListAt};
use super::theme;
use super::tool_form;
use super::tool_library;
use super::tool_list;
use super::tool_machine;
use super::widgets::{label_cell, section};
use crate::job_edit::JobIntent;
use crate::model::Sim;
use crate::setup_panel;
use crate::tool_pick::{self, Mode, ToolPicker};
use crate::tools_edit::ToolsUi;

/// Draws the tab; a tool chosen before the start and the checkbox become job intents through `ask`.
pub(super) fn show(
    ui: &mut egui::Ui,
    sim: &Sim,
    (picker_state, tools): (&mut ToolPicker, &mut ToolsUi),
    ask: &mut impl FnMut(JobIntent),
) {
    let Some(info) = &sim.info else {
        ui.label(theme::secondary("no run"));
        return;
    };
    in_spindle(ui, sim, picker_state, ask);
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
    let mut ask_tools = |intent| ask(JobIntent::Tools(intent));
    section(ui, "tool-library", "Tool library", true, |ui| {
        tool_library::header(ui, sim, &mut ask_tools);
        tool_library::questions(ui, sim, tools, &mut ask_tools);
        tool_form::title_row(ui, sim, tools, &mut ask_tools);
        ui.add_space(theme::SPACE_XS);
        tool_form::list_header(ui, sim, tools.selected, &mut ask_tools);
        tool_list::show(ui, sim, tools.selected, &mut ask_tools);
        tool_form::form(ui, sim, tools, &mut ask_tools);
        tool_form::errors(ui, sim);
    });
    if sim.machine_tools.is_some() {
        section(ui, "machine-tools", "Machine", true, |ui| {
            tool_machine::machine_line(ui, sim, &mut ask_tools);
        });
    }
    if !setup_panel::magazine_rows(sim).is_empty() {
        section(ui, "magazine", "Magazine", true, |ui| {
            tool_machine::magazine(ui, sim, tools, &mut ask_tools);
        });
    }
}

/// "In spindle" with its picker. At a hold the tool in the spindle is the one the readout shows and the picker is another
/// row, "Mount next": what Continue puts in, in the active colour when it is not what the program asks for.
fn in_spindle(
    ui: &mut egui::Ui,
    sim: &Sim,
    picker_state: &mut ToolPicker,
    ask: &mut impl FnMut(JobIntent),
) {
    let mode = tool_pick::mode(sim);
    let list = tool_pick::choices(sim);
    let selected = picker_state.selected(sim);
    let enabled = match mode {
        Mode::Fixed(reason) => Err(reason),
        _ => Ok(()),
    };
    if let Some(hold) = &sim.hold {
        row(ui, "In spindle", |ui| {
            ui.label(tool_pick::mounted_label(sim));
        });
        // The card owns the picker; this row says what Continue will mount.
        let differs = tool_pick::differs(hold, selected);
        let next = selected
            .and_then(|number| list.iter().find(|choice| choice.number == number))
            .map_or_else(|| "-".to_owned(), |choice| choice.label.clone());
        row(ui, "Mount next", |ui| {
            let colour = if differs { theme::ACTIVE } else { theme::TEXT };
            ui.label(theme::coloured(next, colour));
        });
        return;
    }
    picker_row(ui, "In spindle", |ui| {
        let chosen = picker::show(
            ui,
            (&list, selected),
            enabled,
            (
                &mut picker_state.open,
                false,
                if mode == Mode::Start {
                    ListAt::Below
                } else {
                    ListAt::Nowhere
                },
            ),
        );
        if let (Some(tool), Mode::Start) = (chosen, mode) {
            picker_state.chosen = None;
            ask(JobIntent::StartTool(tool));
        }
    });
}

/// A labelled row: the label in a column of its own, the control right of it.
fn row(ui: &mut egui::Ui, label: &str, control: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        label_cell(
            ui,
            theme::LABEL_WIDTH + theme::SPACE_S,
            theme::secondary(label),
            egui::Sense::hover(),
        );
        control(ui);
    });
}

/// The same row for a picker, whose list opens below its button: the control gets a column of its own.
fn picker_row(ui: &mut egui::Ui, label: &str, control: impl FnOnce(&mut egui::Ui)) {
    row(ui, label, |ui| {
        ui.vertical(control);
    });
}
