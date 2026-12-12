//! The lowest point of a tool's surface above one cell centre while the tip moves along a straight segment.
//!
//! The tool surface over a point at horizontal distance `d` from the axis is `z_tip + f(d)`, `f` convex and rising
//! (flat, ball, V). Along the segment `z_tip` is linear and `d` is convex, so `g(s) = z(s) + f(d(s))` is convex on the
//! interval of `s` where the point is within the radius; its minimum is the stationary point (closed form per kind)
//! clamped to that interval.

use super::tool::{Tool, ToolKind};

/// Horizontal segment lengths below this (mm) count as a vertical move.
const VERTICAL: f64 = 1e-9;
/// A cell centre this far (mm) beyond the radius still counts as touched (floating-point slack, far below 1 um).
const REACH: f64 = 1e-9;

/// A straight move of the tool tip, in mm.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Segment {
    from: [f64; 3],
    delta: [f64; 3],
    /// Squared horizontal length.
    a: f64,
}

impl Segment {
    pub(crate) fn new(from: [f64; 3], to: [f64; 3]) -> Segment {
        let delta = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        Segment {
            from,
            delta,
            a: delta[0] * delta[0] + delta[1] * delta[1],
        }
    }

    pub(crate) fn lowest_z(&self) -> f64 {
        self.from[2].min(self.from[2] + self.delta[2])
    }

    /// Horizontal bounds (min x, min y, max x, max y) of the segment.
    pub(crate) fn xy_bounds(&self) -> [f64; 4] {
        let (x0, y0) = (self.from[0], self.from[1]);
        let (x1, y1) = (x0 + self.delta[0], y0 + self.delta[1]);
        [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
    }
}

/// The lowest tool surface over the point (`x`, `y`) during the move, or `None` if the tool never reaches it.
// The names follow the derivation in the module comment.
#[allow(clippy::many_single_char_names)]
pub(crate) fn lowest_surface(tool: &Tool, segment: &Segment, x: f64, y: f64) -> Option<f64> {
    let r = tool.radius().0;
    let (px, py) = (x - segment.from[0], y - segment.from[1]);
    let (z0, dz) = (segment.from[2], segment.delta[2]);
    if segment.a <= VERTICAL * VERTICAL {
        let d = px.hypot(py);
        return (d <= r + REACH).then(|| z0.min(z0 + dz) + tool.surface(d));
    }
    let a = segment.a;
    // Closest approach of the point to the horizontal line, as a segment parameter, and the distance there.
    let s_near = (px * segment.delta[0] + py * segment.delta[1]) / a;
    let h2 = (px * px + py * py - a * s_near * s_near).max(0.0);
    let reach = r + REACH;
    if h2 > reach * reach {
        return None;
    }
    let half = ((reach * reach - h2) / a).sqrt();
    let (lo, hi) = ((s_near - half).max(0.0), (s_near + half).min(1.0));
    if lo > hi {
        return None;
    }
    let s = stationary(tool, a, h2, dz, s_near).clamp(lo, hi);
    let u = s - s_near;
    let d = (a * u * u + h2).sqrt();
    Some(z0 + dz * s + tool.surface(d))
}

/// The unconstrained minimiser of `g` (may lie outside `[0, 1]`; infinite when `g` is monotone).
fn stationary(tool: &Tool, a: f64, h2: f64, dz: f64, s_near: f64) -> f64 {
    // With `dz` = 0 every branch gives `s_near` or, for the flat bottom, a point of equal height.
    let downhill = -dz.signum();
    match tool.kind() {
        // Flat bottom: only the tip height matters, so the lowest end of the interval.
        ToolKind::Flat => downhill * f64::INFINITY,
        ToolKind::Ball => {
            let r = tool.radius().0;
            let rho = (r * r - h2).max(0.0).sqrt();
            s_near + downhill * dz.abs() * rho / (a * (a + dz * dz)).sqrt()
        }
        ToolKind::V => {
            let k = tool.slope();
            let steep = k * k * a - dz * dz;
            if steep > 0.0 {
                s_near + downhill * dz.abs() * h2.sqrt() / (a * steep).sqrt()
            } else {
                // The tip sinks faster than the cone flank rises: `g` falls all the way.
                downhill * f64::INFINITY
            }
        }
    }
}
