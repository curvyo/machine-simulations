//! Picking, dragging and snapping of the touch plate and the tool setter as pure functions of camera, viewport, pad and
//! job values (spec hzak criterion 28). The plate moves on the stock's top and stays wholly on it; the setter moves on
//! the table inside the travel.

use bevy::math::{Vec2, Vec3};
use machsim_core::Mm;
use machsim_core::job::{JobValues, Point, StockValues};
use machsim_core::probe::Probes;

use crate::stock_pick::{GRID_MM, Guide, Limits, View};

/// Which pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadKind {
    /// The touch plate lying on the stock.
    Plate,
    /// The tool setter standing on the table.
    Setter,
}

/// A pad as the picking sees it: its centre and size on the table and the height of its top face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PadShape {
    /// Which pad.
    pub kind: PadKind,
    /// Centre (machine mm).
    pub centre: (f64, f64),
    /// Size along X and Y (a setter's diameter twice).
    pub size: (f64, f64),
    /// The top face's height.
    pub top_z: f64,
}

impl PadShape {
    /// The lowest and highest X and Y: `(x0, y0, x1, y1)`.
    #[must_use]
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        let (cx, cy) = self.centre;
        let (hx, hy) = (self.size.0 / 2.0, self.size.1 / 2.0);
        (cx - hx, cy - hy, cx + hx, cy + hy)
    }

    fn contains(&self, at: (f64, f64)) -> bool {
        let (cx, cy) = self.centre;
        let (hx, hy) = (self.size.0 / 2.0, self.size.1 / 2.0);
        match self.kind {
            PadKind::Plate => (at.0 - cx).abs() <= hx && (at.1 - cy).abs() <= hy,
            PadKind::Setter => (at.0 - cx).hypot(at.1 - cy) <= hx,
        }
    }

    /// The pad with its centre at `at`.
    #[must_use]
    pub fn at(&self, at: (f64, f64)) -> PadShape {
        PadShape {
            centre: at,
            ..*self
        }
    }
}

/// The pads `Hello` tells, plate first.
#[must_use]
pub fn pads_of(probes: &Probes) -> Vec<PadShape> {
    let mut pads = Vec::new();
    if let Some(plate) = probes.plate {
        pads.push(PadShape {
            kind: PadKind::Plate,
            centre: (plate.x.0, plate.y.0),
            size: (plate.width.0, plate.depth.0),
            top_z: plate.top_z.0,
        });
    }
    if let Some(setter) = probes.setter {
        pads.push(PadShape {
            kind: PadKind::Setter,
            centre: (setter.x.0, setter.y.0),
            size: (setter.diameter.0, setter.diameter.0),
            top_z: setter.top_z.0,
        });
    }
    pads
}

/// The pad of `kind` among `pads`.
#[must_use]
pub fn pad_of(pads: &[PadShape], kind: PadKind) -> Option<PadShape> {
    pads.iter().find(|pad| pad.kind == kind).copied()
}

/// The pad under the cursor: the top face of each is tested in its own plane, the plate first (it lies on the stock).
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn hit_pad(view: &View, pads: &[PadShape], cursor: Vec2) -> Option<PadKind> {
    pads.iter()
        .find(|pad| {
            view.on_plane(cursor, pad.top_z as f32)
                .is_some_and(|at| pad.contains((f64::from(at.x), f64::from(at.y))))
        })
        .map(|pad| pad.kind)
}

/// Where the pad's top face outline is on the screen: its four corners in drawing order (a setter's bounding square).
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn outline(view: &View, pad: &PadShape) -> Option<[Vec2; 4]> {
    let (x0, y0, x1, y1) = pad.bounds();
    let z = pad.top_z as f32;
    let corner = |x: f64, y: f64| view.project(Vec3::new(x as f32, y as f32, z));
    Some([
        corner(x0, y0)?,
        corner(x1, y0)?,
        corner(x1, y1)?,
        corner(x0, y1)?,
    ])
}

/// One axis of a pad moved by `delta`: the new centre and the line it snapped to. `lines` are where an edge or the
/// centre may snap to; the pad stays between `low` and `high` (when it does not fit, at their middle).
fn move_axis(
    centre: f64,
    size: f64,
    delta: f64,
    (low, high): (f64, f64),
    lines: &[f64],
    limits: &Limits,
) -> (f64, Option<f64>) {
    let mut new = centre + delta;
    let mut guide = None;
    if limits.snap {
        let half = size / 2.0;
        // Either edge or the centre may meet a line: (line, the centre that puts it there, how far it is now).
        let best = lines
            .iter()
            .flat_map(|line| {
                [
                    (*line, *line, (new - line).abs()),
                    (*line, line - half, (new + half - line).abs()),
                    (*line, line + half, (new - half - line).abs()),
                ]
            })
            .filter(|(_, _, distance)| *distance <= limits.threshold)
            .min_by(|a, b| a.2.total_cmp(&b.2));
        match best {
            Some((line, snapped, _)) => {
                new = snapped;
                guide = Some(line);
            }
            None => new = (new / GRID_MM).round() * GRID_MM,
        }
    }
    let (lowest, highest) = (low + size / 2.0, high - size / 2.0);
    if lowest > highest {
        return (f64::midpoint(low, high), None);
    }
    (new.clamp(lowest, highest), guide)
}

/// The pad as a drag by `delta` (machine mm on the pad's plane) leaves it, and the guides to draw. The plate stays on
/// `stock` and snaps to its edges and centre lines, the setter stays inside the travel and snaps to its limits, centre
/// lines and the machine origin.
#[must_use]
pub fn drag_pad(
    pad: &PadShape,
    delta: (f64, f64),
    stock: Option<&StockValues>,
    limits: &Limits,
) -> (PadShape, Vec<Guide>) {
    let ((x_low, x_high), (y_low, y_high), x_lines, y_lines) = match (pad.kind, stock) {
        (PadKind::Plate, Some(stock)) => {
            let (x0, y0) = (stock.x.0, stock.y.0);
            let (x1, y1) = (x0 + stock.length.0, y0 + stock.width.0);
            (
                (x0, x1),
                (y0, y1),
                vec![x0, f64::midpoint(x0, x1), x1],
                vec![y0, f64::midpoint(y0, y1), y1],
            )
        }
        _ => (
            limits.x,
            limits.y,
            vec![
                limits.x.0,
                f64::midpoint(limits.x.0, limits.x.1),
                limits.x.1,
                0.0,
            ],
            vec![
                limits.y.0,
                f64::midpoint(limits.y.0, limits.y.1),
                limits.y.1,
                0.0,
            ],
        ),
    };
    let (x, gx) = move_axis(
        pad.centre.0,
        pad.size.0,
        delta.0,
        (x_low, x_high),
        &x_lines,
        limits,
    );
    let (y, gy) = move_axis(
        pad.centre.1,
        pad.size.1,
        delta.1,
        (y_low, y_high),
        &y_lines,
        limits,
    );
    let mut guides = Vec::new();
    if let Some(at) = gx {
        guides.push(Guide { on_x: true, at });
    }
    if let Some(at) = gy {
        guides.push(Guide { on_x: false, at });
    }
    (pad.at((x, y)), guides)
}

/// The job values with the pad's centre set (whole micrometres, as the fields show it).
#[must_use]
pub fn with_pad(values: &JobValues, kind: PadKind, centre: (f64, f64)) -> JobValues {
    let round = |value: f64| Mm((value * 1000.0).round() / 1000.0);
    let point = Some(Point {
        x: round(centre.0),
        y: round(centre.1),
    });
    let mut out = values.clone();
    match kind {
        PadKind::Plate => out.plate = point,
        PadKind::Setter => out.setter = point,
    }
    out
}

/// `new` (an edit of `old`) with the plate carried along when the block moved and the plate lay on it: the plate moves
/// by the same amount in the same job. `plate_size` is the plate's width and depth; without one nothing follows.
#[must_use]
pub fn follow_stock(
    old: &JobValues,
    mut new: JobValues,
    plate_size: Option<(f64, f64)>,
) -> JobValues {
    let (Some(before), Some(after), Some(plate), Some((width, depth))) =
        (old.stock, new.stock, old.plate, plate_size)
    else {
        return new;
    };
    let moved = (after.x.0 - before.x.0, after.y.0 - before.y.0);
    let resized = (after.length != before.length) || (after.width != before.width);
    // The edit must leave the plate where it was: a plate that is moved by the same edit is the edit's own.
    if resized || moved == (0.0, 0.0) || new.plate != old.plate {
        return new;
    }
    let tolerance = 1e-6;
    let (hx, hy) = (width / 2.0, depth / 2.0);
    let lies_on = plate.x.0 - hx >= before.x.0 - tolerance
        && plate.x.0 + hx <= before.x.0 + before.length.0 + tolerance
        && plate.y.0 - hy >= before.y.0 - tolerance
        && plate.y.0 + hy <= before.y.0 + before.width.0 + tolerance;
    if lies_on {
        let round = |value: f64| Mm((value * 1000.0).round() / 1000.0);
        new.plate = Some(Point {
            x: round(plate.x.0 + moved.0),
            y: round(plate.y.0 + moved.1),
        });
    }
    new
}
