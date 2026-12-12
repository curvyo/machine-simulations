//! What the window shows of the scene: primitives for the machine, stock and tool meshes, the travel box, grid, axes
//! and trail.

use std::f32::consts::FRAC_PI_2;

use bevy::asset::RenderAssetUsages;
use bevy::camera::PerspectiveProjection;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::view::Tonemapping;
use bevy::window::PrimaryWindow;

use crate::camera::FOV_Y_DEGREES;
use crate::model::Trail;
use crate::rack::RackSlot;
use crate::scene::{
    Base, Bridge, Carriage, Head, MainCamera, StockBlock, StockGeometry, Tool, TravelBox,
    ViewAspect,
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
/// Size of the bar block under each rack slot, in mm.
const HOLDER: Vec3 = Vec3::new(30.0, 30.0, 6.0);
/// Grid cell size in mm.
const CELL: f32 = 10.0;
/// The grid lies this far under the base.
const GRID_Z: f32 = -135.0;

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
            .add_systems(Startup, (spawn_camera_and_light, track_aspect))
            .add_systems(
                Update,
                (
                    attach_meshes,
                    track_aspect,
                    draw_lines,
                    sync_stock,
                    sync_tool,
                    sync_rack_slots,
                ),
            );
    }
}

fn spawn_camera_and_light(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        MainCamera,
        Projection::Perspective(PerspectiveProjection {
            fov: FOV_Y_DEGREES.to_radians(),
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

fn track_aspect(window: Single<&Window, With<PrimaryWindow>>, mut aspect: ResMut<ViewAspect>) {
    if window.height() > 0.0 {
        aspect.0 = window.width() / window.height();
    }
}

/// Gives each moving part its shape the frame after it was spawned.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn attach_meshes(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    base: Query<Entity, Added<Base>>,
    bridge: Query<Entity, Added<Bridge>>,
    carriage: Query<Entity, Added<Carriage>>,
    head: Query<Entity, Added<Head>>,
) {
    let mut part = |parent: Entity, size: Vec3, center: Vec3, color: Color| {
        let child = commands
            .spawn((
                Mesh3d(meshes.add(Cuboid::new(size.x, size.y, size.z))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: color,
                    perceptual_roughness: 0.7,
                    ..default()
                })),
                Transform::from_translation(center),
            ))
            .id();
        commands.entity(parent).add_child(child);
    };
    for entity in &base {
        // The table under the travel box: its top is at Z = -100, the lowest the tool tip goes.
        part(
            entity,
            Vec3::new(360.0, 260.0, 30.0),
            Vec3::new(150.0, 100.0, -115.0),
            FRAME,
        );
    }
    for entity in &bridge {
        // Two legs and the beam across X, at the bridge's Y.
        part(
            entity,
            Vec3::new(24.0, 30.0, 200.0),
            Vec3::new(-20.0, 0.0, -20.0),
            PART,
        );
        part(
            entity,
            Vec3::new(24.0, 30.0, 200.0),
            Vec3::new(320.0, 0.0, -20.0),
            PART,
        );
        part(
            entity,
            Vec3::new(364.0, 30.0, 26.0),
            Vec3::new(150.0, 0.0, 70.0),
            PART,
        );
    }
    for entity in &carriage {
        part(
            entity,
            Vec3::new(56.0, 40.0, 50.0),
            Vec3::new(0.0, 0.0, 70.0),
            FRAME,
        );
    }
    for entity in &head {
        part(
            entity,
            Vec3::new(30.0, 30.0, 40.0),
            Vec3::new(0.0, 0.0, 60.0),
            PART,
        );
    }
}

fn draw_lines(mut gizmos: Gizmos, trail: Res<Trail>, travel: Res<TravelBox>) {
    if let Some((min, max)) = travel.0 {
        gizmos.cube(
            Transform::from_translation((min + max) / 2.0).with_scale(max - min),
            BOX,
        );
        let (x0, x1) = (
            (min.x / CELL).floor() * CELL - 30.0,
            (max.x / CELL).ceil() * CELL + 30.0,
        );
        let (y0, y1) = (
            (min.y / CELL).floor() * CELL - 30.0,
            (max.y / CELL).ceil() * CELL + 30.0,
        );
        let mut x = x0;
        while x <= x1 {
            gizmos.line(Vec3::new(x, y0, GRID_Z), Vec3::new(x, y1, GRID_Z), GRID);
            x += CELL;
        }
        let mut y = y0;
        while y <= y1 {
            gizmos.line(Vec3::new(x0, y, GRID_Z), Vec3::new(x1, y, GRID_Z), GRID);
            y += CELL;
        }
        // Axes at the box origin: X red, Y green, Z blue.
        let origin = Vec3::new(min.x, min.y, max.z);
        gizmos.line(origin, origin + Vec3::X * 40.0, Color::srgb(0.9, 0.2, 0.2));
        gizmos.line(origin, origin + Vec3::Y * 40.0, Color::srgb(0.2, 0.8, 0.2));
        gizmos.line(origin, origin + Vec3::Z * 40.0, Color::srgb(0.3, 0.4, 1.0));
    }
    if trail.visible && trail.len() > 1 {
        gizmos.linestrip(trail.points().copied(), TRAIL);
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
    let material = material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                perceptual_roughness: 0.85,
                cull_mode: None,
                double_sided: true,
                ..default()
            })
        })
        .clone();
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
