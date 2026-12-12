//! What the window shows of the scene: primitives for the machine, the travel box, grid, axes and trail.

use std::f32::consts::FRAC_PI_2;

use bevy::camera::PerspectiveProjection;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::camera::FOV_Y_DEGREES;
use crate::model::Trail;
use crate::scene::{Base, Bridge, Carriage, Head, MainCamera, Tool, TravelBox, ViewAspect};

const TRAIL: Color = Color::srgb(1.0, 0.55, 0.1);
const BOX: Color = Color::srgb(0.75, 0.75, 0.78);
const GRID: Color = Color::srgba(0.5, 0.5, 0.55, 0.35);
const STEEL: Color = Color::srgb(0.62, 0.64, 0.68);
const PART: Color = Color::srgb(0.36, 0.45, 0.56);
const FRAME: Color = Color::srgb(0.28, 0.36, 0.46);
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
            .add_systems(Update, (attach_meshes, track_aspect, draw_lines));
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
    tool: Query<Entity, Added<Tool>>,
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
    for entity in &tool {
        let child = commands
            .spawn((
                Mesh3d(meshes.add(Cylinder::new(3.0, 40.0))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: STEEL,
                    metallic: 0.8,
                    perceptual_roughness: 0.35,
                    ..default()
                })),
                // The cylinder stands along Y by default; lay it along Z with its tip at the origin.
                Transform::from_xyz(0.0, 0.0, 20.0).with_rotation(Quat::from_rotation_x(FRAC_PI_2)),
            ))
            .id();
        commands.entity(entity).add_child(child);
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
