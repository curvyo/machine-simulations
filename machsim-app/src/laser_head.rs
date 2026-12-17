//! The laser head the scene draws instead of the cutter, and what the beam and the air ring show (spec qrdr part B).
//!
//! Pure: sizes and the values of the beam as functions of the folded state; `laser_visuals` makes the meshes from them.

use bevy::math::Vec3;
use machsim_core::SpindleS;

use crate::machine_shape::Part;
use crate::model::Sim;

/// The solids of the head, as the scene lists them for a laser (a mill has the cutter's: tool, collet, nut, nose). The head
/// reads as a laser module: a housing with cooling fins and a label, a lens barrel and a nozzle cone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Solid {
    /// The dark box.
    Body,
    /// The cone under it.
    Nozzle,
    /// The lens barrel between the housing and the nozzle.
    Barrel,
    /// The cooling fins on the two sides of the housing.
    Fins,
    /// The label plate with its accent stripe on the front.
    Label,
}

/// The solids a laser head is made of.
pub const SOLIDS: [Solid; 5] = [
    Solid::Body,
    Solid::Nozzle,
    Solid::Barrel,
    Solid::Fins,
    Solid::Label,
];

/// The lens barrel: radius and height (mm), between the nozzle's top and the housing.
pub const BARREL: (f32, f32) = (11.0, 8.0);
/// The cooling fins: how many on each side, their thickness, how far they stand out of the housing and how far apart (mm).
pub const FINS: (u32, f32, f32, f32) = (5, 2.5, 5.0, 7.5);

/// The body: 40 x 40 x 60 mm.
pub const BODY: Vec3 = Vec3::new(40.0, 40.0, 60.0);
/// The nozzle cone: radius at the body, radius at the tip and height (mm).
pub const NOZZLE: (f32, f32, f32) = (9.0, 1.5, 14.0);
/// How far the nozzle tip is above the sheet's top when the machine has no Z (mm).
pub const LIFT: f32 = 5.0;
/// The air ring's radius and tube radius (mm).
pub const RING: (f32, f32) = (6.0, 0.6);
/// The beam's width at full power and at none (mm).
pub const BEAM_WIDTH: (f32, f32) = (2.4, 0.9);
/// The sheath around the beam's core: its width at full power and at none (mm); drawn, not physical, so that the beam reads.
pub const SHEATH_WIDTH: (f32, f32) = (7.0, 3.0);
/// The glow disc on the sheet: its radius at full power and the share of it at none (mm, factor).
pub const GLOW: (f32, f32) = (8.0, 0.4);
/// The halo around the glow: its radius at full power and the share of it at none (mm, factor).
pub const HALO: (f32, f32) = (16.0, 0.5);

/// The body as a box above the nozzle, in the head's frame (origin: the nozzle tip).
#[must_use]
pub fn body() -> Part {
    Part::between(
        Vec3::new(-BODY.x / 2.0, -BODY.y / 2.0, NOZZLE.2 + BARREL.1),
        Vec3::new(BODY.x / 2.0, BODY.y / 2.0, NOZZLE.2 + BARREL.1 + BODY.z),
    )
}

/// Whether the run is on a laser machine.
#[must_use]
pub fn is_laser(sim: &Sim) -> bool {
    sim.info.as_ref().is_some_and(|info| info.laser.is_some())
}

/// How far above the machine position the nozzle tip is drawn: [`LIFT`] without a Z axis, else 0 (the tapped Z).
#[must_use]
pub fn lift(sim: &Sim) -> f32 {
    match &sim.info {
        Some(info) if info.laser.is_some() && info.phantom_z => LIFT,
        _ => 0.0,
    }
}

/// The beam's strength, 0 (off) to 1: S / `s_max` while the output is on and S is above 0.
#[must_use]
pub fn beam_strength(sim: &Sim) -> f32 {
    let (on, _, s) = sim.spindle;
    let Some(laser) = sim.info.as_ref().and_then(|info| info.laser.as_ref()) else {
        return 0.0;
    };
    if !machsim_core::LaserSpec::beam_on(on, s) {
        return 0.0;
    }
    // A share between 0 and 1 fits an f32 exactly enough.
    #[allow(clippy::cast_possible_truncation)]
    let strength = laser.fraction(s) as f32;
    strength
}

/// The beam's width for a strength (mm).
#[must_use]
pub fn beam_width(strength: f32) -> f32 {
    BEAM_WIDTH.0 * strength.clamp(0.0, 1.0) + BEAM_WIDTH.1 * (1.0 - strength.clamp(0.0, 1.0))
}

/// The sheath's width for a strength (mm).
#[must_use]
pub fn sheath_width(strength: f32) -> f32 {
    let s = strength.clamp(0.0, 1.0);
    SHEATH_WIDTH.0 * s + SHEATH_WIDTH.1 * (1.0 - s)
}

/// The halo's radius for a strength (mm).
#[must_use]
pub fn halo_radius(strength: f32) -> f32 {
    HALO.0 * (HALO.1 + (1.0 - HALO.1) * strength.clamp(0.0, 1.0))
}

/// The glow's radius for a strength (mm).
#[must_use]
pub fn glow_radius(strength: f32) -> f32 {
    GLOW.0 * (GLOW.1 + (1.0 - GLOW.1) * strength.clamp(0.0, 1.0))
}

/// The beam's length: from the nozzle tip down to the sheet's top (never negative).
#[must_use]
pub fn beam_length(tip_z: f32, sheet_top: f32) -> f32 {
    (tip_z - sheet_top).max(0.0)
}

/// The shortest beam that is drawn (mm): a lit beam is visible also with the tip at or below the sheet's top, as on a laser with a
/// Z axis whose tapped Z is 0 or lower.
pub const BEAM_MIN_LENGTH: f32 = 1.0;

/// The length of the drawn beam: [`beam_length`], at least [`BEAM_MIN_LENGTH`].
#[must_use]
pub fn drawn_beam_length(tip_z: f32, sheet_top: f32) -> f32 {
    beam_length(tip_z, sheet_top).max(BEAM_MIN_LENGTH)
}

/// Whether the air ring is drawn: M8 is on and the machine has air assist.
#[must_use]
pub fn air_ring(sim: &Sim) -> bool {
    sim.coolant.0
        && sim
            .info
            .as_ref()
            .and_then(|info| info.laser.as_ref())
            .is_some_and(|laser| laser.air_assist)
}

/// The S shown the way the readout does: to 0.001, trailing zeros dropped.
#[must_use]
pub fn s_text(s: SpindleS) -> String {
    s.to_string()
}
