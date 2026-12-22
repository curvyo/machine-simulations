//! Selecting and dragging the stock block: the state of the pointer and arrow keys, and the systems that feed it
//! (spec hzak, part A). The geometry is `stock_pick`; what a committed edit means is `job_edit`.

use bevy::input::ButtonInput;
use bevy::math::Vec2;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use machsim_core::job::StockValues;
use machsim_core::stream::ClientMessage;

use crate::camera::OrbitCamera;
use crate::job_edit::{JobIntent, JobUi};
use crate::model::Sim;
use crate::pad_edit::PadEdit;
use crate::scene::{Outbox, UiHover, ViewRect};
use crate::stock_pick::{
    CLICK_PX, DragKind, Guide, Hit, Limits, SNAP_PX, View, drag, hit_test, nudge,
};

/// Arrow presses this close together are one edit.
pub const NUDGE_BURST_S: f64 = 0.3;
/// One arrow press moves the block this far (mm); with Shift ten times as far.
pub const NUDGE_MM: f64 = 1.0;

/// The pointer in logical window pixels, as the window says it.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub struct Pointer {
    /// Where the cursor is; `None` outside the window.
    pub position: Option<Vec2>,
    /// Physical pixels per logical pixel.
    pub scale: f32,
}

/// What the pointer did this frame: the left button's three edges and two modifiers are facts of their own.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointerInput {
    /// The cursor, if inside the window.
    pub cursor: Option<Vec2>,
    /// The left button went down.
    pub pressed: bool,
    /// The left button is down.
    pub held: bool,
    /// The left button went up.
    pub released: bool,
    /// Alt is held: no snapping.
    pub alt: bool,
    /// A panel or a widget has the pointer.
    pub over_ui: bool,
}

/// A press that is a click if the pointer does not move far before the button goes up.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Press {
    cursor: Vec2,
    on_body: bool,
}

/// A drag of the selected block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActiveDrag {
    /// What was grabbed.
    pub kind: DragKind,
    /// The block when the drag began.
    pub start: StockValues,
    /// Where the pointer met the block's top plane (machine mm).
    pub grab: Vec2,
    /// Where the cursor was on the screen at the press.
    pub press: Vec2,
    /// The cursor has gone farther than a click allows: from then on the block follows it.
    pub moved: bool,
}

/// Arrow presses collected until the burst ends.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Nudger {
    delta: (f64, f64),
    last: f64,
}

impl Nudger {
    /// An arrow press moving the block by `(dx, dy)` mm at time `now` (seconds).
    pub fn press(&mut self, dx: f64, dy: f64, now: f64) {
        self.delta = (self.delta.0 + dx, self.delta.1 + dy);
        self.last = now;
    }

    /// The movement collected so far.
    #[must_use]
    pub fn pending(&self) -> Option<(f64, f64)> {
        (self.delta != (0.0, 0.0)).then_some(self.delta)
    }

    /// The whole movement once no press came for [`NUDGE_BURST_S`]; it starts over.
    pub fn take_due(&mut self, now: f64) -> Option<(f64, f64)> {
        let due = self.pending().filter(|_| now - self.last >= NUDGE_BURST_S);
        if due.is_some() {
            self.delta = (0.0, 0.0);
        }
        due
    }

    fn clear(&mut self) {
        self.delta = (0.0, 0.0);
    }
}

/// Selection, drag and arrow-key state of the stock block.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct StockEdit {
    /// The block is selected: it shows handles and can be dragged.
    pub selected: bool,
    /// The drag in progress.
    pub drag: Option<ActiveDrag>,
    /// The block as the drag or the arrow presses would leave it, drawn translucent until the server answers.
    pub ghost: Option<StockValues>,
    /// The lines the drag snapped to.
    pub guides: Vec<Guide>,
    /// What was grabbed, for the dimension label.
    pub label: Option<DragKind>,
    press: Option<Press>,
    /// Arrow presses not yet sent.
    pub nudger: Nudger,
}

impl StockEdit {
    /// Ends everything in progress and clears the selection.
    pub fn clear(&mut self) {
        *self = StockEdit::default();
    }

    fn end_drag(&mut self) {
        self.drag = None;
        self.ghost = None;
        self.guides.clear();
        self.label = None;
    }

    /// Esc: cancels a drag, else clears the selection.
    pub fn escape(&mut self) {
        if self.drag.is_some() {
            self.end_drag();
        } else {
            self.clear();
        }
    }

    /// One frame of the pointer over `stock`. Returns the block to send when a drag was released.
    pub fn pointer(
        &mut self,
        view: &View,
        stock: &StockValues,
        travel: ((f64, f64), (f64, f64)),
        input: &PointerInput,
    ) -> Option<StockValues> {
        if input.pressed && !input.over_ui {
            self.press_at(view, stock, input);
        }
        if let Some(active) = self.drag {
            if input.released {
                let end = self.ghost.filter(|ghost| *ghost != active.start);
                self.end_drag();
                return end;
            }
            if input.held {
                self.follow(view, active, travel, input);
            }
        } else if input.released
            && let Some(press) = self.press.take()
        {
            let moved = input
                .cursor
                .is_none_or(|cursor| cursor.distance(press.cursor) > CLICK_PX);
            if !moved {
                self.selected = press.on_body;
            }
        }
        None
    }

    #[allow(clippy::cast_possible_truncation)]
    fn press_at(&mut self, view: &View, stock: &StockValues, input: &PointerInput) {
        let Some(cursor) = input.cursor else { return };
        let hit = hit_test(view, stock, cursor, self.selected);
        let grab = view.on_plane(cursor, stock.top_z.0 as f32);
        if let (true, Some(hit), Some(grab)) = (self.selected, hit, grab) {
            let kind = match hit {
                Hit::Body => DragKind::Move,
                Hit::Handle(handle) => DragKind::Resize(handle),
            };
            self.drag = Some(ActiveDrag {
                kind,
                start: *stock,
                grab,
                press: cursor,
                moved: false,
            });
            self.press = None;
        } else {
            self.press = Some(Press {
                cursor,
                on_body: hit == Some(Hit::Body),
            });
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn follow(
        &mut self,
        view: &View,
        mut active: ActiveDrag,
        travel: ((f64, f64), (f64, f64)),
        input: &PointerInput,
    ) {
        let Some(cursor) = input.cursor else { return };
        // A press that has not left the click radius is a click: it moves nothing, not even onto a snap line.
        if !active.moved && cursor.distance(active.press) <= CLICK_PX {
            return;
        }
        active.moved = true;
        self.drag = Some(active);
        let top = active.start.top_z.0 as f32;
        let Some(at) = view.on_plane(cursor, top) else {
            return;
        };
        let middle = bevy::math::Vec3::new(
            (active.start.x.0 + active.start.length.0 / 2.0) as f32,
            (active.start.y.0 + active.start.width.0 / 2.0) as f32,
            top,
        );
        let limits = Limits {
            x: travel.0,
            y: travel.1,
            threshold: f64::from(SNAP_PX * view.mm_per_px(middle)),
            snap: !input.alt,
        };
        let delta = (
            f64::from(at.x - active.grab.x),
            f64::from(at.y - active.grab.y),
        );
        let dragged = drag(&active.start, active.kind, delta, &limits);
        self.ghost = Some(micrometres(dragged.stock));
        self.guides = dragged.guides;
        self.label = Some(active.kind);
    }

    /// An arrow press at `now` seconds; the block follows as a ghost until the burst ends.
    pub fn arrow(&mut self, dx: f64, dy: f64, now: f64, stock: &StockValues) {
        self.nudger.press(dx, dy, now);
        if let Some((x, y)) = self.nudger.pending() {
            self.ghost = Some(nudge(stock, x, y));
        }
    }

    /// The block to send once a burst of arrow presses is over.
    pub fn arrows_due(&mut self, now: f64, stock: &StockValues) -> Option<StockValues> {
        let (x, y) = self.nudger.take_due(now)?;
        self.ghost = None;
        Some(nudge(stock, x, y))
    }
}

/// The block with its position and size in whole micrometres: the screen gives f32 noise (73.40000152587891), a job
/// and its file carry the value that was meant (73.4), which is what the fields show.
fn micrometres(mut stock: StockValues) -> StockValues {
    for value in [
        &mut stock.x,
        &mut stock.y,
        &mut stock.length,
        &mut stock.width,
    ] {
        value.0 = (value.0 * 1000.0).round() / 1000.0;
    }
    stock
}

/// The requests of this frame for the Job panel, filled by keys, drags and egui.
#[derive(Resource, Default, Debug)]
pub struct JobIntents(pub Vec<JobIntent>);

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
