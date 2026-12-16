//! Draws the laser head, the beam with its glow on the sheet and the air ring (spec qrdr part B); `laser_head` says what
//! is shown, this module only turns it into meshes under the head entity.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

use crate::laser_head::{self, BEAM_WIDTH, NOZZLE, RING};
use crate::model::Sim;
use crate::scene::Head;
use crate::stock::StockView;
use crate::ui::theme;

/// The head's dark body.
const BODY: Color = Color::srgb(0.12, 0.13, 0.15);
/// The nozzle: a little lighter than the body.
const NOZZLE_COLOUR: Color = Color::srgb(0.3, 0.32, 0.36);

/// A mesh of the laser head, the beam or the air ring: shown on a laser only.
#[derive(Component)]
struct LaserPart;

/// The beam: a unit cylinder along Z, scaled to the beam's width and length.
#[derive(Component)]
struct Beam;

/// The glow on the sheet where the beam ends.
#[derive(Component)]
struct Glow;

/// The air ring around the nozzle.
#[derive(Component)]
struct AirRing;

/// The materials the beam is redrawn with while its strength changes.
#[derive(Resource, Default)]
struct BeamMaterials(Option<Handle<StandardMaterial>>);

/// The laser's meshes as a plugin.
pub struct LaserVisualsPlugin;

impl Plugin for LaserVisualsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BeamMaterials>()
            .add_systems(Update, (sync_head, update_beam));
    }
}

fn colour(token: theme::Colour, alpha: f32) -> Color {
    Color::srgba(
        f32::from(token.r()) / 255.0,
        f32::from(token.g()) / 255.0,
        f32::from(token.b()) / 255.0,
        alpha,
    )
}

/// Draws the head and the beam's parts when a `Hello` told of a laser; takes them away for a mill.
fn sync_head(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut beam: ResMut<BeamMaterials>,
    sim: Res<Sim>,
    head: Single<Entity, With<Head>>,
    drawn: Query<Entity, With<LaserPart>>,
    mut seen: Local<Option<(u32, bool)>>,
) {
    let key = (sim.hello_serial, laser_head::is_laser(&sim));
    if *seen == Some(key) {
        return;
    }
    *seen = Some(key);
    for entity in &drawn {
        commands.entity(entity).despawn();
    }
    if !key.1 {
        return;
    }
    let upright = Quat::from_rotation_x(FRAC_PI_2);
    let plain = |materials: &mut Assets<StandardMaterial>, base: Color| {
        materials.add(StandardMaterial {
            base_color: base,
            perceptual_roughness: 0.55,
            ..default()
        })
    };
    let glow = |materials: &mut Assets<StandardMaterial>, base: Color| {
        materials.add(StandardMaterial {
            base_color: base,
            emissive: LinearRgba::BLACK,
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            ..default()
        })
    };
    let body = laser_head::body();
    let beam_material = glow(&mut materials, colour(theme::BEAM, 0.0));
    beam.0 = Some(beam_material.clone());
    let ring_material = plain(&mut materials, colour(theme::AIR, 1.0));
    let children = [
        commands
            .spawn((
                LaserPart,
                Mesh3d(meshes.add(Cuboid::new(body.size.x, body.size.y, body.size.z))),
                MeshMaterial3d(plain(&mut materials, BODY)),
                Transform::from_translation(body.centre),
            ))
            .id(),
        commands
            .spawn((
                LaserPart,
                Mesh3d(meshes.add(ConicalFrustum {
                    radius_top: NOZZLE.0,
                    radius_bottom: NOZZLE.1,
                    height: NOZZLE.2,
                })),
                MeshMaterial3d(plain(&mut materials, NOZZLE_COLOUR)),
                // The frustum's top is +Y: turned to +Z, its narrow end is at the tip.
                Transform::from_xyz(0.0, 0.0, NOZZLE.2 / 2.0).with_rotation(upright),
            ))
            .id(),
        commands
            .spawn((
                LaserPart,
                Beam,
                Mesh3d(meshes.add(Cylinder::new(0.5, 1.0))),
                MeshMaterial3d(beam_material.clone()),
                Transform::default().with_rotation(upright),
                Visibility::Hidden,
            ))
            .id(),
        commands
            .spawn((
                LaserPart,
                Glow,
                Mesh3d(meshes.add(Cylinder::new(3.0, 0.2))),
                MeshMaterial3d(beam_material),
                Transform::default().with_rotation(upright),
                Visibility::Hidden,
            ))
            .id(),
        commands
            .spawn((
                LaserPart,
                AirRing,
                Mesh3d(meshes.add(Torus::new(RING.0 - RING.1, RING.0 + RING.1))),
                MeshMaterial3d(ring_material),
                Transform::from_xyz(0.0, 0.0, 3.0).with_rotation(upright),
                Visibility::Hidden,
            ))
            .id(),
    ];
    commands.entity(*head).add_children(&children);
}

/// Follows the folded state: the beam's width, length, strength, the glow and the ring.
#[allow(clippy::type_complexity)]
fn update_beam(
    sim: Res<Sim>,
    stock: Res<StockView>,
    beam_material: Res<BeamMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut parts: ParamSet<(
        Single<(&mut Transform, &mut Visibility), With<Beam>>,
        Single<(&mut Transform, &mut Visibility), (With<Glow>, Without<Beam>)>,
        Single<&mut Visibility, (With<AirRing>, Without<Beam>, Without<Glow>)>,
    )>,
) {
    let strength = laser_head::beam_strength(&sim);
    let tip_z = sim.position.z + laser_head::lift(&sim);
    #[allow(clippy::cast_possible_truncation)]
    let top = stock
        .grid
        .as_ref()
        .map_or(0.0, |grid| grid.bounds().top_z.0 as f32);
    let length = laser_head::beam_length(tip_z, top);
    let lit = if strength > 0.0 && length > 0.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if let Some(handle) = &beam_material.0
        && let Some(mut material) = materials.get_mut(handle)
    {
        // Opacity and brightness grow with the strength; the colour is the token's.
        material.base_color = colour(theme::BEAM, 0.35 + 0.65 * strength);
        material.emissive = LinearRgba::from(colour(theme::BEAM, 1.0)) * (0.5 + 3.5 * strength);
    }
    {
        let mut beam = parts.p0();
        let (transform, visibility) = &mut *beam;
        let width = laser_head::beam_width(strength).max(BEAM_WIDTH.1);
        transform.translation.z = -length / 2.0;
        transform.scale = Vec3::new(width, length.max(0.001), width);
        **visibility = lit;
    }
    {
        let mut glow = parts.p1();
        let (transform, visibility) = &mut *glow;
        transform.translation.z = -length;
        transform.scale = Vec3::splat(0.5 + strength);
        **visibility = lit;
    }
    **parts.p2() = if laser_head::air_ring(&sim) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
}
