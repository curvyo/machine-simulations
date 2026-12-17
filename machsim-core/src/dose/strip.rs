//! The beam's footprint along a path: a top-hat strip of the kerf's width, and its overlap with a cell (ADR dnm7, no round caps).

/// The strip between two points, or a disc's equal-area square when they are the same point.
#[derive(Clone, Copy, Debug)]
pub struct Strip {
    corners: [[f64; 2]; 4],
    /// The strip lies along an axis: its box is the strip.
    axis_aligned: bool,
    /// Its area (mm²).
    pub area: f64,
    /// Lowest X and Y of the strip.
    pub min: [f64; 2],
    /// Highest X and Y.
    pub max: [f64; 2],
}

/// Two points closer than this (mm) are one point.
const SAME_POINT: f64 = 1e-12;
/// A direction component below this is zero.
const AXIS: f64 = 1e-9;

impl Strip {
    /// The strip of `width` along `a` to `b`; a point gives a square of the area of the disc of diameter `width`.
    #[must_use]
    pub fn new(a: [f64; 2], b: [f64; 2], width: f64) -> Strip {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        let (corners, axis_aligned) = if len < SAME_POINT {
            let half = width * std::f64::consts::PI.sqrt() / 4.0;
            (
                [
                    [a[0] - half, a[1] - half],
                    [a[0] + half, a[1] - half],
                    [a[0] + half, a[1] + half],
                    [a[0] - half, a[1] + half],
                ],
                true,
            )
        } else {
            let (ux, uy) = (dx / len, dy / len);
            let (nx, ny) = (-uy * width / 2.0, ux * width / 2.0);
            (
                [
                    [a[0] + nx, a[1] + ny],
                    [b[0] + nx, b[1] + ny],
                    [b[0] - nx, b[1] - ny],
                    [a[0] - nx, a[1] - ny],
                ],
                ux.abs() < AXIS || uy.abs() < AXIS,
            )
        };
        let xs = corners.map(|c| c[0]);
        let ys = corners.map(|c| c[1]);
        let fold = |values: [f64; 4], f: fn(f64, f64) -> f64, start: f64| {
            values.into_iter().fold(start, f)
        };
        let min = [fold(xs, f64::min, f64::MAX), fold(ys, f64::min, f64::MAX)];
        let max = [fold(xs, f64::max, f64::MIN), fold(ys, f64::max, f64::MIN)];
        Strip {
            corners,
            axis_aligned,
            area: if len < SAME_POINT {
                (max[0] - min[0]) * (max[1] - min[1])
            } else {
                len * width
            },
            min,
            max,
        }
    }

    /// The area (mm²) of the strip inside the box `[x0, x1] x [y0, y1]`.
    #[must_use]
    pub fn overlap(&self, (x0, y0): (f64, f64), (x1, y1): (f64, f64)) -> f64 {
        if self.axis_aligned {
            let wx = self.max[0].min(x1) - self.min[0].max(x0);
            let wy = self.max[1].min(y1) - self.min[1].max(y0);
            return if wx > 0.0 && wy > 0.0 { wx * wy } else { 0.0 };
        }
        let mut poly = [[0.0; 2]; 12];
        poly[..4].copy_from_slice(&self.corners);
        let mut count = 4;
        for (axis, bound, keep_above) in
            [(0, x0, true), (0, x1, false), (1, y0, true), (1, y1, false)]
        {
            count = clip(&mut poly, count, axis, bound, keep_above);
            if count < 3 {
                return 0.0;
            }
        }
        area(&poly[..count])
    }
}

/// Clips the polygon to one half-plane (Sutherland-Hodgman); returns the new vertex count.
fn clip(
    poly: &mut [[f64; 2]; 12],
    count: usize,
    axis: usize,
    bound: f64,
    keep_above: bool,
) -> usize {
    let inside = |p: [f64; 2]| {
        if keep_above {
            p[axis] >= bound
        } else {
            p[axis] <= bound
        }
    };
    let mut out = [[0.0; 2]; 12];
    let mut n = 0;
    for i in 0..count {
        let (p, q) = (poly[i], poly[(i + 1) % count]);
        if inside(p) {
            out[n] = p;
            n += 1;
        }
        if inside(p) != inside(q) && n < out.len() {
            let t = (bound - p[axis]) / (q[axis] - p[axis]);
            out[n] = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
            n += 1;
        }
    }
    *poly = out;
    n
}

fn area(poly: &[[f64; 2]]) -> f64 {
    let n = poly.len();
    let twice: f64 = (0..n)
        .map(|i| {
            let (p, q) = (poly[i], poly[(i + 1) % n]);
            p[0] * q[1] - q[0] * p[1]
        })
        .sum();
    twice.abs() / 2.0
}

#[cfg(test)]
mod tests {
    use super::Strip;

    #[test]
    fn an_axis_aligned_strip_has_the_area_of_its_box() {
        let strip = Strip::new([0.0, 1.0], [10.0, 1.0], 0.15);
        assert!((strip.area - 1.5).abs() < 1e-12);
        let inside = strip.overlap((2.0, 0.9), (3.0, 1.1));
        assert!((inside - 0.15).abs() < 1e-12, "{inside}");
    }

    #[test]
    fn a_diagonal_strip_adds_up_over_a_grid() {
        let strip = Strip::new([1.0, 1.0], [4.0, 3.0], 0.3);
        let mut sum = 0.0;
        for i in 0..60 {
            for j in 0..60 {
                let (x, y) = (f64::from(i) * 0.1, f64::from(j) * 0.1);
                sum += strip.overlap((x, y), (x + 0.1, y + 0.1));
            }
        }
        assert!((sum - strip.area).abs() < 1e-9, "{sum} {}", strip.area);
        assert!((strip.area - (13.0_f64).sqrt() * 0.3).abs() < 1e-12);
    }

    #[test]
    fn a_point_is_a_disc_sized_square() {
        let strip = Strip::new([5.0, 5.0], [5.0, 5.0], 0.2);
        assert!((strip.area - std::f64::consts::PI * 0.01).abs() < 1e-12);
    }
}
