//! The scene logic: stream events into the folded state, the machine's moving parts, keys, mouse
//! and requests. Nothing here draws; `visuals` and `ui` add what a window needs.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender};

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use machsim_core::stream::ClientMessage;

use crate::camera::{Drag, DragState, OrbitCamera};
use crate::controls::{Intent, Intents, PanelShown, key_intent, messages};
use crate::model::{Sim, Trail};
use crate::net::NetEvent;

/// Pixels of a smooth-scroll wheel that count as one line.
const PIXELS_PER_LINE: f32 = 40.0;

/// The base and table; never moves.
#[derive(Component)]
pub struct Base;
/// The bridge: moves with Y.
#[derive(Component)]
pub struct Bridge;
/// The carriage on the bridge: moves with X.
#[derive(Component)]
pub struct Carriage;
/// The spindle head on the carriage: moves with Z.
#[derive(Component)]
pub struct Head;
/// The tool on the head; its origin is the tool tip.
#[derive(Component)]
pub struct Tool;

/// Where the moving parts are, in scene coordinates (mm), for a tool position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The bridge moves with Y.
    pub bridge: Vec3,
    /// The carriage rides on the bridge and moves with X.
    pub carriage: Vec3,
    /// The spindle head rides on the carriage and moves with Z.
    pub head: Vec3,
    /// The tool tip: the tool hangs on the head and its origin is the tip.
    pub tool_tip: Vec3,
}

/// The parts for a machine position (Z up, one unit is 1 mm); the base never moves.
#[must_use]
pub fn placement(position: Vec3) -> Placement {
    Placement {
        bridge: Vec3::new(0.0, position.y, 0.0),
        carriage: Vec3::new(position.x, position.y, 0.0),
        head: position,
        tool_tip: position,
    }
}

/// Events from the link, to be folded into [`Sim`].
#[derive(Resource)]
pub struct Inbox(pub Mutex<Receiver<NetEvent>>);

/// Controls to the server.
#[derive(Resource)]
pub struct Outbox(pub Sender<ClientMessage>);

/// What egui says about the pointer and keyboard, set by the UI each frame.
#[derive(Resource, Default, Debug)]
pub struct UiHover {
    /// The pointer is over a panel or a widget uses it.
    pub pointer: bool,
    /// A text field has the keyboard.
    pub keyboard: bool,
}

/// Width over height of the 3D viewport.
#[derive(Resource, Debug)]
pub struct ViewAspect(pub f32);

/// The corners of the travel box in mm, once `Hello` has said them.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct TravelBox(pub Option<(Vec3, Vec3)>);

/// The camera entity the orbit camera drives.
#[derive(Component)]
pub struct MainCamera;

/// The logic of the scene as a plugin.
pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Trail>()
            .init_resource::<Intents>()
            .init_resource::<UiHover>()
            .init_resource::<DragState>()
            .init_resource::<OrbitCamera>()
            .init_resource::<TravelBox>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .insert_resource(PanelShown(true))
            .insert_resource(ViewAspect(16.0 / 10.0))
            .add_systems(Startup, spawn_machine)
            .add_systems(
                Update,
                (
                    drain_inbox,
                    place_parts,
                    reframe_on_hello,
                    keys_to_intents,
                    camera_input,
                    apply_intents,
                    apply_camera,
                )
                    .chain(),
            );
    }
}

fn spawn_machine(mut commands: Commands) {
    commands.spawn((Base, Transform::default(), Visibility::default()));
    commands
        .spawn((Bridge, Transform::default(), Visibility::default()))
        .with_children(|bridge| {
            bridge
                .spawn((Carriage, Transform::default(), Visibility::default()))
                .with_children(|carriage| {
                    carriage
                        .spawn((Head, Transform::default(), Visibility::default()))
                        .with_children(|head| {
                            head.spawn((Tool, Transform::default(), Visibility::default()));
                        });
                });
        });
}

fn drain_inbox(inbox: Res<Inbox>, mut sim: ResMut<Sim>, mut trail: ResMut<Trail>) {
    // A poisoned lock only means a panic elsewhere; the receiver is still good.
    let receiver = inbox
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    while let Ok(event) = receiver.try_recv() {
        sim.apply(event, &mut trail);
    }
}

/// Y moves the bridge, X the carriage on it, Z the head on that; the tool tip is the head's origin.
fn place_parts(
    sim: Res<Sim>,
    mut bridge: Single<&mut Transform, (With<Bridge>, Without<Carriage>, Without<Head>)>,
    mut carriage: Single<&mut Transform, (With<Carriage>, Without<Bridge>, Without<Head>)>,
    mut head: Single<&mut Transform, (With<Head>, Without<Bridge>, Without<Carriage>)>,
) {
    // Each part is a child of the one before it, so its local offset is the difference.
    let at = placement(sim.position);
    bridge.translation = at.bridge;
    carriage.translation = at.carriage - at.bridge;
    head.translation = at.head - at.carriage;
}

/// The travel box and the camera framing follow every new `Hello`.
#[allow(clippy::cast_possible_truncation)]
fn reframe_on_hello(
    sim: Res<Sim>,
    aspect: Res<ViewAspect>,
    mut travel: ResMut<TravelBox>,
    mut camera: ResMut<OrbitCamera>,
    mut seen: Local<u32>,
) {
    if *seen == sim.hello_serial {
        return;
    }
    *seen = sim.hello_serial;
    let Some(info) = &sim.info else { return };
    let axis = |index: usize| info.travel.get(index).copied().unwrap_or((0.0, 0.0));
    let (x, y, z) = (axis(0), axis(1), axis(2));
    let min = Vec3::new(x.0 as f32, y.0 as f32, z.0 as f32);
    let max = Vec3::new(x.1 as f32, y.1 as f32, z.1 as f32);
    travel.0 = Some((min, max));
    camera.frame(min, max, aspect.0);
}

fn keys_to_intents(
    keys: Res<ButtonInput<KeyCode>>,
    hover: Res<UiHover>,
    mut intents: ResMut<Intents>,
) {
    if hover.keyboard {
        return;
    }
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    intents.0.extend(
        keys.get_just_pressed()
            .filter_map(|key| key_intent(*key, shift)),
    );
}

fn camera_input(
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    hover: Res<UiHover>,
    mut drag: ResMut<DragState>,
    mut camera: ResMut<OrbitCamera>,
) {
    for (button, kind) in [
        (MouseButton::Left, Drag::Orbit),
        (MouseButton::Right, Drag::Pan),
        (MouseButton::Middle, Drag::Pan),
    ] {
        if buttons.just_pressed(button) {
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
}

fn apply_intents(
    mut intents: ResMut<Intents>,
    sim: Res<Sim>,
    outbox: Res<Outbox>,
    travel: Res<TravelBox>,
    aspect: Res<ViewAspect>,
    mut trail: ResMut<Trail>,
    mut panel: ResMut<PanelShown>,
    mut camera: ResMut<OrbitCamera>,
) {
    for intent in intents.0.drain(..) {
        match intent {
            Intent::ToggleTrail => trail.visible = !trail.visible,
            Intent::TogglePanel => panel.0 = !panel.0,
            Intent::Frame => {
                if let Some((min, max)) = travel.0 {
                    camera.frame(min, max, aspect.0);
                }
            }
            Intent::View(view) => camera.view(view),
            other => {
                for message in messages(&sim, other) {
                    // The link only ends with the app.
                    drop(outbox.0.send(message));
                }
            }
        }
    }
}

fn apply_camera(orbit: Res<OrbitCamera>, mut camera: Query<&mut Transform, With<MainCamera>>) {
    for mut transform in &mut camera {
        *transform = orbit.transform();
    }
}
