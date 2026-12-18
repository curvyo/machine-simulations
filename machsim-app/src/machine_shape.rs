//! The machine's primitive parts as derived from its travel box.
//!
//! Pure, also taking the stock and the rack into account: `scene` computes a [`MachineShape`] at every `Hello` and
//! `visuals` draws its boxes. The table is the machine's own (`MachineInfo.table`, spec mr92 part B): a stock that stands
//! higher is drawn on two risers, one that sits lower is drawn as it is; a laser's bed has no top and lies under its
//! sheet. The gantry spans the travel in X and its beam runs behind the spindle (+Y) and above everything the
//! tool can pass over, so that the beam never hides the tool from the default camera in front. The gantry is the
//! machine frame, drawn only on request (issue 32); the round cutter assembly under the head is `cutter`'s.

use bevy::math::Vec3;

use crate::cutter::Holder;
use crate::tool_shape::SHANK;

/// Size of the holder block under each rack slot, in mm.
pub const HOLDER: Vec3 = Vec3::new(30.0, 30.0, 6.0);
/// Overlaps and contacts are measured with this tolerance (mm).
pub const TOLERANCE: f32 = 1e-3;

/// One box of the machine: its size and its centre, in the frame of the part it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// Edge lengths along X, Y, Z (mm).
    pub size: Vec3,
    /// The centre (mm).
    pub centre: Vec3,
}

impl Part {
    /// The box from `min` to `max`.
    #[must_use]
    pub fn between(min: Vec3, max: Vec3) -> Part {
        Part {
            size: max - min,
            centre: (min + max) / 2.0,
        }
    }

    /// The lowest corner.
    #[must_use]
    pub fn min(&self) -> Vec3 {
        self.centre - self.size / 2.0
    }

    /// The highest corner.
    #[must_use]
    pub fn max(&self) -> Vec3 {
        self.centre + self.size / 2.0
    }

    /// The same box moved by `by`.
    #[must_use]
    pub fn moved(&self, by: Vec3) -> Part {
        Part {
            size: self.size,
            centre: self.centre + by,
        }
    }

    /// Whether the two boxes share volume (touching faces do not count).
    #[must_use]
    pub fn overlaps(&self, other: &Part) -> bool {
        let (a0, a1, b0, b1) = (self.min(), self.max(), other.min(), other.max());
        (a0 - b1).max_element() < -TOLERANCE && (b0 - a1).max_element() < -TOLERANCE
    }
}

/// The table in machine coordinates (mm); `top` is none for a laser, whose bed lies under the sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableBox {
    /// Lowest X and Y.
    pub min: (f32, f32),
    /// Highest X and Y.
    pub max: (f32, f32),
    /// Machine Z of the top face.
    pub top: Option<f32>,
}

impl TableBox {
    /// The table a machine without a `[table]` has: the travel plus 20 mm on every side, its top at the lowest Z.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn around(travel: (Vec3, Vec3)) -> TableBox {
        let margin = machsim_core::table::TABLE_MARGIN.0 as f32;
        TableBox {
            min: (travel.0.x - margin, travel.0.y - margin),
            max: (travel.1.x + margin, travel.1.y + margin),
            top: Some(travel.0.z),
        }
    }
}

/// Width (X) of a riser under the stock's end (mm).
pub const RISER_WIDTH: f32 = 20.0;

/// What the shape is made from: the travel box, the table, and the stock and rack if there are any.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeInput {
    /// The table.
    pub table: TableBox,
    /// Travel minimum and maximum of the tool tip (mm).
    pub travel: (Vec3, Vec3),
    /// The stock box (lowest and highest corner).
    pub stock: Option<(Vec3, Vec3)>,
    /// The tool tips of the first and the last rack slot.
    pub rack: Option<(Vec3, Vec3)>,
}

/// The parts of the machine; each list is in the frame of its moving part (see [`crate::scene::placement`]).
#[derive(Clone, Debug, PartialEq)]
pub struct MachineShape {
    /// Table and rack stand, in machine coordinates; they never move.
    pub base: Vec<Part>,
    /// Side plates and beam, relative to the bridge at (0, Y, 0).
    pub bridge: Vec<Part>,
    /// The plate on the beam's front, relative to the carriage at (X, Y, 0).
    pub carriage: Vec<Part>,
    /// Z plate and spindle body above the cutter assembly, relative to the tool tip.
    pub head: Vec<Part>,
    /// The spindle's diameter (mm); the cutter assembly is sized from it.
    pub spindle: f32,
    /// The two blocks under a stock that stands above the table, in the table's colour; none otherwise.
    pub risers: Vec<Part>,
    /// The table top (Z, mm).
    pub table_top: f32,
    /// The floor: the bottom of the table and the side plates (Z, mm).
    pub floor: f32,
    /// What the shape was made from.
    pub input: ShapeInput,
    /// A laser: the head is [`crate::laser_head`]'s, not a spindle's, and the cutter assembly is not drawn.
    pub laser: bool,
}

/// The smallest box holding both.
#[must_use]
pub fn union(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> (Vec3, Vec3) {
    (a.0.min(b.0), a.1.max(b.1))
}

/// The sizes of the parts, from the larger horizontal travel (mm).
#[derive(Clone, Copy, Debug)]
struct Sizes {
    margin: f32,
    thickness: f32,
    spindle: f32,
    body: f32,
    z_plate: f32,
    carriage: f32,
    /// Depth (Y) and height of the beam.
    beam: (f32, f32),
    /// Width (X) and depth (Y) of a side plate.
    side: (f32, f32),
    /// How far the beam's centre lies behind the tool tip.
    behind: f32,
}

impl Sizes {
    fn of((min, max): (Vec3, Vec3)) -> Sizes {
        let span = (max.x - min.x).max(max.y - min.y);
        let spindle = (0.15 * span).clamp(40.0, 80.0);
        let (z_plate, carriage) = (0.25 * spindle, 0.35 * spindle);
        // A low beam: from the default direction the back of the table (a rack there) stays visible over it.
        let beam = (1.2 * spindle, 0.8 * spindle);
        Sizes {
            margin: (0.06 * span).clamp(10.0, 40.0),
            thickness: (0.08 * span).clamp(20.0, 40.0),
            spindle,
            body: 2.5 * spindle,
            z_plate,
            carriage,
            beam,
            side: (0.4 * spindle, 1.2 * beam.0),
            behind: spindle / 2.0 + z_plate + carriage + beam.0 / 2.0,
        }
    }
}

/// The table: the machine's own, its top at `top`.
fn table_box(input: &ShapeInput, s: Sizes, top: f32) -> (Vec3, Vec3) {
    let table = input.table;
    (
        Vec3::new(table.min.0, table.min.1, top - s.thickness),
        Vec3::new(table.max.0, table.max.1, top),
    )
}

/// Two blocks under the ends of a stock whose bottom is above the table top.
fn risers(stock: Option<(Vec3, Vec3)>, table_top: f32) -> Vec<Part> {
    let Some((low, high)) = stock.filter(|(low, _)| low.z > table_top + TOLERANCE) else {
        return Vec::new();
    };
    let width = RISER_WIDTH.min((high.x - low.x) / 2.0);
    [(low.x, low.x + width), (high.x - width, high.x)]
        .into_iter()
        .map(|(x0, x1)| {
            Part::between(
                Vec3::new(x0, low.y, table_top),
                Vec3::new(x1, high.y, low.z),
            )
        })
        .collect()
}

/// Bottom and top of the beam: above the tool's highest tip, the stock top and the tools standing in the rack.
fn beam_heights(input: &ShapeInput, s: Sizes) -> (f32, f32) {
    let mut under = input.travel.1.z;
    if let Some((_, high)) = input.stock {
        under = under.max(high.z);
    }
    if let Some((first, _)) = input.rack {
        under = under.max(first.z + SHANK + Holder::of(s.spindle).height());
    }
    let bottom = under + 0.15 * s.spindle;
    (bottom, bottom + s.beam.1)
}

/// Side plates beside the table from the floor up, and the beam on them reaching past the carriage at both ends.
fn bridge_parts(
    travel: (Vec3, Vec3),
    table: (Vec3, Vec3),
    s: Sizes,
    (bottom, top): (f32, f32),
) -> Vec<Part> {
    let reach = 0.9 * s.spindle + s.margin;
    let left = (travel.0.x - reach).min(table.0.x) - s.side.0;
    let right = (travel.1.x + reach).max(table.1.x) + s.side.0;
    let plate = |x0: f32| {
        Part::between(
            Vec3::new(x0, s.behind - s.side.1 / 2.0, table.0.z),
            Vec3::new(x0 + s.side.0, s.behind + s.side.1 / 2.0, top),
        )
    };
    vec![
        plate(left),
        plate(right - s.side.0),
        Part::between(
            Vec3::new(left, s.behind - s.beam.0 / 2.0, bottom),
            Vec3::new(right, s.behind + s.beam.0 / 2.0, top),
        ),
    ]
}

/// Z plate and spindle body over the cutter assembly; the Z plate is long enough to reach the carriage from the lowest
/// tip.
fn head_parts(s: Sizes, lowest_tip: f32, (bottom, _): (f32, f32)) -> Vec<Part> {
    let body_bottom = SHANK + Holder::of(s.spindle).height();
    let plate_high = (body_bottom + s.body).max(bottom + s.beam.1 / 2.0 - lowest_tip);
    let r = s.spindle / 2.0;
    vec![
        Part::between(
            Vec3::new(-0.65 * s.spindle, r, SHANK),
            Vec3::new(0.65 * s.spindle, r + s.z_plate, plate_high),
        ),
        Part::between(
            Vec3::new(-r, -r, body_bottom),
            Vec3::new(r, r, body_bottom + s.body),
        ),
    ]
}

impl MachineShape {
    /// Sizes and places every part for `input`.
    #[must_use]
    pub fn new(input: ShapeInput) -> MachineShape {
        let s = Sizes::of(input.travel);
        let lowest = input.travel.0.z;
        // A laser's bed has no top: it lies under the sheet (qrdr).
        let table_top = input
            .table
            .top
            .unwrap_or_else(|| input.stock.map_or(lowest, |(low, _)| low.z));
        let table = table_box(&input, s, table_top);
        let beam = beam_heights(&input, s);

        let mut base = vec![Part::between(table.0, table.1)];
        if let Some((first, last)) = input.rack {
            base.extend(rack_stand(first.min(last), first.max(last), table_top));
        }

        // The carriage plate sits on the beam's front face.
        let front = s.behind - s.beam.0 / 2.0;
        let carriage = Part::between(
            Vec3::new(-0.9 * s.spindle, front - s.carriage, beam.0),
            Vec3::new(0.9 * s.spindle, front, beam.1 + 0.2 * s.spindle),
        );

        MachineShape {
            risers: input
                .table
                .top
                .map_or_else(Vec::new, |top| risers(input.stock, top)),
            base,
            bridge: bridge_parts(input.travel, table, s, beam),
            carriage: vec![carriage],
            head: head_parts(s, lowest, beam),
            spindle: s.spindle,
            table_top,
            floor: table.0.z,
            input,
            laser: false,
        }
    }

    /// The same machine as a laser's: no spindle body or Z plate over the head (the laser head is drawn instead).
    #[must_use]
    pub fn for_laser(mut self) -> MachineShape {
        self.laser = true;
        self.head.clear();
        self
    }

    /// Every part where it is with the tool tip at `tip`.
    #[must_use]
    pub fn parts_at(&self, tip: Vec3) -> Vec<Part> {
        let at = crate::scene::placement(tip);
        let mut parts = self.base.clone();
        parts.extend(self.bridge.iter().map(|part| part.moved(at.bridge)));
        parts.extend(self.carriage.iter().map(|part| part.moved(at.carriage)));
        parts.extend(self.head.iter().map(|part| part.moved(at.head)));
        parts
    }

    /// The box holding what is drawn over the whole travel: with the frame the whole machine, without it the base and
    /// the cutter assembly.
    #[must_use]
    pub fn bounds(&self, frame: bool) -> (Vec3, Vec3) {
        let (min, max) = self.input.travel;
        let mut bounds = self.input.travel;
        if !frame {
            let cutter = Holder::of(self.spindle);
            let (above, reach) = if self.laser {
                let body = crate::laser_head::body();
                (body.max().z + crate::laser_head::LIFT, body.size.x / 2.0)
            } else {
                (SHANK + cutter.height(), cutter.nose_radius)
            };
            let side = Vec3::new(reach, reach, 0.0);
            bounds = union(bounds, (min - side, max + side + Vec3::Z * above));
            for part in &self.base {
                bounds = union(bounds, (part.min(), part.max()));
            }
            return bounds;
        }
        for x in [min.x, max.x] {
            for y in [min.y, max.y] {
                for z in [min.z, max.z] {
                    for part in self.parts_at(Vec3::new(x, y, z)) {
                        bounds = union(bounds, (part.min(), part.max()));
                    }
                }
            }
        }
        bounds
    }
}

/// The bar under the holders and a post at each end down to the table.
fn rack_stand(low: Vec3, high: Vec3, table_top: f32) -> [Part; 3] {
    let bar_top = low.z - HOLDER.z;
    let bar_bottom = bar_top - HOLDER.z;
    let (x0, x1) = (low.x - HOLDER.x, high.x + HOLDER.x);
    let (y0, y1) = (low.y - HOLDER.y / 4.0, high.y + HOLDER.y / 4.0);
    let post = |x: f32| {
        Part::between(
            Vec3::new(x, y0, table_top),
            Vec3::new(x + HOLDER.z, y1, bar_bottom.max(table_top)),
        )
    };
    [
        Part::between(Vec3::new(x0, y0, bar_bottom), Vec3::new(x1, y1, bar_top)),
        post(x0),
        post(x1 - HOLDER.z),
    ]
}
