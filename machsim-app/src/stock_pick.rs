//! Picking, handles, dragging and snapping of the stock block as pure functions of camera, viewport and job values
//! (spec hzak, ADR note "picking without a new dependency").

use bevy::math::{Vec2, Vec3};
use machsim_core::Mm;
use machsim_core::job::StockValues;

use crate::camera::{FOV_Y_DEGREES, OrbitCamera};

/// Side of a handle on screen.
pub const HANDLE_PX: f32 = 10.0;
/// How near an edge must be to a line on screen to snap to it.
pub const SNAP_PX: f32 = 8.0;
/// A press and release this close together is a click.
pub const CLICK_PX: f32 = 3.0;
/// The grid dragged edges snap to (mm).
pub const GRID_MM: f64 = 1.0;
/// The smallest length or width a drag leaves (mm).
pub const MIN_SIZE_MM: f64 = 1.0;
/// How far from a handle's centre a press still picks it.
const PICK_RADIUS_PX: f32 = HANDLE_PX / 2.0 + 2.0;

/// Half the vertical field of view as a tangent: how far up the view reaches per unit of depth.
fn tan_y() -> f32 {
    (FOV_Y_DEGREES.to_radians() / 2.0).tan()
}

/// The 3D view as the pointer sees it: the camera and the window rectangle it draws into (logical pixels).
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// The orbit camera.
    pub camera: OrbitCamera,
    /// Top left corner of the viewport in the window.
    pub origin: Vec2,
    /// Size of the viewport.
    pub size: Vec2,
}

impl View {
    fn aspect(&self) -> f32 {
        self.size.x / self.size.y
    }

    /// Where a point of the scene (mm) appears in the window; `None` behind the camera.
    #[must_use]
    pub fn project(&self, point: Vec3) -> Option<Vec2> {
        let transform = self.camera.transform();
        let local = transform.rotation.inverse() * (point - transform.translation);
        let depth = -local.z;
        if depth <= f32::EPSILON {
            return None;
        }
        let ndc = Vec2::new(
            local.x / (depth * tan_y() * self.aspect()),
            local.y / (depth * tan_y()),
        );
        Some(Vec2::new(
            self.origin.x + (ndc.x * 0.5 + 0.5) * self.size.x,
            self.origin.y + (0.5 - ndc.y * 0.5) * self.size.y,
        ))
    }

    /// The ray through a window position: its origin and unit direction.
    #[must_use]
    pub fn ray(&self, screen: Vec2) -> (Vec3, Vec3) {
        let ndc = Vec2::new(
            (screen.x - self.origin.x) / self.size.x * 2.0 - 1.0,
            1.0 - (screen.y - self.origin.y) / self.size.y * 2.0,
        );
        let transform = self.camera.transform();
        let local = Vec3::new(ndc.x * tan_y() * self.aspect(), ndc.y * tan_y(), -1.0);
        (
            transform.translation,
            (transform.rotation * local).normalize(),
        )
    }

    /// Where the ray through `screen` meets the plane at height `z` (mm); `None` when it does not.
    #[must_use]
    pub fn on_plane(&self, screen: Vec2, z: f32) -> Option<Vec2> {
        let (origin, direction) = self.ray(screen);
        if direction.z.abs() < 1e-6 {
            return None;
        }
        let t = (z - origin.z) / direction.z;
        (t > 0.0).then(|| {
            let hit = origin + direction * t;
            Vec2::new(hit.x, hit.y)
        })
    }

    /// Millimetres one pixel is wide at the depth of `point`.
    #[must_use]
    pub fn mm_per_px(&self, point: Vec3) -> f32 {
        let transform = self.camera.transform();
        let depth = -(transform.rotation.inverse() * (point - transform.translation)).z;
        2.0 * depth.max(f32::EPSILON) * tan_y() / self.size.y
    }

    /// Whether a window position is inside the viewport.
    #[must_use]
    pub fn contains(&self, screen: Vec2) -> bool {
        screen.cmpge(self.origin).all() && screen.cmple(self.origin + self.size).all()
    }
}

/// One of the eight handles of the selected block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// Lowest X and Y.
    SouthWest,
    /// Highest X, lowest Y.
    SouthEast,
    /// Lowest X, highest Y.
    NorthWest,
    /// Highest X and Y.
    NorthEast,
    /// Lowest X.
    West,
    /// Highest X.
    East,
    /// Lowest Y.
    South,
    /// Highest Y.
    North,
}

/// The handles, corners first so that a corner wins over the edge handle next to it on a small block.
pub const HANDLES: [Handle; 8] = [
    Handle::SouthWest,
    Handle::SouthEast,
    Handle::NorthWest,
    Handle::NorthEast,
    Handle::West,
    Handle::East,
    Handle::South,
    Handle::North,
];

impl Handle {
    /// Which side of the block the handle moves on each axis: -1 the low edge, 0 none, 1 the high edge.
    fn sides(self) -> (i8, i8) {
        match self {
            Handle::SouthWest => (-1, -1),
            Handle::SouthEast => (1, -1),
            Handle::NorthWest => (-1, 1),
            Handle::NorthEast => (1, 1),
            Handle::West => (-1, 0),
            Handle::East => (1, 0),
            Handle::South => (0, -1),
            Handle::North => (0, 1),
        }
    }
}

/// Where a handle sits on the block's top (machine mm).
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn handle_point(stock: &StockValues, handle: Handle) -> Vec2 {
    let (sx, sy) = handle.sides();
    let along =
        |low: Mm, size: Mm, side: i8| (low.0 + size.0 * (f64::from(side) + 1.0) / 2.0) as f32;
    Vec2::new(
        along(stock.x, stock.length, sx),
        along(stock.y, stock.width, sy),
    )
}

/// What a press landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The block's top face.
    Body,
    /// A handle of the selected block.
    Handle(Handle),
}

/// What is under the pointer: a handle (only while the block is `selected`), else the top face.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn hit_test(view: &View, stock: &StockValues, cursor: Vec2, selected: bool) -> Option<Hit> {
    let top = stock.top_z.0 as f32;
    if selected {
        let near = |handle: &Handle| {
            let at = handle_point(stock, *handle);
            view.project(Vec3::new(at.x, at.y, top))
                .is_some_and(|screen| screen.distance(cursor) <= PICK_RADIUS_PX)
        };
        if let Some(handle) = HANDLES.iter().find(|handle| near(handle)) {
            return Some(Hit::Handle(*handle));
        }
    }
    let at = view.on_plane(cursor, top)?;
    let (x, y) = (f64::from(at.x), f64::from(at.y));
    let inside = x >= stock.x.0
        && x <= stock.x.0 + stock.length.0
        && y >= stock.y.0
        && y <= stock.y.0 + stock.width.0;
    inside.then_some(Hit::Body)
}

/// What a drag grabbed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragKind {
    /// The whole block.
    Move,
    /// One edge or corner.
    Resize(Handle),
}

/// A line a dragged edge snapped to, drawn dashed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    /// The line is `X = at` (a vertical line in the top view); else `Y = at`.
    pub on_x: bool,
    /// Where (machine mm).
    pub at: f64,
}

/// What snapping and keeping inside the travel use.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The travel on X (mm).
    pub x: (f64, f64),
    /// The travel on Y (mm).
    pub y: (f64, f64),
    /// How near (mm) an edge must be to a line to snap to it.
    pub threshold: f64,
    /// Snap to the grid and the lines (Alt turns it off).
    pub snap: bool,
}

/// The block while dragged, and the guides to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct Dragged {
    /// The block as the drag leaves it.
    pub stock: StockValues,
    /// The lines it snapped to.
    pub guides: Vec<Guide>,
}

/// The lines an edge snaps to on one axis: the travel's limits and centre, and the machine origin.
fn lines(travel: (f64, f64)) -> [f64; 4] {
    [travel.0, travel.0.midpoint(travel.1), travel.1, 0.0]
}

fn on_grid(value: f64) -> f64 {
    (value / GRID_MM).round() * GRID_MM
}

/// The nearest of `lines` within `threshold` of `value`.
fn nearest_line(value: f64, lines: &[f64], threshold: f64) -> Option<f64> {
    lines
        .iter()
        .copied()
        .map(|line| (line, (line - value).abs()))
        .filter(|(_, distance)| *distance <= threshold)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(line, _)| line)
}

/// A block edge pair `(low, low + size)` moved by `delta`: the new low edge and the line it snapped to.
fn move_axis(
    low: f64,
    size: f64,
    delta: f64,
    travel: (f64, f64),
    limits: &Limits,
) -> (f64, Option<f64>) {
    let mut new = low + delta;
    let mut guide = None;
    if limits.snap {
        // Either edge may meet a line: (line, the low edge that puts the edge on it, how far it is now).
        let best = lines(travel)
            .into_iter()
            .flat_map(|line| {
                [
                    (line, line, (new - line).abs()),
                    (line, line - size, (new + size - line).abs()),
                ]
            })
            .filter(|(_, _, distance)| *distance <= limits.threshold)
            .min_by(|a, b| a.2.total_cmp(&b.2));
        match best {
            Some((line, snapped, _)) => {
                new = snapped;
                guide = Some(line);
            }
            None => new = on_grid(new),
        }
    }
    // The block never moves farther out of the travel than it was.
    let (lowest, highest) = (travel.0.min(low), (travel.1 - size).max(low));
    (new.clamp(lowest, highest), guide)
}

/// One edge moved by `delta`, the opposite edge `fixed`; `high` says it is the high edge. Returns the edge and the
/// line it snapped to.
fn resize_axis(
    edge: f64,
    fixed: f64,
    high: bool,
    delta: f64,
    travel: (f64, f64),
    limits: &Limits,
) -> (f64, Option<f64>) {
    let mut new = edge + delta;
    let mut guide = None;
    if limits.snap {
        match nearest_line(new, &lines(travel), limits.threshold) {
            Some(line) => {
                new = line;
                guide = Some(line);
            }
            None => new = on_grid(new),
        }
    }
    new = new.clamp(travel.0.min(edge), travel.1.max(edge));
    new = if high {
        new.max(fixed + MIN_SIZE_MM)
    } else {
        new.min(fixed - MIN_SIZE_MM)
    };
    (new, guide)
}

/// The block `start` dragged by `delta` (machine mm on the block's top plane), snapped and kept inside the travel.
#[must_use]
pub fn drag(start: &StockValues, kind: DragKind, delta: (f64, f64), limits: &Limits) -> Dragged {
    let mut stock = *start;
    let mut guides = Vec::new();
    let (x0, y0) = (start.x.0, start.y.0);
    let (x1, y1) = (x0 + start.length.0, y0 + start.width.0);
    let (sx, sy) = match kind {
        DragKind::Move => (None, None),
        DragKind::Resize(handle) => (Some(handle.sides().0), Some(handle.sides().1)),
    };
    let mut note = |on_x: bool, at: Option<f64>| {
        if let Some(at) = at {
            guides.push(Guide { on_x, at });
        }
    };
    match (kind, sx, sy) {
        (DragKind::Move, ..) => {
            let (x, gx) = move_axis(x0, start.length.0, delta.0, limits.x, limits);
            let (y, gy) = move_axis(y0, start.width.0, delta.1, limits.y, limits);
            (stock.x, stock.y) = (Mm(x), Mm(y));
            note(true, gx);
            note(false, gy);
        }
        (DragKind::Resize(_), sx, sy) => {
            for (side, on_x) in [(sx, true), (sy, false)] {
                let (low, high, travel, d) = if on_x {
                    (x0, x1, limits.x, delta.0)
                } else {
                    (y0, y1, limits.y, delta.1)
                };
                let Some(side) = side.filter(|s| *s != 0) else {
                    continue;
                };
                let (moved, fixed) = if side > 0 { (high, low) } else { (low, high) };
                let (edge, guide) = resize_axis(moved, fixed, side > 0, d, travel, limits);
                let (new_low, new_high) = if side > 0 { (low, edge) } else { (edge, high) };
                if on_x {
                    (stock.x, stock.length) = (Mm(new_low), Mm(new_high - new_low));
                } else {
                    (stock.y, stock.width) = (Mm(new_low), Mm(new_high - new_low));
                }
                note(on_x, guide);
            }
        }
    }
    Dragged { stock, guides }
}

/// The block moved by whole millimetres (an arrow key press); no snapping.
#[must_use]
pub fn nudge(stock: &StockValues, dx: f64, dy: f64) -> StockValues {
    StockValues {
        x: Mm(stock.x.0 + dx),
        y: Mm(stock.y.0 + dy),
        ..*stock
    }
}
