//! The keys and the mouse of the 3D view: keys become intents, drags move the camera.

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;

use crate::camera::{Drag, DragState, OrbitCamera};
use crate::controls::{Intent, Intents, key_intent};
use crate::framing::Framing;
use crate::pad_edit::PadEdit;
use crate::scene::{PIXELS_PER_LINE, UiHover};
use crate::stock_edit::StockEdit;

pub(crate) fn keys_to_intents(
    keys: Res<ButtonInput<KeyCode>>,
    hover: Res<UiHover>,
    edit: Res<StockEdit>,
    sim: Res<crate::model::Sim>,
    picker: Res<crate::tool_pick::ToolPicker>,
    start: Res<crate::start_screen::StartScreen>,
    mut intents: ResMut<Intents>,
) {
    // Ctrl keys belong to the Job panel (undo, save); the arrows nudge the selected stock instead of seeking.
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if ctrl && keys.just_pressed(KeyCode::KeyO) {
        intents.0.push(Intent::ToggleStart);
    }
    if hover.keyboard || ctrl {
        return;
    }
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    // While the start screen or a card is shown no view key acts: Enter belongs to it, `Shift+L` shows the log.
    // (The card of `--socket` that waits for a server nobody started has nothing to act on and covers nothing.)
    let covered = start.shown
        || crate::server_state::card(&sim)
            .is_some_and(|card| card != crate::server_state::Card::NoServer { can_start: false });
    intents.0.extend(
        keys.get_just_pressed()
            // At a hold and with the tool list open the digit keys choose a tool, not a view.
            .filter(|key| !(sim.hold.is_some() || picker.open) || !is_digit(**key))
            .filter(|key| {
                !(edit.selected
                    && matches!(
                        key,
                        KeyCode::ArrowLeft
                            | KeyCode::ArrowRight
                            | KeyCode::ArrowUp
                            | KeyCode::ArrowDown
                    ))
            })
            .filter_map(|key| key_intent(*key, shift))
            .filter(|intent| {
                !covered || matches!(intent, Intent::ServerPrimary | Intent::ToggleLog)
            }),
    );
}

pub(crate) fn camera_input(
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    hover: Res<UiHover>,
    (edit, pads): (Res<StockEdit>, Res<PadEdit>),
    mut drag: ResMut<DragState>,
    mut camera: ResMut<OrbitCamera>,
    mut framing: ResMut<Framing>,
) {
    let before = *camera;
    for (button, kind) in [
        (MouseButton::Left, Drag::Orbit),
        (MouseButton::Right, Drag::Pan),
        (MouseButton::Middle, Drag::Pan),
    ] {
        // A press that grabbed the selected stock moves the stock, not the camera.
        if buttons.just_pressed(button)
            && !(button == MouseButton::Left && (edit.drag.is_some() || pads.drag.is_some()))
        {
            drag.press(kind, hover.pointer);
        }
        if buttons.just_released(button) {
            drag.release(kind);
        }
    }
    drag.motion(&mut camera, motion.delta.x, motion.delta.y);
    if scroll.delta.y != 0.0 && !hover.pointer {
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / PIXELS_PER_LINE,
        };
        camera.zoom(lines);
    }
    // Moving the camera by hand ends following the work.
    if *camera != before && *framing != Framing::Free {
        *framing = Framing::Free;
    }
}

/// The digit keys of the top row.
fn is_digit(key: KeyCode) -> bool {
    matches!(
        key,
        KeyCode::Digit0
            | KeyCode::Digit1
            | KeyCode::Digit2
            | KeyCode::Digit3
            | KeyCode::Digit4
            | KeyCode::Digit5
            | KeyCode::Digit6
            | KeyCode::Digit7
            | KeyCode::Digit8
            | KeyCode::Digit9
    )
}
