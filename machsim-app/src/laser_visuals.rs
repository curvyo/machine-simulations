//! Draws the laser head, the beam with its glow on the sheet and the air ring (spec qrdr part B); `laser_head` says what
//! is shown, this module only turns it into meshes under the head entity.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

use crate::job_edit::JobUi;
use crate::laser_head::{self, BARREL, BEAM_WIDTH, BODY as BODY_SIZE, FINS, NOZZLE, RING};
use crate::laser_view::LaserView;
use crate::model::Sim;
use crate::model::Trail;
use crate::scene::Head;
use crate::stock::StockView;
use crate::ui::theme;

/// The head's dark body.
const BODY: Color = Color::srgb(0.12, 0.13, 0.15);
/// The nozzle: a little lighter than the body.
const NOZZLE_COLOUR: Color = Color::srgb(0.3, 0.32, 0.36);
/// The lens barrel: light anodised aluminium.
const BARREL_COLOUR: Color = Color::srgb(0.62, 0.64, 0.68);
/// The cooling fins: a little lighter than the housing.
const FINS_COLOUR: Color = Color::srgb(0.22, 0.24, 0.27);
/// The label plate.
/// The status light while the beam is off.
const LED_OFF: Color = Color::srgb(0.25, 0.05, 0.05);
const LABEL: Color = Color::srgb(0.85, 0.86, 0.88);

/// A mesh of the laser head, the beam or the air ring: shown on a laser only.
#[derive(Component)]
struct LaserPart;

/// The beam: a unit cylinder along Z, scaled to the beam's width and length.
#[derive(Component)]
struct Beam;

/// The glow on the sheet where the beam ends.
#[derive(Component)]
struct Glow;

/// The sheath around the beam's core.
#[derive(Component)]
struct Sheath;

/// The halo around the glow on the sheet.
#[derive(Component)]
struct Halo;

/// The air ring around the nozzle.
#[derive(Component)]
struct AirRing;

/// The materials the beam is redrawn with while its strength changes: core, sheath, glow, halo and the status light.
#[derive(Resource, Default)]
struct BeamMaterials(Option<[Handle<StandardMaterial>; 5]>);

/// The laser's meshes as a plugin.
pub struct LaserVisualsPlugin;

/// The dashed lines of beam-off travel.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct TravelGizmos;

impl Plugin for LaserVisualsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BeamMaterials>()
            .init_gizmo_group::<TravelGizmos>()
            .add_systems(Startup, style_travel)
            .add_systems(Update, (sync_head, update_beam, draw_travel));
    }
}

fn style_travel(mut store: ResMut<GizmoConfigStore>) {
    let line = &mut store.config_mut::<TravelGizmos>().0.line;
    line.width = 1.0;
    line.style = GizmoLineStyle::Dashed {
        gap_scale: 3.0,
        line_scale: 6.0,
    };
}

/// Beam-off motion as thin dashed lines in the travel colour; with the Frame toggle also the boxes of all travel and of the
/// marked cells (spec qrdr criterion 30).
fn draw_travel(
    mut travel_gizmos: Gizmos<TravelGizmos>,
    mut gizmos: Gizmos,
    view: Res<LaserView>,
    sim: Res<Sim>,
    job: Res<JobUi>,
    trail: Res<Trail>,
) {
    if !laser_head::is_laser(&sim) {
        return;
    }
    if trail.visible {
        for run in view.travel.iter().filter(|run| run.len() > 1) {
            travel_gizmos.linestrip(run.iter().copied(), colour(theme::TRAVEL, 0.55));
        }
    }
    if !job.frame_boxes {
        return;
    }
    let top = view.sheet.as_ref().map_or(0.0, |sheet| {
        #[allow(clippy::cast_possible_truncation)]
        let top = sheet.bounds().top_z.0 as f32;
        top + 0.3
    });
    let mut rectangle = |rect: machsim_core::dose::Rect, token: theme::Colour| {
        #[allow(clippy::cast_possible_truncation)]
        let (x0, y0, x1, y1) = (
            rect.x0.0 as f32,
            rect.y0.0 as f32,
            rect.x1.0 as f32,
            rect.y1.0 as f32,
        );
        gizmos.rect(
            Isometry3d::from_translation(Vec3::new(x0.midpoint(x1), y0.midpoint(y1), top)),
            Vec2::new(x1 - x0, y1 - y0),
            colour(token, 1.0),
        );
    };
    if let Some(rect) = sim.meter.travel {
        rectangle(rect, theme::TRAVEL);
    }
    if let Some(rect) = sim.meter.marked {
        rectangle(rect, theme::MARKED);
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

/// Which of the beam's parts an entity is.
enum Marker {
    Core,
    Sheath,
    Glow,
    Halo,
    Ring,
}

/// The assets the parts are made from.
struct Parts<'a> {
    commands: Commands<'a, 'a>,
    meshes: &'a mut Assets<Mesh>,
    materials: &'a mut Assets<StandardMaterial>,
}

impl Parts<'_> {
    /// A lit, matte solid.
    fn plain(&mut self, base: Color) -> Handle<StandardMaterial> {
        self.materials.add(StandardMaterial {
            base_color: base,
            perceptual_roughness: 0.55,
            ..default()
        })
    }

    /// A glowing material that blends (`mode`) over what is behind it.
    fn glow(&mut self, base: Color, mode: AlphaMode) -> Handle<StandardMaterial> {
        self.materials.add(StandardMaterial {
            base_color: base,
            unlit: true,
            alpha_mode: mode,
            ..default()
        })
    }

    /// A solid of the head.
    fn solid(
        &mut self,
        mesh: impl Into<Mesh>,
        material: Handle<StandardMaterial>,
        at: Transform,
    ) -> Entity {
        let mesh = self.meshes.add(mesh);
        self.commands
            .spawn((LaserPart, Mesh3d(mesh), MeshMaterial3d(material), at))
            .id()
    }
}

/// The housing, barrel, nozzle, label, status light and fins; the light's material is returned for the beam to drive.
fn spawn_head(parts: &mut Parts<'_>) -> (Vec<Entity>, Handle<StandardMaterial>) {
    let upright = Quat::from_rotation_x(FRAC_PI_2);
    let body = laser_head::body();
    let top = body.max().z;
    let led = parts.materials.add(StandardMaterial {
        base_color: LED_OFF,
        unlit: true,
        ..default()
    });
    let (housing, nozzle, barrel) = (
        parts.plain(BODY),
        parts.plain(NOZZLE_COLOUR),
        parts.plain(BARREL_COLOUR),
    );
    let (label, stripe, fins) = (
        parts.plain(LABEL),
        parts.plain(colour(theme::ACCENT_FILL, 1.0)),
        parts.plain(FINS_COLOUR),
    );
    let mut children = vec![
        parts.solid(
            Cuboid::new(body.size.x, body.size.y, body.size.z),
            housing,
            Transform::from_translation(body.centre),
        ),
        // The frustum's top is +Y: turned to +Z, its narrow end is at the tip.
        parts.solid(
            ConicalFrustum {
                radius_top: NOZZLE.0,
                radius_bottom: NOZZLE.1,
                height: NOZZLE.2,
            },
            nozzle,
            Transform::from_xyz(0.0, 0.0, NOZZLE.2 / 2.0).with_rotation(upright),
        ),
        parts.solid(
            Cylinder::new(BARREL.0, BARREL.1),
            barrel,
            Transform::from_xyz(0.0, 0.0, NOZZLE.2 + BARREL.1 / 2.0).with_rotation(upright),
        ),
        // The label on the front (towards -Y) with its accent stripe.
        parts.solid(
            Cuboid::new(26.0, 0.8, 16.0),
            label,
            Transform::from_xyz(0.0, -BODY_SIZE.y / 2.0 - 0.4, top - 14.0),
        ),
        parts.solid(
            Cuboid::new(26.0, 1.0, 3.0),
            stripe,
            Transform::from_xyz(0.0, -BODY_SIZE.y / 2.0 - 0.5, top - 25.0),
        ),
        parts.solid(
            Cylinder::new(3.0, 1.5),
            led.clone(),
            Transform::from_xyz(8.0, 8.0, top + 0.75).with_rotation(upright),
        ),
    ];
    // Cooling fins on both sides of the housing.
    for side in [-1.0_f32, 1.0] {
        for k in 0..FINS.0 {
            #[allow(clippy::cast_precision_loss)]
            let y = (k as f32 - (FINS.0 as f32 - 1.0) / 2.0) * FINS.3;
            children.push(parts.solid(
                Cuboid::new(FINS.2, FINS.1, body.size.z - 8.0),
                fins.clone(),
                Transform::from_xyz(
                    side * (BODY_SIZE.x / 2.0 + FINS.2 / 2.0),
                    y,
                    body.centre.z - 2.0,
                ),
            ));
        }
    }
    (children, led)
}

/// The beam's core and sheath, the glow and halo on the sheet and the air ring; the materials the beam drives are returned.
fn spawn_beam(
    parts: &mut Parts<'_>,
    led: Handle<StandardMaterial>,
) -> (Vec<Entity>, [Handle<StandardMaterial>; 5]) {
    let upright = Quat::from_rotation_x(FRAC_PI_2);
    let off = colour(theme::BEAM, 0.0);
    let core = parts.glow(off, AlphaMode::Blend);
    let (sheath, spot, halo) = (
        parts.glow(off, AlphaMode::Add),
        parts.glow(off, AlphaMode::Add),
        parts.glow(off, AlphaMode::Add),
    );
    let ring = parts.plain(colour(theme::AIR, 1.0));
    let cylinder = parts.meshes.add(Cylinder::new(0.5, 1.0));
    let disc = parts.meshes.add(Cylinder::new(1.0, 0.2));
    let torus = parts
        .meshes
        .add(Torus::new(RING.0 - RING.1, RING.0 + RING.1));
    let mut spawn =
        |marker: Marker, mesh: Handle<Mesh>, material: Handle<StandardMaterial>, at: Transform| {
            let mut entity = parts.commands.spawn((
                LaserPart,
                Mesh3d(mesh),
                MeshMaterial3d(material),
                at.with_rotation(upright),
                Visibility::Hidden,
            ));
            match marker {
                Marker::Core => entity.insert(Beam),
                Marker::Sheath => entity.insert(Sheath),
                Marker::Glow => entity.insert(Glow),
                Marker::Halo => entity.insert(Halo),
                Marker::Ring => entity.insert(AirRing),
            };
            entity.id()
        };
    let children = vec![
        spawn(
            Marker::Core,
            cylinder.clone(),
            core.clone(),
            Transform::default(),
        ),
        spawn(
            Marker::Sheath,
            cylinder,
            sheath.clone(),
            Transform::default(),
        ),
        spawn(
            Marker::Glow,
            disc.clone(),
            spot.clone(),
            Transform::default(),
        ),
        spawn(Marker::Halo, disc, halo.clone(), Transform::default()),
        spawn(
            Marker::Ring,
            torus,
            ring,
            Transform::from_xyz(0.0, 0.0, 3.0),
        ),
    ];
    (children, [core, sheath, spot, halo, led])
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
    let head = *head;
    let mut parts = Parts {
        commands,
        meshes: &mut meshes,
        materials: &mut materials,
    };
    let (mut children, led) = spawn_head(&mut parts);
    let (beam_parts, handles) = spawn_beam(&mut parts, led);
    children.extend(beam_parts);
    parts.commands.entity(head).add_children(&children);
    beam.0 = Some(handles);
}

/// Follows the folded state: the beam's core and sheath, the glow and halo on the sheet, the status light and the ring.
#[allow(clippy::type_complexity)]
fn update_beam(
    sim: Res<Sim>,
    stock: Res<StockView>,
    beam_material: Res<BeamMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut parts: ParamSet<(
        Query<(&mut Transform, &mut Visibility), With<Beam>>,
        Query<(&mut Transform, &mut Visibility), With<Sheath>>,
        Query<(&mut Transform, &mut Visibility), With<Glow>>,
        Query<(&mut Transform, &mut Visibility), With<Halo>>,
        Query<&mut Visibility, With<AirRing>>,
    )>,
) {
    let strength = laser_head::beam_strength(&sim);
    let tip_z = sim.position.z + laser_head::lift(&sim);
    #[allow(clippy::cast_possible_truncation)]
    let top = stock
        .grid
        .as_ref()
        .map_or(0.0, |grid| grid.bounds().top_z.0 as f32);
    let length = laser_head::drawn_beam_length(tip_z, top);
    let lit = if strength > 0.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if let Some([core, sheath, spot, halo, led]) = &beam_material.0 {
        // Opacity and brightness grow with the strength; the colour is the token's, the core is near white.
        let alpha = |handle: &Handle<StandardMaterial>,
                     colour: Color,
                     materials: &mut Assets<StandardMaterial>| {
            if let Some(mut material) = materials.get_mut(handle) {
                material.base_color = colour;
            }
        };
        alpha(
            core,
            Color::srgba(1.0, 0.85, 0.8, 0.8 + 0.2 * strength),
            &mut materials,
        );
        alpha(
            sheath,
            colour(theme::BEAM, 0.25 + 0.45 * strength),
            &mut materials,
        );
        alpha(
            spot,
            colour(theme::BEAM, 0.7 + 0.3 * strength),
            &mut materials,
        );
        alpha(
            halo,
            colour(theme::BEAM, 0.15 + 0.3 * strength),
            &mut materials,
        );
        alpha(
            led,
            if strength > 0.0 {
                colour(theme::BEAM, 1.0)
            } else {
                LED_OFF
            },
            &mut materials,
        );
    }
    for (mut transform, mut visibility) in &mut parts.p0() {
        let width = laser_head::beam_width(strength).max(BEAM_WIDTH.1);
        transform.translation.z = -length / 2.0;
        transform.scale = Vec3::new(width, length.max(0.001), width);
        *visibility = lit;
    }
    for (mut transform, mut visibility) in &mut parts.p1() {
        let width = laser_head::sheath_width(strength);
        transform.translation.z = -length / 2.0;
        transform.scale = Vec3::new(width, length.max(0.001), width);
        *visibility = lit;
    }
    for (mut transform, mut visibility) in &mut parts.p2() {
        transform.translation.z = -length + 0.15;
        let radius = laser_head::glow_radius(strength);
        transform.scale = Vec3::new(radius, 1.0, radius);
        *visibility = lit;
    }
    for (mut transform, mut visibility) in &mut parts.p3() {
        transform.translation.z = -length + 0.1;
        let radius = laser_head::halo_radius(strength);
        transform.scale = Vec3::new(radius, 1.0, radius);
        *visibility = lit;
    }
    for mut visibility in &mut parts.p4() {
        *visibility = if laser_head::air_ring(&sim) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}
