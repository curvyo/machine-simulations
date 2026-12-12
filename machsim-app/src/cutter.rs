//! The triangle surfaces of the cutter assembly (tool, collet, collet nut, spindle nose), built from the tool table entry
//! and the spindle size.
//!
//! Pure: `visuals` turns each [`Surface`] into a Bevy mesh once per tool. Every surface is in the tool's frame: the tool
//! axis is Z, the tip at the origin; the collet starts where the tool's stick-out ([`SHANK`]) ends.

use std::f32::consts::{PI, TAU};

use machsim_core::stock::{Tool, ToolKind};

use crate::tool_shape::{SHANK, ToolDetail};

/// Helix angle of the flutes of flat and ball end mills (V-bits have straight flutes).
pub const HELIX_DEGREES: f32 = 30.0;
/// Radius of the flute gullets' bottom (the core) as a share of the cutting radius, for end mills.
pub const CORE: f32 = 0.6;
/// The same for V-bits, whose two straight flutes cut deep into the cone.
pub const V_CORE: f32 = 0.3;
/// Share of each flute's pitch that is land (full radius) behind the cutting edge.
const LAND: f32 = 0.15;
/// How much darker a gullet's bottom is than the land.
const GULLET_DARKENING: f32 = 0.7;
/// Height of the shoulder between the cutting part and the shank per mm of radius it narrows.
const SHOULDER_RISE: f32 = 0.4;
/// Shanks are at most 6 mm and at least 3 mm across (mm, radius).
const SHANK_RADII: (f32, f32) = (1.5, 3.0);
/// Rings around the ball or the V of the tip.
const TIP_RINGS: usize = 12;
/// Turns per second of a running spindle in the view: visible, far below the real speed.
pub const SPIN_TURNS_PER_SECOND: f32 = 1.5;

/// An indexed triangle surface with smooth normals.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Surface {
    /// Vertex positions (mm).
    pub positions: Vec<[f32; 3]>,
    /// Unit normals, one per vertex.
    pub normals: Vec<[f32; 3]>,
    /// Brightness per vertex (1 lit; less deep in a flute), multiplied into the material's colour.
    pub shade: Vec<f32>,
    /// Three indices per triangle, counter-clockwise seen from outside.
    pub indices: Vec<u32>,
}

impl Surface {
    /// Appends `other`, shifting its indices.
    fn append(&mut self, other: Surface) {
        let offset = index(self.positions.len());
        self.positions.extend(other.positions);
        self.normals.extend(other.normals);
        self.shade.extend(other.shade);
        self.indices
            .extend(other.indices.into_iter().map(|i| i + offset));
    }

    /// Smooth normals: the area-weighted face normals around each vertex; a vertex of degenerate faces only points
    /// down (the apex of a ball or V tip).
    fn smooth_normals(&mut self) {
        let mut sums = vec![[0.0_f32; 3]; self.positions.len()];
        for face in self.indices.chunks(3) {
            let [first, second, third] =
                [face[0], face[1], face[2]].map(|i| self.positions[i as usize]);
            let along = [0, 1, 2].map(|k| second[k] - first[k]);
            let across = [0, 1, 2].map(|k| third[k] - first[k]);
            let normal = [
                along[1] * across[2] - along[2] * across[1],
                along[2] * across[0] - along[0] * across[2],
                along[0] * across[1] - along[1] * across[0],
            ];
            for vertex in face {
                let sum = &mut sums[*vertex as usize];
                for k in 0..3 {
                    sum[k] += normal[k];
                }
            }
        }
        self.normals = sums
            .into_iter()
            .map(|sum| {
                let length = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt();
                if length > 1e-12 {
                    sum.map(|value| value / length)
                } else {
                    [0.0, 0.0, -1.0]
                }
            })
            .collect();
    }
}

/// A vertex number as a mesh index.
// invariant: the cutter's surfaces have a few thousand vertices, far below u32::MAX.
#[allow(clippy::cast_possible_truncation)]
fn index(vertex: usize) -> u32 {
    vertex as u32
}

// Segment and ring counts are small; their f32 is exact.
#[allow(clippy::cast_precision_loss)]
fn angle(segment: usize, segments: usize) -> f32 {
    TAU * segment as f32 / segments as f32
}

/// The surface of revolution through rings at `zs`, each with `segments` vertices; `radius(z, angle)` gives the radius
/// and the shade there.
fn lathe(zs: &[f32], segments: usize, radius: impl Fn(f32, f32) -> (f32, f32)) -> Surface {
    let mut surface = Surface::default();
    for &z in zs {
        for s in 0..segments {
            let a = angle(s, segments);
            let (r, shade) = radius(z, a);
            surface.positions.push([r * a.cos(), r * a.sin(), z]);
            surface.shade.push(shade);
        }
    }
    let at = |ring: usize, s: usize| index(ring * segments + s % segments);
    for ring in 0..zs.len().saturating_sub(1) {
        for s in 0..segments {
            let (a, b, c, d) = (
                at(ring, s),
                at(ring, s + 1),
                at(ring + 1, s + 1),
                at(ring + 1, s),
            );
            surface.indices.extend([a, b, c, a, c, d]);
        }
    }
    surface.smooth_normals();
    surface
}

/// A flat cap at `z` between radius `inner` and `outer(angle)`, facing up or down.
fn cap(z: f32, segments: usize, inner: f32, outer: impl Fn(f32) -> f32, up: bool) -> Surface {
    let normal = [0.0, 0.0, if up { 1.0 } else { -1.0 }];
    let mut surface = Surface::default();
    for s in 0..segments {
        let turn = angle(s, segments);
        let (cos, sin) = (turn.cos(), turn.sin());
        let edge = outer(turn);
        surface.positions.push([inner * cos, inner * sin, z]);
        surface.positions.push([edge * cos, edge * sin, z]);
    }
    surface.normals = vec![normal; surface.positions.len()];
    surface.shade = vec![1.0; surface.positions.len()];
    let at = |s: usize, outside: bool| index(2 * (s % segments) + usize::from(outside));
    for s in 0..segments {
        let (i0, o0, i1, o1) = (at(s, false), at(s, true), at(s + 1, false), at(s + 1, true));
        if up {
            surface.indices.extend([i0, o0, o1, i0, o1, i1]);
        } else {
            surface.indices.extend([i0, o1, o0, i0, i1, o1]);
        }
    }
    surface
}

/// The number of flutes drawn: the table's, else two (at most eight).
#[must_use]
pub fn flutes(detail: ToolDetail) -> u32 {
    detail.flutes.unwrap_or(2).clamp(1, 8)
}

// Tool sizes are a few mm, far inside f32's exact range.
#[allow(clippy::cast_possible_truncation)]
fn radius_of(tool: &Tool) -> f32 {
    tool.radius().0 as f32
}

/// The shank radius: the cutting radius, but 3 mm to 6 mm across.
#[must_use]
pub fn shank_radius(tool: &Tool) -> f32 {
    radius_of(tool).clamp(SHANK_RADII.0, SHANK_RADII.1)
}

/// Height of the V tip's cone (0 for the other kinds).
#[must_use]
pub fn tip_height(tool: &Tool) -> f32 {
    match tool.kind() {
        ToolKind::Flat => 0.0,
        ToolKind::Ball => radius_of(tool),
        ToolKind::V => {
            let half = tool.angle().map_or(45.0, |a| a.0 / 2.0);
            // A V of 1 to 179 degrees; its height is a few mm.
            #[allow(clippy::cast_possible_truncation)]
            let height = (tool.radius().0 / half.to_radians().tan()) as f32;
            height
        }
    }
}

/// The fluted length: the table's `length`, else three diameters; at least the tip, and 10 mm short of the collet.
#[must_use]
pub fn cutting_length(tool: &Tool, detail: ToolDetail) -> f32 {
    let r = radius_of(tool);
    // A length of a few mm.
    #[allow(clippy::cast_possible_truncation)]
    let wanted = detail.length.map_or(6.0 * r, |l| l.0 as f32);
    wanted
        .max(tip_height(tool))
        .clamp(r.min(SHANK / 2.0), SHANK - 10.0)
}

/// The outline of the tool (no flutes) at height `z`.
fn envelope(tool: &Tool, z: f32, cutting: f32, runout: f32) -> f32 {
    let r = radius_of(tool);
    let shank = shank_radius(tool);
    let body = match tool.kind() {
        ToolKind::Ball if z < r => (r * r - (r - z) * (r - z)).max(0.0).sqrt(),
        ToolKind::V if z < tip_height(tool) => r * z / tip_height(tool),
        ToolKind::Flat | ToolKind::Ball | ToolKind::V => r,
    };
    // Past the flute run-out a steep shoulder leads to the shank.
    let shoulder = (z - (cutting + runout)) / SHOULDER_RISE;
    if shoulder <= 0.0 {
        body
    } else if shank < r {
        (r - shoulder).max(shank)
    } else {
        (r + shoulder).min(shank)
    }
}

/// The core share of `tool`: [`V_CORE`] for a V-bit, else [`CORE`].
#[must_use]
pub fn core(tool: &Tool) -> f32 {
    match tool.kind() {
        ToolKind::V => V_CORE,
        ToolKind::Flat | ToolKind::Ball => CORE,
    }
}

/// The flute cross-section at `u` (flute pitches, 0 at the cutting edge): 1 on the land, `core` at the gullet bottom.
#[must_use]
pub fn flute_profile(u: f32, core: f32) -> f32 {
    let u = u.rem_euclid(1.0);
    if u < LAND {
        1.0
    } else {
        let t = (u - LAND) / (1.0 - LAND);
        1.0 - (1.0 - core) * (PI * t).sin().powf(0.6)
    }
}

/// Radians the flutes turn per mm of height (right-hand helix; straight for a V-bit).
#[must_use]
pub fn twist_per_mm(tool: &Tool) -> f32 {
    match tool.kind() {
        ToolKind::V => 0.0,
        ToolKind::Flat | ToolKind::Ball => HELIX_DEGREES.to_radians().tan() / radius_of(tool),
    }
}

/// The ring heights of the tool from the tip to the collet.
// Ring counts are small; their f32 is exact.
#[allow(clippy::cast_precision_loss)]
fn tool_rings(tool: &Tool, cutting: f32, runout: f32, segments: usize) -> Vec<f32> {
    let r = radius_of(tool);
    let mut zs = Vec::new();
    let rings = TIP_RINGS as f32;
    match tool.kind() {
        ToolKind::Flat => zs.push(0.0),
        ToolKind::Ball => {
            zs.extend((0..=TIP_RINGS).map(|k| r * (1.0 - (k as f32 / rings * PI / 2.0).cos())));
        }
        ToolKind::V => {
            let h = tip_height(tool);
            zs.extend((0..=TIP_RINGS).map(|k| h * k as f32 / rings));
        }
    }
    // Along the flutes, one ring per segment of twist (at most 0.5 mm apart).
    let twist = twist_per_mm(tool);
    let step = if twist > 0.0 {
        (angle(1, segments) / twist).min(0.5)
    } else {
        (cutting / 8.0).max(0.5)
    };
    let mut z = zs.last().copied().unwrap_or(0.0);
    while z + step < cutting {
        z += step;
        zs.push(z);
    }
    zs.extend((1..=4_u8).map(|k| cutting + runout * f32::from(k) / 4.0));
    let shoulder = (r - shank_radius(tool)).abs() * SHOULDER_RISE;
    if shoulder > 1e-3 {
        zs.push(cutting + runout + shoulder);
    }
    zs.push(SHANK);
    zs.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    zs
}

/// The tool from its tip to the collet: helical flutes over the cutting length, the tip shape of its kind, the shank.
#[must_use]
pub fn tool_surface(tool: &Tool, detail: ToolDetail) -> Surface {
    let n = flutes(detail);
    // invariant: at most 8 flutes.
    let segments = (16 * n as usize).max(32);
    let cutting = cutting_length(tool, detail);
    let runout = (0.5 * radius_of(tool)).max(1.0);
    let twist = twist_per_mm(tool);
    let core = core(tool);
    // Radius and shade: the gullets are darker towards their bottom, as little light reaches into them.
    let radius = |z: f32, a: f32| {
        let fade = (1.0 - (z - cutting) / runout).clamp(0.0, 1.0);
        // invariant: at most 8 flutes.
        #[allow(clippy::cast_precision_loss)]
        let u = (a - twist * z) * n as f32 / TAU;
        let depth = (1.0 - flute_profile(u, core)) * fade;
        (
            envelope(tool, z, cutting, runout) * (1.0 - depth),
            1.0 - GULLET_DARKENING * depth / (1.0 - core),
        )
    };
    let zs = tool_rings(tool, cutting, runout, segments);
    // Hard edges where the V's cone ends and where the shoulder begins and ends: separate pieces, no shared normals.
    let shoulder = (radius_of(tool) - shank_radius(tool)).abs() * SHOULDER_RISE;
    let mut edges = vec![cutting + runout, cutting + runout + shoulder];
    if tool.kind() == ToolKind::V {
        edges.push(tip_height(tool));
    }
    let mut surface = Surface::default();
    let mut from = 0;
    for (index, z) in zs.iter().enumerate() {
        let edge = edges.iter().any(|e| (e - z).abs() < 1e-4);
        if index + 1 == zs.len() || (edge && index > from) {
            surface.append(lathe(&zs[from..=index], segments, radius));
            from = index;
        }
    }
    if tool.kind() == ToolKind::Flat {
        surface.append(cap(0.0, segments, 0.0, |a| radius(0.0, a).0, false));
    }
    let shank = shank_radius(tool);
    surface.append(cap(SHANK, segments, 0.0, |_| shank, true));
    surface
}

/// The sizes of the collet, the collet nut and the spindle nose for a spindle of `diameter` (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Holder {
    /// Height of the collet's end below the nut.
    pub collet: f32,
    /// Height of the nut.
    pub nut: f32,
    /// Half the nut's width across its flats.
    pub nut_radius: f32,
    /// Height of the spindle nose.
    pub nose: f32,
    /// Radius of the spindle nose.
    pub nose_radius: f32,
}

impl Holder {
    /// The holder of a spindle `diameter` mm across.
    #[must_use]
    pub fn of(diameter: f32) -> Holder {
        Holder {
            collet: 0.06 * diameter,
            nut: 0.28 * diameter,
            nut_radius: 0.22 * diameter,
            nose: 0.35 * diameter,
            nose_radius: 0.42 * diameter,
        }
    }

    /// From the collet's end to the top of the nose.
    #[must_use]
    pub fn height(&self) -> f32 {
        self.collet + self.nut + self.nose
    }

    /// The radius of the collet's end and of its top under the nut, for a shank of `shank` radius.
    fn collet_radii(&self, shank: f32) -> (f32, f32) {
        let room = (self.nut_radius - shank).max(1.0);
        (shank + 0.3 * room, shank + 0.55 * room)
    }
}

/// The collet's end standing out under the nut: a short taper with eight slits, its face round the shank.
#[must_use]
pub fn collet_surface(holder: Holder, shank: f32) -> Surface {
    let segments = 64;
    let (low, high) = holder.collet_radii(shank);
    let (z0, z1) = (SHANK, SHANK + holder.collet);
    let slit = |a: f32| {
        let u = (a * 8.0 / TAU).rem_euclid(1.0);
        if u < 0.06 { 0.15 } else { 0.0 }
    };
    let outer = |z: f32, a: f32| {
        let r = low + (high - low) * (z - z0) / (z1 - z0);
        r - slit(a) * (r - shank)
    };
    let mut surface = lathe(&[z0, z1], segments, |z, a| {
        (outer(z, a), 1.0 - 2.0 * slit(a))
    });
    surface.append(cap(z0, segments, shank, |a| outer(z0, a), false));
    surface
}

/// The hexagonal collet nut over the collet.
#[must_use]
pub fn nut_surface(holder: Holder, shank: f32) -> Surface {
    let segments = 48;
    let flats = holder.nut_radius;
    let hex = move |a: f32| {
        let sector = PI / 3.0;
        flats / ((a.rem_euclid(sector)) - sector / 2.0).cos()
    };
    let z0 = SHANK + holder.collet;
    let z1 = z0 + holder.nut;
    let mut surface = lathe(&[z0, z1], segments, |_, a| (hex(a), 1.0));
    surface.append(cap(z0, segments, holder.collet_radii(shank).1, hex, false));
    surface.append(cap(z1, segments, 0.0, hex, true));
    surface
}

/// The spindle nose above the nut: a short cylinder with a chamfered lower edge.
#[must_use]
pub fn nose_surface(holder: Holder) -> Surface {
    let segments = 64;
    let z0 = SHANK + holder.collet + holder.nut;
    let z1 = z0 + holder.nose;
    let chamfer = 0.1 * holder.nose;
    let r = holder.nose_radius;
    let mut surface = lathe(&[z0, z0 + chamfer, z1], segments, |z, _| {
        let radius = if z < z0 + chamfer / 2.0 {
            r - chamfer
        } else {
            r
        };
        (radius, 1.0)
    });
    surface.append(cap(z0, segments, 0.0, |_| r - chamfer, false));
    surface.append(cap(z1, segments, 0.0, |_| r, true));
    surface
}

/// Radians per second the drawn cutter turns about +Z: clockwise from above for `M3`, counter-clockwise for `M4`.
#[must_use]
pub fn spin_rate(on: bool, ccw: bool) -> f32 {
    match (on, ccw) {
        (false, _) => 0.0,
        (true, false) => -TAU * SPIN_TURNS_PER_SECOND,
        (true, true) => TAU * SPIN_TURNS_PER_SECOND,
    }
}
