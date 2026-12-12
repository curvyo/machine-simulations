//! What the window shows of the scene: primitives for the machine, stock and tool meshes, the travel box, grid, axes
//! and trail.

use std::f32::consts::FRAC_PI_2;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{PerspectiveProjection, Viewport};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::view::Tonemapping;
use bevy::window::PrimaryWindow;
use bevy_egui::PrimaryEguiContext;

use crate::camera::{FAR, FOV_Y_DEGREES};
use crate::machine_shape::HOLDER;
use crate::model::Trail;
use crate::rack::RackSlot;
use crate::scene::{
    Base, Bridge, Carriage, Head, Machine, MainCamera, StockBlock, StockGeometry, Tool, TravelBox,
    ViewAspect, ViewRect,
};
use crate::tool_shape::{ShownTool, Solid, parts};

const TRAIL: Color = Color::srgb(1.0, 0.55, 0.1);
const BOX: Color = Color::srgb(0.75, 0.75, 0.78);
const GRID: Color = Color::srgba(0.5, 0.5, 0.55, 0.35);
const STEEL: Color = Color::srgb(0.62, 0.64, 0.68);
const PART: Color = Color::srgb(0.36, 0.45, 0.56);
const FRAME: Color = Color::srgb(0.28, 0.36, 0.46);
/// The slot of a running tool change; the trail is the only other orange, and it is thin.
const HIGHLIGHT: Color = Color::srgb(1.0, 0.45, 0.0);
/// Grid cell size in mm.
const CELL: f32 = 10.0;
/// The riser under the stock: darker than the frame, so the wood stands out.
const RISER: Color = Color::srgb(0.2, 0.22, 0.25);

/// The trail's lines: thicker than the box and the grid, so that the path reads over the stock.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct TrailGizmos;

/// Width of the trail in pixels.
const TRAIL_WIDTH: f32 = 3.0;

/// The meshes, light, camera and the drawing of the lines.
pub struct VisualsPlugin;

impl Plugin for VisualsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.09, 0.1, 0.12)))
            .insert_resource(GlobalAmbientLight {
                color: Color::WHITE,
                brightness: 350.0,
                ..default()
            })
            .init_gizmo_group::<TrailGizmos>()
            .add_systems(Startup, (spawn_camera_and_light, track_aspect, widen_trail))
            .add_systems(
                Update,
                (
                    sync_machine,
                    track_aspect,
                    draw_lines,
                    sync_stock,
                    sync_tool,
                    sync_rack_slots,
                ),
            );
    }
}

/// The render layer of the egui overlay camera; no mesh or line is on it.
const UI_LAYER: usize = 31;

fn spawn_camera_and_light(mut commands: Commands) {
    // egui draws over the whole window from its own camera, so that the 3D camera can keep to the rect between the
    // panels; it clears nothing and sees only an empty layer.
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        RenderLayers::layer(UI_LAYER),
        Tonemapping::ReinhardLuminance,
        PrimaryEguiContext,
    ));
    commands.spawn((
        Camera3d::default(),
        MainCamera,
        Projection::Perspective(PerspectiveProjection {
            fov: FOV_Y_DEGREES.to_radians(),
            far: FAR,
            ..default()
        }),
        Transform::default(),
        // Bevy's default (TonyMcMapface) needs the `tonemapping_luts` feature and draws every mesh magenta without
        // it; Reinhard on luminance needs no lookup table and keeps the hues of the stock and the highlight.
        Tonemapping::ReinhardLuminance,
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 9_000.0,
            ..default()
        },
        Transform::from_xyz(300.0, -400.0, 800.0).looking_at(Vec3::ZERO, Vec3::Z),
    ));
}

/// The camera draws into the rect between the panels (the whole window before the UI said it); the aspect follows.
fn track_aspect(
    window: Single<&Window, With<PrimaryWindow>>,
    view: Res<ViewRect>,
    mut camera: Query<&mut Camera, With<MainCamera>>,
    mut aspect: ResMut<ViewAspect>,
) {
    let size = window.physical_size();
    // A rect from the last frame may stick out of a window that just shrank.
    let fitted = view.0.filter(|(at, rect)| (*at + *rect).cmple(size).all());
    let wanted = fitted.map(|(at, rect)| Viewport {
        physical_position: at,
        physical_size: rect,
        ..default()
    });
    for mut camera in &mut camera {
        if camera
            .viewport
            .as_ref()
            .map(|v| (v.physical_position, v.physical_size))
            != wanted
                .as_ref()
                .map(|v| (v.physical_position, v.physical_size))
        {
            camera.viewport.clone_from(&wanted);
        }
    }
    // Window pixels are far inside f32's exact integers.
    #[allow(clippy::cast_precision_loss)]
    let (width, height) = fitted.map_or((window.width(), window.height()), |(_, rect)| {
        (rect.x as f32, rect.y as f32)
    });
    if height > 0.0 {
        aspect.0 = width / height;
    }
}

/// One drawn box of the machine (a child of the base or a moving part).
#[derive(Component)]
struct MachinePart;

/// Draws the machine's boxes anew whenever a `Hello` changed its shape.
fn sync_machine(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    machine: Res<Machine>,
    drawn: Query<Entity, With<MachinePart>>,
    holders: (
        Single<Entity, With<Base>>,
        Single<Entity, With<Bridge>>,
        Single<Entity, With<Carriage>>,
        Single<Entity, With<Head>>,
    ),
) {
    if !machine.is_changed() {
        return;
    }
    for entity in &drawn {
        commands.entity(entity).despawn();
    }
    let Some(shape) = &machine.0 else { return };
    let mut material = |color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.7,
            ..default()
        })
    };
    let (frame, part, riser) = (material(FRAME), material(PART), material(RISER));
    let groups = [
        (*holders.0, &shape.base, &frame),
        (*holders.1, &shape.bridge, &part),
        (*holders.2, &shape.carriage, &frame),
        (*holders.3, &shape.head, &part),
    ];
    for (parent, parts, colour) in groups {
        for item in parts {
            let colour = if Some(*item) == shape.riser {
                &riser
            } else {
                colour
            };
            let child = commands
                .spawn((
                    MachinePart,
                    Mesh3d(meshes.add(Cuboid::new(item.size.x, item.size.y, item.size.z))),
                    MeshMaterial3d(colour.clone()),
                    Transform::from_translation(item.centre),
                ))
                .id();
            commands.entity(parent).add_child(child);
        }
    }
}

fn widen_trail(mut store: ResMut<GizmoConfigStore>) {
    store.config_mut::<TrailGizmos>().0.line.width = TRAIL_WIDTH;
}

fn draw_lines(
    mut gizmos: Gizmos,
    mut trail_gizmos: Gizmos<TrailGizmos>,
    trail: Res<Trail>,
    travel: Res<TravelBox>,
    machine: Res<Machine>,
) {
    if let (Some((min, max)), Some(shape)) = (travel.0, &machine.0) {
        let grid_z = shape.floor;
        gizmos.cube(
            Transform::from_translation((min + max) / 2.0).with_scale(max - min),
            BOX,
        );
        // The grid lies on the floor under the whole machine.
        let (low, high) = shape.bounds();
        let (x0, x1) = (
            (low.x / CELL).floor() * CELL - 3.0 * CELL,
            (high.x / CELL).ceil() * CELL + 3.0 * CELL,
        );
        let (y0, y1) = (
            (low.y / CELL).floor() * CELL - 3.0 * CELL,
            (high.y / CELL).ceil() * CELL + 3.0 * CELL,
        );
        let mut x = x0;
        while x <= x1 {
            gizmos.line(Vec3::new(x, y0, grid_z), Vec3::new(x, y1, grid_z), GRID);
            x += CELL;
        }
        let mut y = y0;
        while y <= y1 {
            gizmos.line(Vec3::new(x0, y, grid_z), Vec3::new(x1, y, grid_z), GRID);
            y += CELL;
        }
        // Axes at the box origin: X red, Y green, Z blue.
        let origin = Vec3::new(min.x, min.y, max.z);
        gizmos.line(origin, origin + Vec3::X * 40.0, Color::srgb(0.9, 0.2, 0.2));
        gizmos.line(origin, origin + Vec3::Y * 40.0, Color::srgb(0.2, 0.8, 0.2));
        gizmos.line(origin, origin + Vec3::Z * 40.0, Color::srgb(0.3, 0.4, 1.0));
    }
    if trail.visible && trail.len() > 1 {
        trail_gizmos.linestrip(trail.points().copied(), TRAIL);
    }
}

/// The top surface of the stock (a child of the stock block).
#[derive(Component)]
struct StockTop;
/// The sides and bottom of the stock (a child of the stock block).
#[derive(Component)]
struct StockSides;
/// One solid of the drawn tool (a child of the tool).
#[derive(Component)]
struct ToolSolid;

fn triangles(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    colours: &[[f32; 4]],
    indices: &[u32],
) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions.to_vec())
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals.to_vec())
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours.to_vec())
    .with_inserted_indices(Indices::U32(indices.to_vec()))
}

/// Puts `mesh` into the child marked `M` of `parent`, spawning it the first time.
fn put_mesh<M: Component>(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: &Handle<StandardMaterial>,
    parent: Entity,
    existing: Option<&Mesh3d>,
    (marker, mesh): (M, Mesh),
) {
    if let Some(handle) = existing
        && let Some(mut slot) = meshes.get_mut(&handle.0)
    {
        *slot = mesh;
        return;
    }
    let child = commands
        .spawn((
            marker,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            Transform::default(),
        ))
        .id();
    commands.entity(parent).add_child(child);
}

/// The material of the stock, made once and kept in `cache`.
fn stock_material(
    cache: &mut Option<Handle<StandardMaterial>>,
    materials: &mut Assets<StandardMaterial>,
) -> Handle<StandardMaterial> {
    cache
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                perceptual_roughness: 0.85,
                cull_mode: None,
                double_sided: true,
                ..default()
            })
        })
        .clone()
}

/// Copies the stock's mesh data into the Bevy meshes whenever it changed (at most once per frame).
fn sync_stock(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    geometry: Res<StockGeometry>,
    block: Single<Entity, With<StockBlock>>,
    top: Query<(Entity, &Mesh3d), With<StockTop>>,
    sides: Query<(Entity, &Mesh3d), (With<StockSides>, Without<StockTop>)>,
    mut seen: Local<u64>,
    mut material: Local<Option<Handle<StandardMaterial>>>,
) {
    if *seen == geometry.revision {
        return;
    }
    *seen = geometry.revision;
    let material = stock_material(&mut material, &mut materials);
    let (Some(top_data), Some(side_data)) = (&geometry.top, &geometry.sides) else {
        for (entity, _) in top.iter().chain(sides.iter()) {
            commands.entity(entity).despawn();
        }
        return;
    };
    let top_mesh = triangles(
        &top_data.positions,
        &top_data.normals,
        &top_data.colours,
        &top_data.indices,
    );
    let side_mesh = triangles(
        &side_data.positions,
        &side_data.normals,
        &side_data.colours,
        &side_data.indices,
    );
    let existing_top = top.iter().next().map(|(_, mesh)| mesh);
    let existing_sides = sides.iter().next().map(|(_, mesh)| mesh);
    put_mesh(
        &mut commands,
        &mut meshes,
        &material,
        *block,
        existing_top,
        (StockTop, top_mesh),
    );
    put_mesh(
        &mut commands,
        &mut meshes,
        &material,
        *block,
        existing_sides,
        (StockSides, side_mesh),
    );
}

/// The solids of `tool` as meshes with their transforms (tip at the origin, standing along Z).
fn tool_solids(
    meshes: &mut Assets<Mesh>,
    tool: &machsim_core::stock::Tool,
) -> Vec<(Mesh3d, Transform)> {
    parts(tool)
        .into_iter()
        .map(|part| {
            // Bevy's solids stand along Y; the tool stands along Z with its cone apex pointing down.
            let (mesh, rotation) = match part.solid {
                Solid::Cylinder { radius, height } => (
                    meshes.add(Cylinder::new(radius, height)),
                    Quat::from_rotation_x(FRAC_PI_2),
                ),
                Solid::Sphere { radius } => (meshes.add(Sphere::new(radius)), Quat::IDENTITY),
                Solid::Cone { radius, height } => (
                    meshes.add(Cone { radius, height }),
                    Quat::from_rotation_x(-FRAC_PI_2),
                ),
            };
            (
                Mesh3d(mesh),
                Transform::from_xyz(0.0, 0.0, part.centre_z).with_rotation(rotation),
            )
        })
        .collect()
}

/// Draws every rack slot that is new or changed: its tool's silhouette on a holder block, orange while highlighted.
fn sync_rack_slots(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    slots: Query<(Entity, &RackSlot), Changed<RackSlot>>,
) {
    for (entity, slot) in &slots {
        commands.entity(entity).despawn_related::<Children>();
        let colour = if slot.highlighted { HIGHLIGHT } else { STEEL };
        let material = materials.add(StandardMaterial {
            base_color: colour,
            metallic: 0.6,
            perceptual_roughness: 0.4,
            ..default()
        });
        let holder = materials.add(StandardMaterial {
            base_color: FRAME,
            ..default()
        });
        let mut children = vec![
            commands
                .spawn((
                    Mesh3d(meshes.add(Cuboid::new(HOLDER.x, HOLDER.y, HOLDER.z))),
                    MeshMaterial3d(holder),
                    Transform::from_xyz(0.0, 0.0, -HOLDER.z / 2.0),
                ))
                .id(),
        ];
        for (mesh, transform) in tool_solids(&mut meshes, &slot.shape) {
            children.push(
                commands
                    .spawn((mesh, MeshMaterial3d(material.clone()), transform))
                    .id(),
            );
        }
        commands.entity(entity).add_children(&children);
    }
}

/// Rebuilds the drawn tool when its shape changes: diameter and tip from the tool table, tip at the origin.
fn sync_tool(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    shown: Res<ShownTool>,
    tool: Single<Entity, With<Tool>>,
    solids: Query<Entity, With<ToolSolid>>,
    mut drawn: Local<Option<ShownTool>>,
) {
    if drawn.as_ref() == Some(&*shown) {
        return;
    }
    *drawn = Some(*shown);
    for entity in &solids {
        commands.entity(entity).despawn();
    }
    let material = materials.add(StandardMaterial {
        base_color: STEEL,
        metallic: 0.8,
        perceptual_roughness: 0.35,
        ..default()
    });
    for (mesh, transform) in tool_solids(&mut meshes, &shown.0) {
        let child = commands
            .spawn((ToolSolid, mesh, MeshMaterial3d(material.clone()), transform))
            .id();
        commands.entity(*tool).add_child(child);
    }
}
