//! What the machine remembers of its tools and the magazine's slots in the Tools tab (spec a9j7 parts B and C): the line that
//! says which library the machine uses with [Use for this machine] and [Forget], and one row per slot with a drop-down of the
//! library's tools.

use bevy_egui::egui;

use super::picker::silhouette;
use super::theme::{self, WARN};
use super::widgets::{label_cell, option};
use crate::model::{Connection, Sim};
use crate::tool_pick::{self, Choice};
use crate::tools_edit::{ToolsIntent, ToolsUi};
use machsim_core::config::ToolsFrom;

/// The machine's line and its two buttons; nothing for a machine that cannot remember (a laser, or no run).
pub(super) fn machine_line(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(ToolsIntent)) {
    let (Some(info), Some(remembered)) = (&sim.info, &sim.machine_tools) else {
        return;
    };
    // "<machine>: <library> (remembered)": the library's name is a file name, so it is set in the code face.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_XS;
        ui.label(format!("{}:", info.machine));
        match &remembered.tools {
            Some(name) => {
                ui.label(theme::mono(name.clone()));
                ui.label("(remembered)");
            }
            None => {
                ui.label("not remembered");
            }
        }
    });
    // Which library the run uses and why, when that is not what the machine remembers: a flag, the job or a choice.
    let in_use =
        sim.library
            .as_ref()
            .map_or(InUse::BuiltIn, |library| match library.name.as_deref() {
                Some(name) => InUse::File(name),
                None => InUse::Unsaved,
            });
    if let Some(text) = in_use_line(remembered.tools.as_deref(), in_use, remembered.tools_from) {
        ui.label(theme::coloured(text, theme::TEXT_SECONDARY));
    }
    let connected = sim.connection == Connection::Connected;
    let library = sim.library.as_ref();
    let named = library.and_then(|library| library.name.as_deref());
    let clean = library.is_some_and(|library| !library.dirty);
    // The reason the first button is off: the library has to be a file, and the file not the one remembered already.
    let reason = match (named, clean) {
        _ if library.is_none() => Some("no tool library to remember; start one with New"),
        (_, false) | (None, _) => Some("save the library first"),
        (Some(name), true) if remembered.tools.as_deref() == Some(name) && !sim.slots_dirty() => {
            Some("already remembered")
        }
        _ => None,
    };
    ui.horizontal(|ui| {
        let use_it = ui.add_enabled(
            connected && reason.is_none(),
            egui::Button::new("Use for this machine"),
        );
        let use_it = match reason {
            Some(reason) => use_it.on_disabled_hover_text(reason),
            None => use_it,
        };
        if use_it.clicked() {
            ask(ToolsIntent::UseForMachine);
        }
        if remembered.tools.is_some()
            && ui
                .add_enabled(connected, egui::Button::new("Forget"))
                .clicked()
        {
            ask(ToolsIntent::ForgetForMachine);
        }
    });
}

/// What the run uses of the tools, for [`in_use_line`].
#[derive(Clone, Copy)]
enum InUse<'a> {
    /// No library: the built-in tools.
    BuiltIn,
    /// A library that was never saved.
    Unsaved,
    /// A library file.
    File(&'a str),
}

/// The second line of the MACHINE section: the library the run uses and why, when it is not the remembered one.
fn in_use_line(
    remembered: Option<&str>,
    in_use: InUse<'_>,
    from: Option<ToolsFrom>,
) -> Option<String> {
    let name = match in_use {
        InUse::BuiltIn => return Some("this run uses the built-in tools".to_owned()),
        InUse::File(name) if Some(name) == remembered => return None,
        InUse::File(name) => format!("`{name}`"),
        InUse::Unsaved => "an unsaved library".to_owned(),
    };
    let why = match from {
        Some(ToolsFrom::Flag) => " (from --tools or the scenario)",
        Some(ToolsFrom::Job) => " (from the job)",
        Some(ToolsFrom::Chosen | ToolsFrom::SoFar) => " (chosen)",
        Some(ToolsFrom::Memory) | None => "",
    };
    Some(format!("this run uses {name}{why}"))
}

/// How a slot's tool reads in the drop-down: the number, the size and the name of the library's tool.
fn entry(choices: &[Choice], tool: u32) -> Option<&Choice> {
    choices.iter().find(|choice| choice.number == tool)
}

/// One row per magazine slot: its number (with a dot while it is not what the machine remembers), the tool's silhouette and a
/// drop-down of the library's tools. A tool the library lacks shows "T9 not in library" in the warning colour.
pub(super) fn magazine(
    ui: &mut egui::Ui,
    sim: &Sim,
    tools: &ToolsUi,
    ask: &mut impl FnMut(ToolsIntent),
) {
    let slots = tools.current_slots(sim);
    let editable = ToolsUi::editable(sim);
    let has_library = sim.library.is_some();
    let choices = tool_pick::choices(sim);
    let remembered = sim.machine_tools.as_ref().map(|info| &info.slots);
    let active = sim.change.and_then(|change| change.slot);
    for slot in &slots {
        let dirty = remembered
            .and_then(|slots| slots.iter().find(|held| held.slot == slot.slot))
            .is_some_and(|held| held.tool != slot.tool);
        let found = entry(&choices, slot.tool.0);
        ui.horizontal(|ui| {
            let label = if dirty {
                format!("Slot {} \u{2022}", slot.slot)
            } else {
                format!("Slot {}", slot.slot)
            };
            let colour = if active == Some(slot.slot) {
                theme::ACTIVE
            } else {
                theme::TEXT_SECONDARY
            };
            label_cell(
                ui,
                theme::LABEL_WIDTH,
                theme::coloured(label, colour),
                egui::Sense::hover(),
            );
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(super::picker::SILHOUETTE.x, theme::ROW),
                egui::Sense::hover(),
            );
            if let (Some(choice), true) = (found, has_library) {
                silhouette(
                    ui.painter(),
                    egui::pos2(
                        rect.left(),
                        rect.center().y - super::picker::SILHOUETTE.y / 2.0,
                    ),
                    choice.shape,
                    theme::TEXT,
                );
            }
            let shown = match (found, has_library) {
                (Some(choice), true) => egui::RichText::new(choice.label.clone()),
                (None, true) => theme::coloured(format!("T{} not in library", slot.tool.0), WARN),
                (_, false) => egui::RichText::new(format!("T{}", slot.tool.0)),
            };
            let enabled = editable.is_ok() && has_library;
            let combo = ui
                .add_enabled_ui(enabled, |ui| {
                    egui::ComboBox::from_id_salt(("tools-slot", slot.slot))
                        .width(ui.available_width().max(theme::SPACE_XL * 2.0))
                        .truncate()
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            for choice in &choices {
                                let current = choice.number == slot.tool.0;
                                if option(ui, current, &choice.full).clicked() && !current {
                                    ask(ToolsIntent::Slot(slot.slot, choice.number));
                                }
                            }
                        });
                })
                .response;
            if let Err(reason) = editable {
                combo.on_disabled_hover_text(reason);
            } else if !has_library {
                combo.on_disabled_hover_text("start a library with New");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_line_names_the_library_in_use_and_why_when_it_is_not_the_remembered_one() {
        // The remembered library is in use: nothing to add.
        assert_eq!(
            in_use_line(Some("a"), InUse::File("a"), Some(ToolsFrom::Memory)),
            None
        );
        assert_eq!(
            in_use_line(Some("a"), InUse::File("b"), Some(ToolsFrom::Flag)).as_deref(),
            Some("this run uses `b` (from --tools or the scenario)")
        );
        assert_eq!(
            in_use_line(Some("a"), InUse::File("b"), Some(ToolsFrom::Job)).as_deref(),
            Some("this run uses `b` (from the job)")
        );
        assert_eq!(
            in_use_line(None, InUse::Unsaved, None).as_deref(),
            Some("this run uses an unsaved library")
        );
        // No library at all: the built-in tools, which the "not remembered" line alone does not say.
        assert_eq!(
            in_use_line(Some("a"), InUse::BuiltIn, None).as_deref(),
            Some("this run uses the built-in tools")
        );
    }
}
