//! The header of the Tools tab's library (spec a9j7): the library choice, New, Save and Save as, and the inline rows they ask:
//! Discard changes?, Replace?, the name to save under.

use bevy_egui::egui;

use super::icons::{self, Icon, Look};
use super::theme::{self, ERROR, WARN};
use super::widgets::option;
use crate::model::{Connection, Sim};
use crate::tools_edit::{self, ToolsIntent, ToolsUi};

/// The library choice with New, Save and Save as.
pub(super) fn header(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(ToolsIntent)) {
    let editable = ToolsUi::editable(sim);
    let connected = sim.connection == Connection::Connected && sim.library.is_some();
    let dirty = sim.library_dirty();
    ui.horizontal(|ui| {
        let width_of = |text: &str| {
            ui.painter()
                .layout_no_wrap(text.to_owned(), theme::font_body(), theme::TEXT)
                .size()
                .x
                + 2.0 * ui.spacing().button_padding.x
        };
        let buttons = width_of("Save") + width_of("Save as") + theme::ICON_BUTTON;
        let width = (ui.available_width() - buttons - theme::SPACE_XL).max(theme::SPACE_XL * 2.0);
        let choice = ui
            .add_enabled_ui(editable.is_ok(), |ui| {
                egui::ComboBox::from_id_salt("tools-choice")
                    .width(width)
                    .truncate()
                    .selected_text(egui::RichText::new(tools_edit::choice_title(sim)).strong())
                    .show_ui(ui, |ui| {
                        for name in sim.info.iter().flat_map(|info| &info.available.tools) {
                            let current =
                                sim.library.as_ref().and_then(|l| l.name.as_deref()) == Some(name);
                            if option(ui, current, name).clicked() && !current {
                                ask(ToolsIntent::Load(name.clone()));
                            }
                        }
                    });
            })
            .response;
        if let Err(reason) = editable {
            choice.on_disabled_hover_text(reason);
        }
        if icons::button(ui, Icon::New, "New library", Look::Plain, editable).clicked() {
            ask(ToolsIntent::New);
        }
        let save = ui
            .add_enabled(connected && dirty, egui::Button::new("Save"))
            .on_hover_text("Save (Ctrl+S)");
        if save.clicked() {
            ask(ToolsIntent::Save);
        }
        let save_as = ui
            .add_enabled(connected, egui::Button::new("Save as"))
            .on_hover_text("Save as (Ctrl+Shift+S)");
        if save_as.clicked() {
            ask(ToolsIntent::SaveAs);
        }
    });
    if let Err(reason) = editable
        && sim.connection == Connection::Connected
    {
        ui.add_space(theme::SPACE_XS);
        ui.label(theme::secondary(reason));
    }
}

/// The question "Discard changes?" with its two buttons; nothing while it is not asked.
pub(super) fn discard_row(ui: &mut egui::Ui, tools: &ToolsUi, ask: &mut impl FnMut(ToolsIntent)) {
    if tools.discard.is_none() {
        return;
    }
    ui.horizontal(|ui| {
        ui.label("Discard changes?");
        if ui.button("Discard").clicked() {
            ask(ToolsIntent::Discard);
        }
        if ui.button("Cancel").clicked() {
            ask(ToolsIntent::CancelDiscard);
        }
    });
}

/// The rows under the header: Discard changes?, Replace? or the name field, and the answer's error.
pub(super) fn questions(
    ui: &mut egui::Ui,
    sim: &Sim,
    tools: &mut ToolsUi,
    ask: &mut impl FnMut(ToolsIntent),
) {
    discard_row(ui, tools, ask);
    if let Some(name) = tools.replace.clone() {
        ui.horizontal(|ui| {
            ui.label(format!("Replace `{name}`?"));
            if ui.button("Replace").clicked() {
                ask(ToolsIntent::ConfirmReplace);
            }
            if ui.button("Cancel").clicked() {
                ask(ToolsIntent::CancelSave);
            }
        });
    } else if tools.save_as.is_some() {
        name_row(ui, sim, tools, ask);
    }
    if let Some(error) = &sim.save_error
        && tools.save_as.is_none()
        && tools.replace.is_none()
        && !error.starts_with("the tool library has")
        && sim.library.is_some()
    {
        ui.label(theme::coloured(error, ERROR));
    }
}

/// The inline name field of Save as: Enter saves, Esc cancels, the rule shows only while the text breaks it.
fn name_row(ui: &mut egui::Ui, sim: &Sim, tools: &mut ToolsUi, ask: &mut impl FnMut(ToolsIntent)) {
    let focus = std::mem::take(&mut tools.name_focus);
    let Some(text) = &mut tools.save_as else {
        return;
    };
    ui.horizontal(|ui| {
        // The two buttons keep their room (and the field's own margin); the field takes the rest.
        let width_of = |word: &str| {
            ui.painter()
                .layout_no_wrap(word.to_owned(), theme::font_body(), theme::TEXT)
                .size()
                .x
                + 2.0 * ui.spacing().button_padding.x
        };
        let buttons = width_of("Save") + width_of("Cancel") + 5.0 * theme::SPACE_S;
        let response = ui.add(
            egui::TextEdit::singleline(text)
                .hint_text("name")
                .desired_width((ui.available_width() - buttons).max(theme::SAVE_NAME_RESERVE)),
        );
        // Only when the field opens: a field that takes the focus back every frame is a trap.
        if focus {
            response.request_focus();
        }
        if response.lost_focus() {
            if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                ask(ToolsIntent::CancelSave);
            } else if ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                ask(ToolsIntent::SaveNamed(text.clone()));
            }
        }
        if ui.button("Save").clicked() {
            ask(ToolsIntent::SaveNamed(text.clone()));
        }
        if ui.button("Cancel").clicked() {
            ask(ToolsIntent::CancelSave);
        }
    });
    if let Some(rule) = &tools.name_error {
        ui.label(theme::coloured(format!("a library name is {rule}"), ERROR));
    }
    // A machine that can remember (a mill) offers to remember the library in the same click (spec a9j7 criterion 33).
    if sim.machine_tools.is_some() {
        let mut ticked = tools.ticked.0;
        if ui.checkbox(&mut ticked, "Use for this machine").changed() {
            ask(ToolsIntent::Tick(ticked));
        }
    }
}

/// Whether the answer `Error save` is the refusal for an unsaved library, which has its own line with a button.
#[must_use]
pub(super) fn is_refusal(text: &str) -> bool {
    text.starts_with("the tool library has unsaved changes")
}

/// The Job tab's line when Save job or Save setup was refused for an unsaved library, with the button that saves it first.
pub(super) fn refusal(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(ToolsIntent)) {
    let refused = sim.save_error.as_deref().is_some_and(is_refusal);
    if !refused {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::coloured(
            "The tool library has unsaved changes",
            WARN,
        ));
        if ui.button("Save library").clicked() {
            ask(ToolsIntent::SaveLibraryThenRetry(None));
        }
    });
}
