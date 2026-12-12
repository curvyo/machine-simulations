//! The probe pads in the scene: spawned from `Hello.probes`, drawn as meshes, lit by the probe input.

use bevy::prelude::*;

use crate::model::Sim;

/// The tool setter's body: dark grey.
const SETTER_BODY: Color = Color::srgb(0.24, 0.25, 0.28);
/// The pads' tops while the probe input is open: a lighter grey for the setter, copper for the plate.
const SETTER_PAD: Color = Color::srgb(0.74, 0.75, 0.78);
const PLATE_PAD: Color = Color::srgb(0.72, 0.45, 0.2);
/// The pads' tops while the probe input is triggered; green is used nowhere else in the scene.
const TRIGGERED: Color = Color::srgb(0.1, 0.85, 0.25);
/// Thickness of a pad's top face, laid on the body (mm).
const FACE: f32 = 0.3;

/// Height of the tool setter's body below its pad (mm).
pub const SETTER_HEIGHT: f32 = 20.0;

/// The fixed tool setter: a cylinder on the table whose top is the pad (spec n030). The entity's transform is the centre of
/// the cylinder; `visuals` draws it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SetterPad {
    /// Diameter of the cylinder.
    pub diameter: f32,
    /// Height of the cylinder.
    pub height: f32,
}

/// The touch plate lying on the stock: a box. The entity's transform is its centre.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct PlatePad {
    /// Size along X, Y and Z.
    pub size: Vec3,
}

/// Every new `Hello` replaces the tool setter and the touch plate: one entity each, none without them.
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn sync_probes(
    mut commands: Commands,
    sim: Res<Sim>,
    old: Query<Entity, Or<(With<SetterPad>, With<PlatePad>)>>,
    mut seen: Local<u32>,
) {
    if *seen == sim.hello_serial {
        return;
    }
    *seen = sim.hello_serial;
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let Some(info) = &sim.info else { return };
    if let Some(setter) = info.probes.setter {
        let centre = Vec3::new(
            setter.x.0 as f32,
            setter.y.0 as f32,
            setter.top_z.0 as f32 - SETTER_HEIGHT / 2.0,
        );
        commands.spawn((
            SetterPad {
                diameter: setter.diameter.0 as f32,
                height: SETTER_HEIGHT,
            },
            Transform::from_translation(centre),
            Visibility::default(),
        ));
    }
    if let Some(plate) = info.probes.plate {
        let thickness = plate.thickness.0 as f32;
        commands.spawn((
            PlatePad {
                size: Vec3::new(plate.width.0 as f32, plate.depth.0 as f32, thickness),
            },
            Transform::from_translation(Vec3::new(
                plate.x.0 as f32,
                plate.y.0 as f32,
                plate.top_z.0 as f32 - thickness / 2.0,
            )),
            Visibility::default(),
        ));
    }
}

/// The top face of a pad: its colour follows the probe input.
#[derive(Component, Clone, Copy)]
pub(crate) struct PadFace {
    /// The colour while the input is open.
    open: Color,
}

/// Draws a tool setter or a touch plate that is new: the body and a thin top face on it.
pub(crate) fn dress_probes(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    setters: Query<(Entity, &SetterPad), Added<SetterPad>>,
    plates: Query<(Entity, &PlatePad), Added<PlatePad>>,
) {
    let plain = |materials: &mut Assets<StandardMaterial>, colour: Color| {
        materials.add(StandardMaterial {
            base_color: colour,
            perceptual_roughness: 0.6,
            ..default()
        })
    };
    for (entity, setter) in &setters {
        let radius = setter.diameter / 2.0;
        // A cylinder mesh has its axis along Y: turn it to Z.
        let upright = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let body = commands
            .spawn((
                Mesh3d(meshes.add(Cylinder::new(radius, setter.height))),
                MeshMaterial3d(plain(&mut materials, SETTER_BODY)),
                Transform::from_rotation(upright),
            ))
            .id();
        let face = commands
            .spawn((
                PadFace { open: SETTER_PAD },
                Mesh3d(meshes.add(Cylinder::new(radius * 0.8, FACE))),
                MeshMaterial3d(plain(&mut materials, SETTER_PAD)),
                Transform::from_xyz(0.0, 0.0, setter.height / 2.0 + FACE / 2.0)
                    .with_rotation(upright),
            ))
            .id();
        commands.entity(entity).add_children(&[body, face]);
    }
    for (entity, plate) in &plates {
        let size = plate.size;
        let body = commands
            .spawn((
                Mesh3d(meshes.add(Cuboid::new(size.x, size.y, size.z))),
                MeshMaterial3d(plain(&mut materials, Color::srgb(0.5, 0.31, 0.14))),
                Transform::default(),
            ))
            .id();
        let face = commands
            .spawn((
                PadFace { open: PLATE_PAD },
                Mesh3d(meshes.add(Cuboid::new(size.x * 0.9, size.y * 0.9, FACE))),
                MeshMaterial3d(plain(&mut materials, PLATE_PAD)),
                Transform::from_xyz(0.0, 0.0, size.z / 2.0 + FACE / 2.0),
            ))
            .id();
        commands.entity(entity).add_children(&[body, face]);
    }
}

/// The pads' top faces are green while the probe input is triggered.
pub(crate) fn colour_pads(
    sim: Res<Sim>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    faces: Query<(&PadFace, &MeshMaterial3d<StandardMaterial>)>,
) {
    for (face, material) in &faces {
        let wanted = if sim.probe { TRIGGERED } else { face.open };
        if let Some(mut material) = materials.get_mut(&material.0)
            && material.base_color != wanted
        {
            material.base_color = wanted;
        }
    }
}
