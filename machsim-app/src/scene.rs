//! The scene logic: stream events into the folded state, the machine's moving parts, keys, mouse
//! and requests. Nothing here draws; `visuals` and `ui` add what a window needs.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender};

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use machsim_core::stream::{ClientMessage, ServerMessage};

use machsim_core::stock::CellRect;

use crate::camera::View;
use crate::camera::{DragState, OrbitCamera};
use crate::controls::{Intent, Intents, PanelShown, messages};
use crate::cutter::{Holder, spin_rate};
use crate::framing::{Framing, with_cutter, with_point, work_box};
use crate::gcode_panel::{GcodePanel, follow_gcode};
use crate::job_edit::{JobIntent, JobUi};
use crate::left_column::{LeftColumn, LeftTab};
use crate::machine_shape::{MachineShape, ShapeInput, TableBox};
use crate::model::{Connection, Sim, Trail};
use crate::net::NetEvent;
use crate::pad_edit::{PadEdit, pad_pointer};
use crate::pads::sync_probes;
use crate::rack::{highlight_rack, sync_rack};
use crate::scene_input::{camera_input, keys_to_intents};
use crate::stock::StockView;
use crate::stock_edit::{
    JobIntents, Pointer, StockEdit, apply_job_intents, job_keys, read_pointer, stock_pointer,
};
use crate::stock_mesh::{SideMesh, TopMesh, touches_border};
use crate::tool_shape::SHANK;
use crate::tool_shape::{ShownTool, current_detail, current_tool};

/// Pixels of a smooth-scroll wheel that count as one line.
pub(crate) const PIXELS_PER_LINE: f32 = 40.0;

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
/// The tool on the head; its origin is the tool tip. It turns about Z while the spindle runs, with the collet and the
/// nut drawn on it.
#[derive(Component)]
pub struct Tool;

/// Whether the machine frame (gantry, carriage, Z plate and spindle body) is drawn; off by default (issue 32, `M`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameShown(pub bool);

/// The stock block on the table, in machine coordinates (its meshes are children; hidden without a stock).
#[derive(Component)]
pub struct StockBlock;

/// The stock's mesh data as the scene keeps it; `visuals` copies it into Bevy meshes when `revision` changes.
#[derive(Resource, Default, Debug)]
pub struct StockGeometry {
    /// The top surface.
    pub top: Option<TopMesh>,
    /// The sides and the bottom.
    pub sides: Option<SideMesh>,
    /// Raised whenever the data changes.
    pub revision: u64,
    /// Raised whenever the top mesh is built anew (a new grid): its chunks are made anew too.
    pub generation: u64,
    /// The top vertices written by the last change (positions, colours or normals).
    pub last_written: CellRect,
}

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

/// The part of the window between the panels, in physical pixels (position, size); the 3D view draws only there.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct ViewRect(pub Option<(UVec2, UVec2)>);

/// Width over height of the 3D viewport.
#[derive(Resource, Debug)]
pub struct ViewAspect(pub f32);

/// The corners of the travel box in mm, once `Hello` has said them.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct TravelBox(pub Option<(Vec3, Vec3)>);

/// The machine's parts for the current `Hello`; `visuals` draws them.
#[derive(Resource, Default, Debug)]
pub struct Machine(pub Option<MachineShape>);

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
            .init_resource::<Machine>()
            .init_resource::<Framing>()
            .init_resource::<ViewRect>()
            .init_resource::<StockView>()
            .init_resource::<StockGeometry>()
            .init_resource::<crate::laser_view::LaserView>()
            .init_resource::<ShownTool>()
            .init_resource::<FrameShown>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<GcodePanel>()
            .init_resource::<Pointer>()
            .init_resource::<StockEdit>()
            .init_resource::<PadEdit>()
            .init_resource::<JobIntents>()
            .init_resource::<JobUi>()
            .init_resource::<crate::tools_edit::ToolsUi>()
            .init_resource::<crate::tools_edit::ToolsIntents>()
            .init_resource::<crate::tool_preview::ToolPreview>()
            .init_resource::<crate::tool_pick::ToolPicker>()
            .init_resource::<crate::ui::strip::StripState>()
            .init_resource::<crate::start_screen::StartScreen>()
            .insert_resource(PanelShown(true))
            .insert_resource(LeftColumn::default())
            .insert_resource(ViewAspect(16.0 / 10.0))
            .add_systems(Startup, spawn_machine)
            .add_systems(
                Update,
                (
                    (
                        drain_inbox,
                        follow_gcode,
                        sync_rack,
                        highlight_rack,
                        follow_stock,
                        crate::tool_preview::update,
                        follow_tool,
                        sync_probes,
                        place_parts,
                        hang_tool,
                        spin_tool,
                        shape_on_hello,
                    )
                        .chain(),
                    (
                        read_pointer,
                        job_keys,
                        pad_pointer,
                        stock_pointer,
                        keys_to_intents,
                        crate::tool_pick::picker_keys,
                        camera_input,
                        apply_intents,
                        apply_job_intents,
                        crate::tools_edit::apply_tools_intents,
                        follow_work,
                        show_stock,
                        apply_camera,
                    )
                        .chain(),
                )
                    .chain(),
            );
    }
}

fn spawn_machine(mut commands: Commands) {
    commands.spawn((Base, Transform::default(), Visibility::default()));
    commands.spawn((StockBlock, Transform::default(), Visibility::Hidden));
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

pub(crate) fn drain_inbox(
    inbox: Res<Inbox>,
    mut sim: ResMut<Sim>,
    mut trail: ResMut<Trail>,
    mut stock: ResMut<StockView>,
    mut laser: ResMut<crate::laser_view::LaserView>,
) {
    // A poisoned lock only means a panic elsewhere; the receiver is still good.
    let receiver = inbox
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    while let Ok(event) = receiver.try_recv() {
        let supported = !matches!(sim.connection, Connection::Unsupported { .. });
        let position =
            supported && matches!(&event, NetEvent::Message(ServerMessage::Position { .. }));
        if let NetEvent::Message(message) = &event
            && supported
        {
            stock.apply(message);
            laser.apply(message);
        }
        sim.apply(event, &mut trail);
        if position {
            laser.follow(&sim);
        }
    }
}

/// Once per frame: the mesh data follows every stock change that arrived since the last frame.
fn follow_stock(mut view: ResMut<StockView>, mut geometry: ResMut<StockGeometry>) {
    let view = &mut *view;
    if !view.drawn {
        // A laser's sheet is drawn from its dose map (`sheet_draw`); the heightmap only carries its box.
        if view.rebuild || geometry.top.is_some() {
            view.rebuild = false;
            geometry.top = None;
            geometry.sides = None;
            geometry.revision += 1;
        }
        view.dirty = CellRect::EMPTY;
        return;
    }
    if view.rebuild {
        view.rebuild = false;
        view.dirty = CellRect::EMPTY;
        let colour = view.colour;
        geometry.top = view.grid.as_ref().map(|grid| TopMesh::build(grid, colour));
        geometry.sides = view.grid.as_ref().map(|grid| SideMesh::build(grid, colour));
        geometry.last_written = view
            .grid
            .as_ref()
            .map_or(CellRect::EMPTY, machsim_core::stock::Stock::full);
        geometry.revision += 1;
        geometry.generation += 1;
        return;
    }
    let dirty = std::mem::take(&mut view.dirty);
    let (Some(grid), Some(top)) = (&view.grid, &mut geometry.top) else {
        return;
    };
    if dirty.is_empty() {
        return;
    }
    let written = top.update(grid, dirty);
    if touches_border(grid, dirty) {
        geometry.sides = Some(SideMesh::build(grid, view.colour));
    }
    geometry.last_written = written;
    geometry.revision += 1;
}

fn follow_tool(
    sim: Res<Sim>,
    preview: Res<crate::tool_preview::ToolPreview>,
    mut shown: ResMut<ShownTool>,
) {
    // The Tools tab previews the selected tool as the spindle's tool (spec a9j7): the same cutter the run draws.
    let tool = match preview.0.as_ref().and_then(|tool| {
        tool.tool()
            .map(|shape| ShownTool(shape, crate::tool_preview::detail_of(tool)))
    }) {
        Some(previewed) => previewed,
        None => ShownTool(current_tool(&sim), current_detail(&sim)),
    };
    if *shown != tool {
        *shown = tool;
    }
}

/// While the spindle runs, the tool turns about its axis at the view's rate (`cutter::spin_rate`), not the real one.
fn spin_tool(time: Res<Time>, sim: Res<Sim>, mut tool: Single<&mut Transform, With<Tool>>) {
    let (on, ccw, _) = sim.spindle;
    let rate = spin_rate(on, ccw);
    if rate != 0.0 {
        tool.rotate_z(rate * time.delta_secs());
    }
}

fn show_stock(view: Res<StockView>, mut block: Single<&mut Visibility, With<StockBlock>>) {
    let wanted = if view.visible && view.grid.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if **block != wanted {
        **block = wanted;
    }
}

/// The tool hangs its gauge length below the head: its tip is at the head's Z minus the gauge length.
#[allow(clippy::float_cmp)]
fn hang_tool(
    sim: Res<Sim>,
    preview: Res<crate::tool_preview::ToolPreview>,
    mut tool: Single<&mut Transform, With<Tool>>,
) {
    #[allow(clippy::cast_possible_truncation)]
    let gauge = preview
        .0
        .as_ref()
        .map_or_else(|| sim.gauge_length(), |tool| tool.gauge_length.0 as f32);
    let wanted = -gauge;
    if tool.translation.z != wanted {
        tool.translation.z = wanted;
    }
}

/// Y moves the bridge, X the carriage on it, Z the head on that; the tool tip is the head's origin.
fn place_parts(
    sim: Res<Sim>,
    mut bridge: Single<&mut Transform, (With<Bridge>, Without<Carriage>, Without<Head>)>,
    mut carriage: Single<&mut Transform, (With<Carriage>, Without<Bridge>, Without<Head>)>,
    mut head: Single<&mut Transform, (With<Head>, Without<Bridge>, Without<Carriage>)>,
) {
    // Each part is a child of the one before it, so its local offset is the difference. A laser head hovers `lift` over the
    // sheet when the machine has no Z.
    let at = placement(sim.position + Vec3::Z * crate::laser_head::lift(&sim));
    bridge.translation = at.bridge;
    carriage.translation = at.carriage - at.bridge;
    head.translation = at.head - at.carriage;
}

/// The stock's box in mm.
#[allow(clippy::cast_possible_truncation)]
fn stock_box(view: &StockView) -> Option<(Vec3, Vec3)> {
    let b = view.grid.as_ref()?.bounds();
    Some((
        Vec3::new(b.x0.0 as f32, b.y0.0 as f32, b.bottom_z.0 as f32),
        Vec3::new(b.x1.0 as f32, b.y1.0 as f32, b.top_z.0 as f32),
    ))
}

/// The travel box and the machine's parts follow every new `Hello`; the camera keeps its mode (a reload keeps it).
#[allow(clippy::cast_possible_truncation)]
fn shape_on_hello(
    sim: Res<Sim>,
    stock: Res<StockView>,
    mut travel: ResMut<TravelBox>,
    mut machine: ResMut<Machine>,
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
    let rack = info.changer.rack.and_then(|rack| {
        let numbers = info.changer.slots.iter().map(|slot| slot.slot);
        let (first, last) = (numbers.clone().min()?, numbers.max()?);
        let at = |slot: u32| {
            let [x, y, z] = rack.slot_position(slot);
            Vec3::new(x.0 as f32, y.0 as f32, z.0 as f32)
        };
        Some((at(first), at(last)))
    });
    let table = info.table;
    let shape = MachineShape::new(ShapeInput {
        table: TableBox {
            min: (table.x0.0 as f32, table.y0.0 as f32),
            max: (table.x1.0 as f32, table.y1.0 as f32),
            top: table.top_z.map(|top| top.0 as f32),
        },
        travel: (min, max),
        stock: stock_box(&stock),
        rack,
    });
    machine.0 = Some(if info.laser.is_some() {
        shape.for_laser()
    } else {
        shape
    });
}

/// While the camera follows the work, it frames the stock and the trail every frame.
fn follow_work(
    sim: Res<Sim>,
    framing: Res<Framing>,
    travel: Res<TravelBox>,
    stock: Res<StockView>,
    trail: Res<Trail>,
    aspect: Res<ViewAspect>,
    machine: Res<Machine>,
    mut camera: ResMut<OrbitCamera>,
) {
    let (Framing::Work, Some(travel), Some(shape)) = (*framing, travel.0, &machine.0) else {
        return;
    };
    let holder = Holder::of(shape.spindle);
    // The tool is part of the work wherever it stands: at the start, before the trail has a point, it stands at the machine's
    // zero, which is often outside the stock (the cutter was cut off at the edge of the picture).
    let tip = sim.tip();
    let (min, max) = with_cutter(
        with_point(work_box(stock_box(&stock), trail.bounds(), travel), tip),
        SHANK + holder.height(),
        holder.nose_radius,
    );
    let mut framed = *camera;
    framed.frame(min, max, aspect.0);
    if framed != *camera {
        *camera = framed;
    }
}

pub(crate) fn apply_intents(
    mut intents: ResMut<Intents>,
    sim: Res<Sim>,
    outbox: Res<Outbox>,
    machine: Res<Machine>,
    aspect: Res<ViewAspect>,
    mut trail: ResMut<Trail>,
    mut panels: (ResMut<PanelShown>, ResMut<LeftColumn>, ResMut<GcodePanel>),
    mut camera: (ResMut<OrbitCamera>, ResMut<Framing>),
    mut stock: ResMut<StockView>,
    mut frame: ResMut<FrameShown>,
    mut job_intents: ResMut<JobIntents>,
    mut picker: ResMut<crate::tool_pick::ToolPicker>,
    mut tools: ResMut<crate::tools_edit::ToolsUi>,
    mut tools_intents: ResMut<crate::tools_edit::ToolsIntents>,
) {
    for intent in intents.0.drain(..) {
        // A request that replaces the setup asks "Discard changes?" first while the tool library is unsaved (spec a9j7).
        if crate::tools_edit::guards(intent) && sim.library_dirty() && tools.asks(intent) {
            // The question is drawn in the Tools tab: show it there.
            panels.1.show(LeftTab::Tools);
            continue;
        }
        match intent {
            Intent::ToggleToolPicker => {
                let mode = crate::tool_pick::mode(&sim);
                if !matches!(mode, crate::tool_pick::Mode::Fixed(_)) {
                    picker.open = !picker.open;
                    picker.chosen = None;
                    // The start-tool list lives in the Tools tab: opening it shows the tab.
                    if picker.open && mode == crate::tool_pick::Mode::Start {
                        panels.1.show(LeftTab::Tools);
                    }
                }
            }
            Intent::ToggleTrail => trail.visible = !trail.visible,
            Intent::ToggleStock => {
                if stock.grid.is_some() {
                    stock.visible = !stock.visible;
                }
            }
            Intent::TogglePanel => panels.0.0 = !panels.0.0,
            Intent::ToggleSetup => panels.1.press(&sim, LeftTab::Job),
            Intent::ToggleTools => panels.1.press(&sim, LeftTab::Tools),
            Intent::ToggleFrame => frame.0 = !frame.0,
            // Nothing to show in a run without a program.
            Intent::ToggleGcode => panels.1.press(&sim, LeftTab::Gcode),
            Intent::Frame => {
                if let Some(shape) = &machine.0 {
                    let (min, max) = shape.bounds(frame.0);
                    camera.0.frame(min, max, aspect.0);
                    *camera.1 = Framing::Free;
                }
            }
            Intent::View(view) => {
                camera.0.view(view);
                // `0` is the default camera: isometric, following the work.
                if view == View::Isometric {
                    *camera.1 = Framing::Work;
                }
            }
            // Reading the files again drops unsaved job changes: the Job panel asks first.
            Intent::Reload => {
                if sim.configurable() {
                    if sim.library_dirty() {
                        // The question is drawn in the Tools tab, which the key may be pressed away from.
                        tools_intents.0.push(crate::tools_edit::ToolsIntent::Reload);
                        panels.1.show(LeftTab::Tools);
                    } else {
                        job_intents.0.push(JobIntent::Reload);
                    }
                }
            }
            other => {
                match other {
                    // `Play` brings the panel back to the running line.
                    Intent::PlayPause => panels.2.follow = true,
                    Intent::SeekLine(line) => panels.2.clicked = Some(line),
                    _ => {}
                }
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
