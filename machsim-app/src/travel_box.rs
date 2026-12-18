//! The travel box as lines and a label: which edges lie below the table top, and what the label says.
//!
//! Pure (spec mr92 part B, ux-notes "3D view"): `visuals` draws the segments (the part below the table dashed) and the
//! overlay paints the label.

use bevy::math::Vec3;

/// A height this close (mm) to the table top counts as at it.
const TOLERANCE: f32 = 1e-3;

/// One straight piece of the travel box's outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeSegment {
    /// One end.
    pub from: Vec3,
    /// The other end.
    pub to: Vec3,
    /// The piece lies below the table top: it is drawn dashed, as if behind the table.
    pub below_table: bool,
}

/// Every piece of the box's twelve edges. A vertical edge that crosses `table_top` is split there; without a table top (a
/// laser) nothing is below it.
#[must_use]
pub fn travel_edges(min: Vec3, max: Vec3, table_top: Option<f32>) -> Vec<EdgeSegment> {
    let mut out = Vec::with_capacity(16);
    let corner = |x: bool, y: bool, z: f32| {
        Vec3::new(
            if x { max.x } else { min.x },
            if y { max.y } else { min.y },
            z,
        )
    };
    let below = |z: f32| table_top.is_some_and(|top| z < top - TOLERANCE);
    for z in [min.z, max.z] {
        for (a, b) in [
            ((false, false), (true, false)),
            ((true, false), (true, true)),
            ((true, true), (false, true)),
            ((false, true), (false, false)),
        ] {
            out.push(EdgeSegment {
                from: corner(a.0, a.1, z),
                to: corner(b.0, b.1, z),
                below_table: below(z),
            });
        }
    }
    for (x, y) in [(false, false), (true, false), (true, true), (false, true)] {
        let split = table_top.filter(|top| *top > min.z + TOLERANCE && *top < max.z - TOLERANCE);
        let mut pieces = vec![(min.z, max.z)];
        if let Some(top) = split {
            pieces = vec![(min.z, top), (top, max.z)];
        }
        for (low, high) in pieces {
            // A piece below the top: its middle is under it.
            out.push(EdgeSegment {
                from: corner(x, y, low),
                to: corner(x, y, high),
                below_table: below(f32::midpoint(low, high)),
            });
        }
    }
    out
}

/// A length with at most one decimal and no trailing zero (`203.2`, `145`).
fn length(value: f32) -> String {
    let text = format!("{value:.1}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The label at the box: `Travel 560 × 910 × 145 mm`, without Z for a machine that has none, and ` · 80 below the table`
/// when part of the box lies below the table top.
#[must_use]
pub fn travel_label(min: Vec3, max: Vec3, table_top: Option<f32>, with_z: bool) -> String {
    let size = max - min;
    let mut sizes = vec![length(size.x), length(size.y)];
    if with_z {
        sizes.push(length(size.z));
    }
    let mut text = format!("Travel {} mm", sizes.join(" × "));
    if let Some(top) = table_top.filter(|top| *top > min.z + TOLERANCE) {
        text = format!("{text} · {} below the table", length(top - min.z));
    }
    text
}
