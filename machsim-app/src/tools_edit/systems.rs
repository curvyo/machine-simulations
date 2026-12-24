//! The Bevy system that feeds the Tools tab's requests of a frame through its state.

use bevy::prelude::{Res, ResMut, Resource};

use super::{ToolsIntent, ToolsUi};
use crate::model::Sim;

/// The requests of this frame for the Tools tab, filled by keys and egui.
#[derive(Resource, Default, Debug)]
pub struct ToolsIntents(pub Vec<ToolsIntent>);

/// The requests of one frame with what the fields hold first. egui surrenders the focus on the click's frame, so a field that is
/// left by a click on a row or a button asks to commit its text in the same frame as that click, but the list and its buttons
/// are drawn before the form and ask first: the text has to land on the tool it was typed for, and Save has to send it.
#[must_use]
pub fn in_frame_order(intents: Vec<ToolsIntent>) -> Vec<ToolsIntent> {
    let (fields, others): (Vec<_>, Vec<_>) = intents.into_iter().partition(|intent| {
        matches!(
            intent,
            ToolsIntent::Typed(..) | ToolsIntent::Draft(..) | ToolsIntent::Revert(_)
        )
    });
    fields.into_iter().chain(others).collect()
}

/// Runs the requests of this frame through the Tools tab's state and sends what they become.
pub fn apply_tools_intents(
    mut intents: ResMut<ToolsIntents>,
    sim: Res<Sim>,
    outbox: Res<crate::scene::Outbox>,
    mut ui: ResMut<ToolsUi>,
    mut column: ResMut<crate::left_column::LeftColumn>,
    mut main: ResMut<crate::controls::Intents>,
) {
    for message in ui.sync(&sim) {
        // The link only ends with the app.
        drop(outbox.0.send(message));
    }
    for intent in in_frame_order(std::mem::take(&mut intents.0)) {
        // A library that has no name needs one: the Tools tab shows the name field.
        if matches!(intent, ToolsIntent::SaveLibraryThenRetry(_)) {
            column.show(crate::left_column::LeftTab::Tools);
        }
        for message in ui.handle(intent, &sim) {
            drop(outbox.0.send(message));
        }
        if let Some(request) = ui.passthrough {
            main.0.push(request);
        }
    }
}
