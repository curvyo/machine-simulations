//! What the camera frames: the work until the camera is moved by hand.

use bevy::math::Vec3;
use bevy::prelude::Resource;

use crate::machine_shape::union;

/// Whether the camera follows the work.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Framing {
    /// Every frame, the camera frames the work from its current direction (the default; `0` returns to it).
    #[default]
    Work,
    /// The camera stays where the mouse, `F` or a view key put it.
    Free,
}

/// The work with room for the cutter over it: `radius` to every side, `height` above (issue 32: the view shows the
/// cutter, so the framing keeps it in the picture wherever it is over the work).
#[must_use]
pub fn with_cutter((min, max): (Vec3, Vec3), height: f32, radius: f32) -> (Vec3, Vec3) {
    let side = Vec3::new(radius, radius, 0.0);
    (min - side, max + side + Vec3::Z * height)
}

/// The box with `point` inside it.
#[must_use]
pub fn with_point((min, max): (Vec3, Vec3), point: Vec3) -> (Vec3, Vec3) {
    (min.min(point), max.max(point))
}

/// The work: the stock and the trail together; the travel box when there is neither.
#[must_use]
pub fn work_box(
    stock: Option<(Vec3, Vec3)>,
    trail: Option<(Vec3, Vec3)>,
    travel: (Vec3, Vec3),
) -> (Vec3, Vec3) {
    match (stock, trail) {
        (Some(stock), Some(trail)) => union(stock, trail),
        (Some(only), None) | (None, Some(only)) => only,
        (None, None) => travel,
    }
}
