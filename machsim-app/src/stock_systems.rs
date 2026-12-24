//! The Bevy systems that read the pointer and the keys into the stock edit and the job's requests (spec hzak, part A).

use bevy::input::ButtonInput;
use bevy::math::Vec2;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use machsim_core::stream::ClientMessage;

use crate::camera::OrbitCamera;
use crate::job_edit::{JobIntent, JobUi};
use crate::model::Sim;
use crate::pad_edit::PadEdit;
use crate::scene::{Outbox, UiHover, ViewRect};
use crate::stock_edit::{JobIntents, NUDGE_MM, Pointer, PointerInput, StockEdit};
use crate::stock_pick::View;

/// The viewport of the 3D view in logical window pixels, if the UI has said where it is.
#[must_use]
pub fn view_of(rect: &ViewRect, pointer: &Pointer, camera: &OrbitCamera) -> Option<View> {
    let (origin, size) = rect.0?;
    let scale = if pointer.scale > 0.0 {
        pointer.scale
    } else {
        1.0
    };
    #[allow(clippy::cast_precision_loss)]
    let (origin, size) = (
        Vec2::new(origin.x as f32, origin.y as f32) / scale,
        Vec2::new(size.x as f32, size.y as f32) / scale,
    );
    (size.x >= 1.0 && size.y >= 1.0).then_some(View {
        camera: *camera,
        origin,
        size,
    })
}

/// Copies the cursor from the window.
pub fn read_pointer(window: Query<&Window, With<PrimaryWindow>>, mut pointer: ResMut<Pointer>) {
    if let Ok(window) = window.single() {
        let now = Pointer {
            position: window.cursor_position(),
            scale: window.scale_factor(),
        };
        if *pointer != now {
            *pointer = now;
        }
    }
}

/// The travel in X and Y from `Hello`.
fn travel_of(sim: &Sim) -> Option<((f64, f64), (f64, f64))> {
    let info = sim.info.as_ref()?;
    Some((*info.travel.first()?, *info.travel.get(1)?))
}

/// Mouse: select, drag and resize the stock block; sends the result as a job edit.
pub fn stock_pointer(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    pointer: Res<Pointer>,
    rect: Res<ViewRect>,
    camera: Res<OrbitCamera>,
    hover: Res<UiHover>,
    sim: Res<Sim>,
    ui: Res<JobUi>,
    pads: Res<PadEdit>,
    mut edit: ResMut<StockEdit>,
    mut intents: ResMut<JobIntents>,
) {
    // A pad has this frame's pointer (the plate lies on the block, so a press on it also hits the block).
    if pads.claims {
        return;
    }
    let (Some(stock), Some(travel), true) = (
        ui.current(&sim).stock,
        travel_of(&sim),
        sim.job_editable().is_ok(),
    ) else {
        if edit.selected || edit.drag.is_some() {
            edit.clear();
        }
        return;
    };
    // Before the UI has said where the 3D view is, nothing can be picked.
    let Some(view) = view_of(&rect, &pointer, &camera) else {
        return;
    };
    let input = PointerInput {
        cursor: pointer.position,
        pressed: buttons.just_pressed(MouseButton::Left),
        held: buttons.pressed(MouseButton::Left),
        released: buttons.just_released(MouseButton::Left),
        alt: keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight),
        over_ui: hover.pointer,
    };
    if let Some(end) = edit.pointer(&view, &stock, travel, &input) {
        let mut values = ui.current(&sim);
        values.stock = Some(end);
        intents.0.push(JobIntent::Commit(values));
    }
}

/// Keys of the Job panel: arrows nudge the selected block, Esc clears, Ctrl+Z, Ctrl+Shift+Z, Ctrl+Y, Ctrl+S.
pub fn job_keys(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    hover: Res<UiHover>,
    sim: Res<Sim>,
    ui: Res<JobUi>,
    picker: Res<crate::tool_pick::ToolPicker>,
    tools: (
        Res<crate::left_column::LeftColumn>,
        Res<crate::tools_edit::ToolsUi>,
        ResMut<crate::tools_edit::ToolsIntents>,
    ),
    mut edit: ResMut<StockEdit>,
    mut pads: ResMut<PadEdit>,
    mut intents: ResMut<JobIntents>,
) {
    let (column, tools_ui, mut tools_intents) = tools;
    let tools_shown = column.shows(&sim, crate::left_column::LeftTab::Tools);
    let now = time.elapsed_secs_f64();
    // Up and Down belong to the tool picker at a hold and while its list is open; Esc closes the list first.
    let picking = sim.hold.is_some() || picker.open;
    let editable = sim.job_editable().is_ok();
    let stock = ui.current(&sim).stock;
    if let (Some(stock), true) = (stock, editable)
        && let Some(due) = edit.arrows_due(now, &stock)
    {
        let mut values = ui.current(&sim);
        values.stock = Some(due);
        intents.0.push(JobIntent::Commit(values));
    }
    if hover.keyboard {
        return;
    }
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    for key in keys.get_just_pressed() {
        // The Tools tab has its own keys; they act on the library (spec a9j7, UX notes "Keyboard").
        if tools_shown && let Some(intent) = tools_key(*key, (ctrl, shift), &tools_ui, picking) {
            tools_intents.0.push(intent);
            if *key != KeyCode::Escape {
                continue;
            }
        }
        match (key, ctrl, shift) {
            (KeyCode::KeyZ, true, false) => intents.0.push(JobIntent::Undo),
            (KeyCode::KeyZ, true, true) | (KeyCode::KeyY, true, _) => {
                intents.0.push(JobIntent::Redo);
            }
            (KeyCode::KeyS, true, _) if alt => {
                intents
                    .0
                    .push(JobIntent::Setup(crate::setup_save::SetupIntent::Open));
            }
            (KeyCode::KeyS, true, false) => intents.0.push(JobIntent::Save),
            (KeyCode::KeyS, true, true) => intents.0.push(JobIntent::SaveAs),
            (KeyCode::Escape, ..) if picker.open => {}
            (KeyCode::Escape, ..) => {
                intents
                    .0
                    .push(JobIntent::Setup(crate::setup_save::SetupIntent::Cancel));
                escape(&ui, &mut edit, &mut pads, &mut intents);
            }
            (KeyCode::ArrowUp | KeyCode::ArrowDown, false, _) if picking => {}
            (arrow, false, _) if edit.selected && editable => {
                let step = if shift { 10.0 * NUDGE_MM } else { NUDGE_MM };
                let (dx, dy) = match arrow {
                    KeyCode::ArrowLeft => (-step, 0.0),
                    KeyCode::ArrowRight => (step, 0.0),
                    KeyCode::ArrowUp => (0.0, step),
                    KeyCode::ArrowDown => (0.0, -step),
                    _ => continue,
                };
                if let Some(stock) = stock {
                    edit.arrow(dx, dy, now, &stock);
                }
            }
            _ => {}
        }
    }
}

/// The Tools tab's request for a key, if the key means one there.
fn tools_key(
    key: KeyCode,
    (ctrl, shift): (bool, bool),
    ui: &crate::tools_edit::ToolsUi,
    picking: bool,
) -> Option<crate::tools_edit::ToolsIntent> {
    use crate::tools_edit::ToolsIntent as T;
    Some(match (key, ctrl, shift) {
        (KeyCode::KeyZ, true, false) => T::Undo,
        (KeyCode::KeyZ, true, true) | (KeyCode::KeyY, true, _) => T::Redo,
        (KeyCode::KeyS, true, false) => T::Save,
        (KeyCode::KeyS, true, true) => T::SaveAs,
        (KeyCode::KeyD, true, _) => T::Copy,
        (KeyCode::Insert, false, _) => T::Add,
        (KeyCode::Delete, false, _) => T::Remove,
        (KeyCode::ArrowUp, false, _) if !picking => T::MoveSelection(-1),
        (KeyCode::ArrowDown, false, _) if !picking => T::MoveSelection(1),
        (KeyCode::Escape, ..) if ui.discard.is_some() => T::CancelDiscard,
        (KeyCode::Escape, ..) if ui.save_as.is_some() || ui.replace.is_some() => T::CancelSave,
        (KeyCode::Escape, ..) => T::ClearSelection,
        _ => return None,
    })
}

/// Esc answers the question being asked first, then the drag, then the selection.
fn escape(ui: &JobUi, edit: &mut StockEdit, pads: &mut PadEdit, intents: &mut JobIntents) {
    if ui.discard.is_some() {
        intents.0.push(JobIntent::CancelDiscard);
    } else if ui.save_as.is_some() || ui.replace.is_some() {
        intents.0.push(JobIntent::CancelSave);
    } else {
        edit.nudger.clear();
        edit.escape();
        pads.escape();
    }
}

/// Runs the requests of this frame through the Job panel's state and sends what they become.
pub fn apply_job_intents(
    mut intents: ResMut<JobIntents>,
    sim: Res<Sim>,
    outbox: Res<Outbox>,
    mut ui: ResMut<JobUi>,
    mut tools: ResMut<crate::tools_edit::ToolsUi>,
    mut tools_intents: ResMut<crate::tools_edit::ToolsIntents>,
) {
    ui.sync(&sim);
    for intent in std::mem::take(&mut intents.0) {
        // The Tools tab asks through the same closure as the Job tab; its requests go to its own state.
        if let JobIntent::Tools(request) = intent {
            tools_intents.0.push(request);
            continue;
        }
        for message in ui.handle(intent, &sim) {
            // What a refusal for an unsaved library asks to repeat once the library is saved.
            if matches!(
                message,
                ClientMessage::SaveJob { .. } | ClientMessage::SaveSetup { .. }
            ) {
                tools.last_save_request = Some(message.clone());
            }
            // The link only ends with the app.
            drop(outbox.0.send(message));
        }
    }
}
