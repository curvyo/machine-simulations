//! Spec m585 criteria 4 to 7: golden cuts through step events and `StockRun`, against numbers from geometry.
//!
//! Every expected depth and volume here is derived by hand from the tool shape and the path (see the criterion text);
//! none is recorded from the code. Depth is the cell height below Z 0.

use std::f64::consts::PI;

use machsim_core::cut::{StockRun, ToolTable};
use machsim_core::stock::{Stock, Tool};
use machsim_core::{Degrees, Machine, Mm, ToolNumber};

use crate::stock::test_stock;
use crate::support::polyline_events;

/// Cuts `points` with `tool` as T1 on the golden test stock.
pub fn cut(tool: Tool, points: &[[f64; 3]]) -> Stock {
    let mut table = ToolTable::new();
    table.insert(ToolNumber(1), tool);
    let mut run = StockRun::new(&Machine::generic_3axis(), test_stock(), table);
    run.feed(&polyline_events(points, 1)).unwrap();
    run.stock().clone()
}

/// Every cell: centre (x, y) and depth in mm.
fn cells(stock: &Stock) -> impl Iterator<Item = (f64, f64, f64)> + '_ {
    (0..stock.ny()).flat_map(move |j| {
        (0..stock.nx()).map(move |i| {
            let (x, y) = stock.cell_centre(i, j);
            (x.0, y.0, -stock.height(i, j).unwrap().to_mm().0)
        })
    })
}

fn within_percent(actual: f64, expected: f64, percent: f64) {
    assert!(
        (actual - expected).abs() <= expected * percent / 100.0,
        "volume {actual} mm^3, expected {expected} within {percent} %"
    );
}

/// Checks depth `expected(d)` for cells with `d <= inner`, unchanged for `d > outer`; `d` from `distance`.
fn profile(
    stock: &Stock,
    distance: impl Fn(f64, f64) -> f64,
    inner: f64,
    outer: f64,
    expected: impl Fn(f64) -> f64,
    tolerance: f64,
) {
    let mut checked = 0;
    for (x, y, depth) in cells(stock) {
        let d = distance(x, y);
        if d <= inner {
            let want = expected(d);
            assert!(
                (depth - want).abs() <= tolerance,
                "cell ({x}, {y}) at {d:.4}: depth {depth}, expected {want:.4}"
            );
            checked += 1;
        } else if d > outer {
            assert!(
                depth == 0.0,
                "cell ({x}, {y}) at {d:.4} is cut {depth} deep"
            );
        }
    }
    assert!(checked > 0);
}

/// Horizontal distance from (x, y) to the segment `a`..`b`.
fn segment_distance(x: f64, y: f64, a: [f64; 3], b: [f64; 3]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((x - a[0]) * dx + (y - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (x - a[0] - t * dx).hypot(y - a[1] - t * dy)
}

fn drill(tool: Tool, depth: f64) -> Stock {
    cut(
        tool,
        &[[30.0, 30.0, 5.0], [30.0, 30.0, -depth], [30.0, 30.0, 5.0]],
    )
}

fn from_hole(x: f64, y: f64) -> f64 {
    (x - 30.0).hypot(y - 30.0)
}

#[test]
fn c04_pocket_with_a_flat_6_mm() {
    let mut path = vec![[43.0, 43.0, 5.0], [43.0, 43.0, -3.0]];
    let rows = [43.0, 46.0, 49.0, 52.0, 55.0, 57.0];
    for (n, y) in rows.iter().enumerate() {
        let (start, end) = if n % 2 == 0 {
            (43.0, 57.0)
        } else {
            (57.0, 43.0)
        };
        path.push([start, *y, -3.0]);
        path.push([end, *y, -3.0]);
    }
    path.push([43.0, 57.0, 5.0]);
    let stock = cut(Tool::flat(Mm(6.0)).unwrap(), &path);
    let from_rectangle = |x: f64, y: f64| {
        let dx = (43.0 - x).max(x - 57.0).max(0.0);
        let dy = (43.0 - y).max(y - 57.0).max(0.0);
        dx.hypot(dy)
    };
    // Spec finding: a zig-zag joins the rows only at alternate ends, so beside a row end without a join (for
    // example (40.25, 44.25), 2.75 mm from the rectangle but 3.02 mm from the path) the flat 6 mm tool leaves a
    // scallop. Full depth is checked where the tool centre-line passes within 2.9 mm; the unchanged band beyond
    // 3.1 mm of the rectangle and the volume are checked as written.
    let bottom: Vec<[f64; 3]> = path[1..path.len() - 1].to_vec();
    let from_path = |x: f64, y: f64| {
        bottom
            .windows(2)
            .map(|pair| segment_distance(x, y, pair[0], pair[1]))
            .fold(f64::INFINITY, f64::min)
    };
    profile(&stock, from_path, 2.9, f64::INFINITY, |_| 3.0, 0.01);
    profile(&stock, from_rectangle, 0.0, 3.1 - 1e-9, |_| 3.0, 0.01);
    // 400 mm^2 less four corners of (1 - pi/4) 3^2 mm^2, times 3 mm.
    let expected = (400.0 - 4.0 * (1.0 - PI / 4.0) * 9.0) * 3.0;
    assert!((expected - 1176.8).abs() < 0.1);
    within_percent(stock.removed_volume().0, expected, 1.5);
}

#[test]
fn c05_drill_flat_6_mm_to_z_minus_8() {
    let stock = drill(Tool::flat(Mm(6.0)).unwrap(), 8.0);
    profile(&stock, from_hole, 2.9, 3.1 - 1e-9, |_| 8.0, 0.01);
    within_percent(stock.removed_volume().0, PI * 9.0 * 8.0, 3.0);
}

#[test]
fn c05_drill_ball_6_mm_to_z_minus_3() {
    let stock = drill(Tool::ball(Mm(6.0)).unwrap(), 3.0);
    profile(&stock, from_hole, 3.0, 3.0, |d| (9.0 - d * d).sqrt(), 0.01);
    let (i, j) = (60, 60);
    assert_eq!(stock.cell_centre(i, j), (Mm(30.25), Mm(30.25)));
    let depth = -stock.height(i, j).unwrap().to_mm().0;
    assert!((depth - 2.979).abs() <= 0.01, "{depth}");
    within_percent(stock.removed_volume().0, 2.0 / 3.0 * PI * 27.0, 4.0);
}

#[test]
fn c05_drill_v_90_degrees_10_mm_to_z_minus_4() {
    let stock = drill(Tool::v(Mm(10.0), Degrees(90.0)).unwrap(), 4.0);
    profile(&stock, from_hole, 4.0, 4.0, |d| 4.0 - d, 0.01);
    let depth = -stock.height(60, 60).unwrap().to_mm().0;
    assert!((depth - 3.646).abs() <= 0.01, "{depth}");
    within_percent(stock.removed_volume().0, PI * 16.0 * 4.0 / 3.0, 4.0);
}

#[test]
fn c06_full_circle_with_a_ball_4_mm() {
    let mut path = vec![[70.0, 50.0, 5.0], [70.0, 50.0, -2.0]];
    let pieces = 3600;
    for k in 1..=pieces {
        let angle = 2.0 * PI * f64::from(k) / f64::from(pieces);
        path.push([50.0 + 20.0 * angle.cos(), 50.0 + 20.0 * angle.sin(), -2.0]);
    }
    path.push([70.0, 50.0, 5.0]);
    let stock = cut(Tool::ball(Mm(4.0)).unwrap(), &path);
    let from_circle = |x: f64, y: f64| ((x - 50.0).hypot(y - 50.0) - 20.0).abs();
    let depth = |e: f64| (4.0 - e * e).max(0.0).sqrt();
    profile(&stock, from_circle, 1.9, 2.1, depth, 0.02);
    // Spec finding: at the groove's rim the ball surface is steep (d depth / d e = e / sqrt(4 - e^2), 17 at
    // e = 1.9965), and the step path itself lies up to half a step (0.002 mm) off the circle per axis, so
    // 0.02 mm of depth cannot hold there. For 1.9 < e <= 2 the depth is checked against the profile at
    // e +- one step (0.004 mm), plus 0.02 mm.
    for (x, y, actual) in cells(&stock) {
        let e = from_circle(x, y);
        if e > 1.9 && e <= 2.0 {
            let (low, high) = (depth(e + 0.004), depth(e - 0.004));
            assert!(
                actual >= low - 0.02 && actual <= high + 0.02,
                "cell ({x}, {y}) at {e:.4}: depth {actual}, expected {low:.4} to {high:.4}"
            );
        }
    }
    // 2 pi 20 mm times a half disc of radius 2.
    let expected = 2.0 * PI * 20.0 * (PI * 4.0 / 2.0);
    assert!((expected - 789.6).abs() < 0.1);
    within_percent(stock.removed_volume().0, expected, 3.0);
}

fn v_line(angle: f64) -> Stock {
    cut(
        Tool::v(Mm(10.0), Degrees(angle)).unwrap(),
        &[
            [20.0, 50.0, 5.0],
            [20.0, 50.0, -2.0],
            [80.0, 50.0, -2.0],
            [80.0, 50.0, 5.0],
        ],
    )
}

fn from_line(x: f64, y: f64) -> f64 {
    let dx = (20.0 - x).max(x - 80.0).max(0.0);
    dx.hypot(y - 50.0)
}

#[test]
fn c07_v_carve_line_90_degrees() {
    let stock = v_line(90.0);
    for (x, y, depth) in cells(&stock) {
        if (y == 49.75 || y == 50.25) && (22.0..=78.0).contains(&x) {
            assert!((depth - 1.75).abs() <= 0.01, "({x}, {y}): {depth}");
        }
    }
    profile(&stock, from_line, 2.0, 2.1, |e| 2.0 - e, 0.01);
    // 60 mm times a triangle of width 4 and depth 2, plus a cone of radius 2 and height 2.
    let expected = 60.0 * 4.0 + PI * 4.0 * 2.0 / 3.0;
    assert!((expected - 248.4).abs() < 0.1);
    within_percent(stock.removed_volume().0, expected, 3.0);
}

#[test]
fn c07_v_carve_line_60_degrees() {
    let stock = v_line(60.0);
    let slope = 1.0 / 30_f64.to_radians().tan();
    profile(
        &stock,
        from_line,
        2.0,
        2.1,
        |e| (2.0 - e * slope).max(0.0),
        0.01,
    );
}
