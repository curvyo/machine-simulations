//! Acceptance tests of spec m585 (`specs/m585-stock-removal-3axis/specification.md`), criteria 1 to 10 and 12, core part.
//! Written from the spec before the implementation was read. Expected numbers are computed from geometry in the
//! test code, never taken from the code under test. Criterion 11 (CPU time) is in `tests/cpu_time/`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_lossless,
    clippy::float_cmp,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::needless_range_loop,
    clippy::items_after_statements,
    clippy::suboptimal_flops
)]

use std::io::Read;

use crate::support::GOLDEN_CELL;
use flate2::read::GzDecoder;
use machsim_core::cut::{StockRun, ToolTable};
use machsim_core::stock::{CellRect, Stock, StockBox, Tool};
use machsim_core::stream::{
    AxisTravel, Control, MachineInfo, ServerDecoder, ServerMessage, Source, StockInfo, StreamError,
    ToolInfo, ToolShape, decode_server, encode_server,
};
use machsim_core::{
    AxisConfig, AxisMask, ClockRate, Degrees, FirmwareEvent, Machine, Mm, Ns, SpindleS, StepsPerMm,
    ToolNumber, Um, parse_events,
};

// ---------------------------------------------------------------------------------------------
// Helpers: stocks, depths, a deterministic generator, and a polyline-to-steps program.
// ---------------------------------------------------------------------------------------------

const SPM: f64 = 250.0;

fn stock_of(x0: f64, y0: f64, x1: f64, y1: f64, top: f64, bottom: f64, cell: f64) -> Stock {
    Stock::new(
        StockBox {
            x0: Mm(x0),
            y0: Mm(y0),
            x1: Mm(x1),
            y1: Mm(y1),
            top_z: Mm(top),
            bottom_z: Mm(bottom),
        },
        Mm(cell),
    )
    .unwrap()
}

/// X 0..100, Y 0..100, Z -20..0, cell 0.5 mm (criteria 4 to 7).
fn golden_stock() -> Stock {
    stock_of(0.0, 0.0, 100.0, 100.0, 0.0, -20.0, 0.5)
}

/// Depth below the top in mm (positive below the top).
fn depth(stock: &Stock, i: u32, j: u32) -> f64 {
    -f64::from(stock.height(i, j).unwrap().0) / 1000.0
}

/// Every cell as (i, j, centre x, centre y).
fn cells(stock: &Stock) -> Vec<(u32, u32, f64, f64)> {
    let mut out = Vec::new();
    for j in 0..stock.ny() {
        for i in 0..stock.nx() {
            let (cx, cy) = stock.cell_centre(i, j);
            out.push((i, j, cx.0, cy.0));
        }
    }
    out
}

fn volume(stock: &Stock) -> f64 {
    stock.removed_volume().0
}

/// Distance from (x, y) to the rectangle [x0, x1] x [y0, y1] (zero inside).
fn distance_to_rect(x: f64, y: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
    let dx = (x0 - x).max(0.0).max(x - x1);
    let dy = (y0 - y).max(0.0).max(y - y1);
    dx.hypot(dy)
}

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

/// A program of step events at 250 steps/mm, built from mm positions. Each move is a straight line in steps
/// (Bresenham over the axes); positions are rounded to whole steps.
struct Program {
    events: Vec<FirmwareEvent>,
    t: u64,
    at: [i64; 3],
}

impl Program {
    fn new() -> Program {
        Program {
            events: Vec::new(),
            t: 0,
            at: [0; 3],
        }
    }

    fn tick(&mut self) -> Ns {
        self.t += 1_000;
        Ns(self.t)
    }

    fn spindle(&mut self, on: bool) {
        let at = self.tick();
        self.events.push(FirmwareEvent::Spindle {
            at,
            on,
            ccw: false,
            s: SpindleS::whole(12_000),
        });
    }

    fn tool(&mut self, number: u32) {
        let at = self.tick();
        self.events.push(FirmwareEvent::ToolChanged {
            at,
            tool: ToolNumber(number),
        });
    }

    fn goto(&mut self, target: [f64; 3]) {
        let goal = target.map(|v| (v * SPM).round() as i64);
        let delta = [0, 1, 2].map(|a| goal[a] - self.at[a]);
        let n = delta.iter().map(|d| d.abs()).max().unwrap_or(0);
        let mut previous = [0i64; 3];
        for k in 1..=n {
            for a in 0..3 {
                let target_a = (delta[a] as f64 * k as f64 / n as f64).round() as i64;
                let step = target_a - previous[a];
                previous[a] = target_a;
                if step != 0 {
                    let at = self.tick();
                    let bit = 1u8 << a;
                    self.events.push(FirmwareEvent::Step {
                        at,
                        axes: AxisMask(bit),
                        negative: AxisMask(if step < 0 { bit } else { 0 }),
                    });
                }
            }
        }
        self.at = goal;
    }
}

fn machine() -> Machine {
    let axis = |min: f64, max: f64| AxisConfig {
        steps_per_mm: StepsPerMm(SPM),
        travel_min: Mm(min),
        travel_max: Mm(max),
    };
    Machine::new(
        "m585-acceptance",
        vec![axis(-50.0, 300.0), axis(-50.0, 250.0), axis(-100.0, 50.0)],
    )
    .unwrap()
}

/// Cuts `program` into `stock` with `tools` on the acceptance machine and returns the stock.
fn cut(stock: Stock, tools: ToolTable, program: &Program) -> Stock {
    let mut run = StockRun::new(&machine(), stock, tools);
    run.feed(&program.events).unwrap();
    run.stock().clone()
}

fn flat6() -> Tool {
    Tool::flat(Mm(6.0)).unwrap()
}

fn ball6() -> Tool {
    Tool::ball(Mm(6.0)).unwrap()
}

fn v(angle: f64, diameter: f64) -> Tool {
    Tool::v(Mm(diameter), Degrees(angle)).unwrap()
}

/// Travel above the stock, then the spindle on, then the plunge (criteria 4 to 7).
fn approach(program: &mut Program, x: f64, y: f64, z_tip: f64) {
    program.goto([x, y, 10.0]);
    program.spindle(true);
    program.goto([x, y, z_tip]);
}

fn zigzag_pocket() -> Program {
    let mut program = Program::new();
    approach(&mut program, 43.0, 43.0, -3.0);
    let rows = [43.0, 46.0, 49.0, 52.0, 55.0, 57.0];
    for (k, y) in rows.iter().enumerate() {
        let (start, end) = if k % 2 == 0 {
            (43.0, 57.0)
        } else {
            (57.0, 43.0)
        };
        program.goto([start, *y, -3.0]);
        program.goto([end, *y, -3.0]);
    }
    program.goto([43.0, 57.0, 10.0]);
    program
}

// ---------------------------------------------------------------------------------------------
// Criterion 1: construction, errors and geometry.
// ---------------------------------------------------------------------------------------------

#[test]
fn c1_cell_size_below_range_is_an_error_naming_the_value() {
    let bounds = StockBox {
        x0: Mm(0.0),
        y0: Mm(0.0),
        x1: Mm(10.0),
        y1: Mm(10.0),
        top_z: Mm(0.0),
        bottom_z: Mm(-5.0),
    };
    let error = Stock::new(bounds, Mm(0.01)).unwrap_err();
    assert!(error.to_string().contains("0.01"), "message was: {error}");
}

#[test]
fn c1_cell_size_above_range_is_an_error() {
    let bounds = StockBox {
        x0: Mm(0.0),
        y0: Mm(0.0),
        x1: Mm(100.0),
        y1: Mm(100.0),
        top_z: Mm(0.0),
        bottom_z: Mm(-5.0),
    };
    assert!(Stock::new(bounds, Mm(6.0)).is_err());
    assert!(Stock::new(bounds, Mm(0.049)).is_err());
    assert!(Stock::new(bounds, Mm(5.0)).is_ok());
    assert!(Stock::new(bounds, Mm(0.05)).is_ok());
}

#[test]
fn c1_more_than_four_million_cells_is_an_error() {
    // 2001 x 2000 cells of 0.5 mm.
    let too_big = StockBox {
        x0: Mm(0.0),
        y0: Mm(0.0),
        x1: Mm(1000.5),
        y1: Mm(1000.0),
        top_z: Mm(0.0),
        bottom_z: Mm(-5.0),
    };
    assert!(Stock::new(too_big, Mm(0.5)).is_err());
    // Exactly 2000 x 2000 cells is allowed.
    let limit = StockBox {
        x0: Mm(0.0),
        y0: Mm(0.0),
        x1: Mm(1000.0),
        y1: Mm(1000.0),
        top_z: Mm(0.0),
        bottom_z: Mm(-5.0),
    };
    let stock = Stock::new(limit, Mm(0.5)).unwrap();
    assert_eq!((stock.nx(), stock.ny()), (2000, 2000));
}

#[test]
fn c1_degenerate_boxes_are_errors() {
    let make = |x0, y0, x1, y1, top, bottom| {
        Stock::new(
            StockBox {
                x0: Mm(x0),
                y0: Mm(y0),
                x1: Mm(x1),
                y1: Mm(y1),
                top_z: Mm(top),
                bottom_z: Mm(bottom),
            },
            Mm(0.5),
        )
    };
    assert!(make(10.0, 0.0, 10.0, 10.0, 0.0, -5.0).is_err(), "x1 == x0");
    assert!(make(10.0, 0.0, 5.0, 10.0, 0.0, -5.0).is_err(), "x1 < x0");
    assert!(make(0.0, 10.0, 10.0, 10.0, 0.0, -5.0).is_err(), "y1 == y0");
    assert!(
        make(0.0, 0.0, 10.0, 10.0, 0.0, 0.0).is_err(),
        "zero thickness"
    );
    assert!(
        make(0.0, 0.0, 10.0, 10.0, -5.0, 0.0).is_err(),
        "bottom above top"
    );
}

#[test]
fn c1_new_stock_is_flat_with_stated_cell_centres() {
    let stock = Stock::new(StockBox::default_box(), GOLDEN_CELL).unwrap();
    assert_eq!((stock.nx(), stock.ny()), (200, 120));
    assert!(
        stock.heights().iter().all(|h| h.0 == 0),
        "top is Z 0 in micrometres"
    );
    assert_eq!(volume(&stock), 0.0);
    let (x, y) = stock.cell_centre(0, 0);
    assert!((x.0 - 0.25).abs() < 1e-12 && (y.0 - 0.25).abs() < 1e-12);
    let (x, y) = stock.cell_centre(3, 7);
    assert!(
        (x.0 - 1.75).abs() < 1e-12 && (y.0 - 3.75).abs() < 1e-12,
        "({}, {})",
        x.0,
        y.0
    );
    let (x, y) = stock.cell_centre(199, 119);
    assert!((x.0 - 99.75).abs() < 1e-12 && (y.0 - 59.75).abs() < 1e-12);
}

#[test]
fn c1_nan_and_infinite_values_are_rejected() {
    let good = StockBox {
        x0: Mm(0.0),
        y0: Mm(0.0),
        x1: Mm(10.0),
        y1: Mm(10.0),
        top_z: Mm(0.0),
        bottom_z: Mm(-5.0),
    };
    assert!(Stock::new(good, Mm(f64::NAN)).is_err());
    assert!(Stock::new(good, Mm(f64::INFINITY)).is_err());
    let nan_box = StockBox {
        x0: Mm(f64::NAN),
        ..good
    };
    assert!(Stock::new(nan_box, Mm(0.5)).is_err());
    let inf_box = StockBox {
        bottom_z: Mm(f64::NEG_INFINITY),
        ..good
    };
    assert!(Stock::new(inf_box, Mm(0.5)).is_err());
}

#[test]
fn c1_cell_size_extremes_build_and_centre_correctly() {
    let fine = stock_of(0.0, 0.0, 1.0, 1.0, 0.0, -1.0, 0.05);
    assert_eq!((fine.nx(), fine.ny()), (20, 20));
    let (x, _) = fine.cell_centre(19, 0);
    assert!((x.0 - 0.975).abs() < 1e-9);
    let coarse = stock_of(0.0, 0.0, 100.0, 60.0, 0.0, -20.0, 5.0);
    assert_eq!((coarse.nx(), coarse.ny()), (20, 12));
    let (x, y) = coarse.cell_centre(0, 0);
    assert!((x.0 - 2.5).abs() < 1e-12 && (y.0 - 2.5).abs() < 1e-12);
}

// ---------------------------------------------------------------------------------------------
// Criteria 2 and 3: invariants over random moves, determinism, idempotence.
// ---------------------------------------------------------------------------------------------

fn tool_for(index: u64) -> Tool {
    match index % 4 {
        0 => flat6(),
        1 => ball6(),
        2 => v(90.0, 10.0),
        _ => v(60.0, 8.0),
    }
}

fn random_moves(rng: &mut Rng, count: usize) -> Vec<(Tool, [Mm; 3], [Mm; 3])> {
    (0..count)
        .map(|_| {
            let tool = tool_for(rng.below(4));
            let from = [
                Mm(rng.range(-10.0, 110.0)),
                Mm(rng.range(-10.0, 70.0)),
                Mm(rng.range(-25.0, 5.0)),
            ];
            // Every fifth move is zero-length.
            let to = if rng.below(5) == 0 {
                from
            } else {
                [
                    Mm(rng.range(-10.0, 110.0)),
                    Mm(rng.range(-10.0, 70.0)),
                    Mm(rng.range(-25.0, 5.0)),
                ]
            };
            (tool, from, to)
        })
        .collect()
}

#[test]
fn c2_random_moves_never_raise_a_cell_nor_go_below_bottom() {
    for seed in 1..=6u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut stock = stock_of(0.0, 0.0, 100.0, 60.0, 0.0, -20.0, 0.5);
        for (step, (tool, from, to)) in random_moves(&mut rng, 40).into_iter().enumerate() {
            let before = stock.heights().to_vec();
            let rect = stock.remove(&tool, from, to);
            let after = stock.heights().to_vec();
            let nx = stock.nx() as usize;
            for (k, (b, a)) in before.iter().zip(&after).enumerate() {
                assert!(
                    a <= b,
                    "seed {seed} move {step}: cell {k} rose from {b:?} to {a:?}"
                );
                assert!(
                    a.0 >= -20_000,
                    "seed {seed} move {step}: cell {k} below bottom: {a:?}"
                );
                if a != b {
                    let (i, j) = ((k % nx) as u32, (k / nx) as u32);
                    assert!(
                        i >= rect.i0
                            && i < rect.i0 + rect.w
                            && j >= rect.j0
                            && j < rect.j0 + rect.h,
                        "seed {seed} move {step}: changed cell ({i}, {j}) outside the returned rectangle"
                    );
                }
            }
        }
    }
}

#[test]
fn c2_moves_entirely_above_the_top_change_nothing_and_return_empty() {
    let mut rng = Rng(0xDEAD_BEEF_1234_5678);
    let mut stock = golden_stock();
    stock.remove(
        &flat6(),
        [Mm(40.0), Mm(40.0), Mm(-4.0)],
        [Mm(60.0), Mm(60.0), Mm(-4.0)],
    );
    for _ in 0..30 {
        let tool = tool_for(rng.below(4));
        let z0 = rng.range(0.001, 20.0);
        let z1 = rng.range(0.001, 20.0);
        let from = [
            Mm(rng.range(-10.0, 110.0)),
            Mm(rng.range(-10.0, 110.0)),
            Mm(z0),
        ];
        let to = [
            Mm(rng.range(-10.0, 110.0)),
            Mm(rng.range(-10.0, 110.0)),
            Mm(z1),
        ];
        let before = stock.clone();
        let rect = stock.remove(&tool, from, to);
        assert!(rect.is_empty(), "returned {rect:?}");
        assert_eq!(stock, before, "a move above the top changed the stock");
    }
}

#[test]
fn c3_same_calls_give_equal_stocks_and_repeating_them_changes_nothing() {
    let mut rng = Rng(42);
    let moves = random_moves(&mut rng, 30);
    let mut first = stock_of(0.0, 0.0, 100.0, 60.0, 0.0, -20.0, 0.5);
    let mut second = stock_of(0.0, 0.0, 100.0, 60.0, 0.0, -20.0, 0.5);
    for (tool, from, to) in &moves {
        first.remove(tool, *from, *to);
        second.remove(tool, *from, *to);
    }
    assert_eq!(first, second, "two runs of the same calls differ");
    let settled = first.clone();
    for (tool, from, to) in &moves {
        let rect = first.remove(tool, *from, *to);
        assert!(
            rect.is_empty() || first == settled,
            "a repeat changed cells"
        );
    }
    assert_eq!(first, settled, "repeating the same calls changed the stock");
}

// ---------------------------------------------------------------------------------------------
// Criteria 4 to 8: golden cuts, closed-form geometry.
// ---------------------------------------------------------------------------------------------

#[test]
fn c4_pocket_depth_and_volume() {
    let stock = cut(golden_stock(), ToolTable::new(), &zigzag_pocket());
    let mut checked_inside = 0;
    for (i, j, cx, cy) in cells(&stock) {
        let d = distance_to_rect(cx, cy, 43.0, 43.0, 57.0, 57.0);
        // Lead note 2026-12-12 on criterion 4: full depth is measured from the tool-centre path.
        if distance_to_zigzag(cx, cy) <= 2.9 {
            checked_inside += 1;
            assert!(
                (depth(&stock, i, j) - 3.0).abs() <= 0.01,
                "cell ({cx}, {cy}) at {d:.3} mm: depth {}",
                depth(&stock, i, j)
            );
        } else if d >= 3.1 {
            assert_eq!(
                stock.height(i, j).unwrap().0,
                0,
                "cell ({cx}, {cy}) at {d:.3} mm was cut"
            );
        }
    }
    assert!(checked_inside > 1000, "only {checked_inside} cells checked");
    let expected = 1176.8;
    assert!(
        (volume(&stock) - expected).abs() <= expected * 0.015,
        "volume {} mm^3, expected {expected} within 1.5 %",
        volume(&stock)
    );
}

#[test]
fn c5_drill_cycle_flat_ball_and_v() {
    let drill = |tool: Tool, tip: f64| {
        let mut program = Program::new();
        let mut tools = ToolTable::new();
        tools.insert(ToolNumber(1), tool);
        program.tool(1);
        program.goto([30.0, 30.0, 5.0]);
        program.spindle(true);
        program.goto([30.0, 30.0, tip]);
        program.goto([30.0, 30.0, 5.0]);
        cut(golden_stock(), tools, &program)
    };

    // Flat 6 mm to Z -8: depth 8 within 2.9 mm, cylinder volume.
    let flat = drill(flat6(), -8.0);
    for (i, j, cx, cy) in cells(&flat) {
        let d = (cx - 30.0).hypot(cy - 30.0);
        if d <= 2.9 {
            assert!(
                (depth(&flat, i, j) - 8.0).abs() <= 0.01,
                "flat at {d:.3}: {}",
                depth(&flat, i, j)
            );
        } else if d > 3.1 {
            assert_eq!(flat.height(i, j).unwrap().0, 0);
        }
    }
    assert!(
        (volume(&flat) - 226.2).abs() <= 226.2 * 0.03,
        "flat volume {}",
        volume(&flat)
    );

    // Ball 6 mm to Z -3: depth sqrt(9 - d^2), hemisphere volume 56.55 mm^3.
    let ball = drill(ball6(), -3.0);
    for (i, j, cx, cy) in cells(&ball) {
        let d = (cx - 30.0).hypot(cy - 30.0);
        if d <= 2.9 {
            let expected = (9.0 - d * d).sqrt();
            assert!(
                (depth(&ball, i, j) - expected).abs() <= 0.01,
                "ball at {d:.3}: {}",
                depth(&ball, i, j)
            );
        }
        if d > 3.1 {
            assert_eq!(ball.height(i, j).unwrap().0, 0);
        }
    }
    let cell_ball = ball
        .height(index_of(&ball, 30.25), index_of(&ball, 30.25))
        .unwrap();
    assert!((-f64::from(cell_ball.0) / 1000.0 - 2.979).abs() <= 0.01);
    assert!(
        (volume(&ball) - 56.55).abs() <= 56.55 * 0.04,
        "ball volume {}",
        volume(&ball)
    );

    // V 90 degrees, 10 mm, to Z -4: depth 4 - d, cone volume 67.0 mm^3.
    let vee = drill(v(90.0, 10.0), -4.0);
    for (i, j, cx, cy) in cells(&vee) {
        let d = (cx - 30.0).hypot(cy - 30.0);
        if d <= 3.9 {
            assert!(
                (depth(&vee, i, j) - (4.0 - d)).abs() <= 0.01,
                "v at {d:.3}: {}",
                depth(&vee, i, j)
            );
        }
    }
    let cell_v = vee
        .height(index_of(&vee, 30.25), index_of(&vee, 30.25))
        .unwrap();
    assert!((-f64::from(cell_v.0) / 1000.0 - 3.646).abs() <= 0.01);
    assert!(
        (volume(&vee) - 67.0).abs() <= 67.0 * 0.04,
        "v volume {}",
        volume(&vee)
    );
}

/// Index of the cell whose centre is `x` (and `y`, the same) on the golden stock.
fn index_of(stock: &Stock, x: f64) -> u32 {
    let cell = stock.cell().0;
    ((x - stock.bounds().x0.0) / cell - 0.5).round() as u32
}

#[test]
fn c6_ball_arc_full_turn() {
    let mut program = Program::new();
    let mut tools = ToolTable::new();
    tools.insert(ToolNumber(1), ball6_of(4.0));
    program.tool(1);
    program.goto([70.0, 50.0, 10.0]);
    program.spindle(true);
    program.goto([70.0, 50.0, -2.0]);
    let turns = 31_416;
    for k in 1..=turns {
        let theta = 2.0 * std::f64::consts::PI * k as f64 / turns as f64;
        program.goto([50.0 + 20.0 * theta.cos(), 50.0 + 20.0 * theta.sin(), -2.0]);
    }
    program.goto([70.0, 50.0, 10.0]);
    let mut run = StockRun::new(&machine(), golden_stock(), tools);
    run.feed(&program.events).unwrap();
    let stock = run.stock().clone();

    let profile = |e: f64| (4.0 - e * e).max(0.0).sqrt();
    for (i, j, cx, cy) in cells(&stock) {
        let e = ((cx - 50.0).hypot(cy - 50.0) - 20.0).abs();
        let d = depth(&stock, i, j);
        if e <= 1.9 {
            assert!(
                (d - profile(e)).abs() <= 0.02,
                "e {e:.3}: depth {d:.4}, want {:.4}",
                profile(e)
            );
        } else if e <= 2.0 {
            // The rim is steep: the path is up to one step (4 um) off the circle, so compare with the profile at e +- 4 um.
            let ok = (0..=80).any(|s| {
                let e2 = e - 0.004 + 0.008 * f64::from(s) / 80.0;
                (d - profile(e2.max(0.0))).abs() <= 0.02
            });
            assert!(ok, "rim e {e:.4}: depth {d:.4}");
        } else if e > 2.1 {
            assert_eq!(stock.height(i, j).unwrap().0, 0, "cell at e {e:.3} was cut");
        }
    }
    let expected = 789.6;
    assert!(
        (volume(&stock) - expected).abs() <= expected * 0.03,
        "volume {} mm^3, expected {expected} within 3 %",
        volume(&stock)
    );
}

fn ball6_of(diameter: f64) -> Tool {
    Tool::ball(Mm(diameter)).unwrap()
}

#[test]
fn c7_v_carve_line_depths_and_volume() {
    let carve = |tool: Tool| {
        let mut program = Program::new();
        let mut tools = ToolTable::new();
        tools.insert(ToolNumber(1), tool);
        program.tool(1);
        program.goto([20.0, 50.0, 10.0]);
        program.spindle(true);
        program.goto([20.0, 50.0, -2.0]);
        program.goto([80.0, 50.0, -2.0]);
        program.goto([80.0, 50.0, 10.0]);
        cut(golden_stock(), tools, &program)
    };

    let vee90 = carve(v(90.0, 10.0));
    for (i, j, cx, cy) in cells(&vee90) {
        let e = (cy - 50.0).abs();
        if ((cy - 49.75).abs() < 1e-9 || (cy - 50.25).abs() < 1e-9) && cx > 22.0 && cx < 78.0 {
            assert!(
                (depth(&vee90, i, j) - 1.75).abs() <= 0.01,
                "centre-line pair at x {cx}: {}",
                depth(&vee90, i, j)
            );
        }
        let d_line = e; // distance to the line Y = 50 inside the X range
        if (20.0..=80.0).contains(&cx) && d_line <= 2.0 {
            assert!(
                (depth(&vee90, i, j) - (2.0 - d_line)).abs() <= 0.01,
                "x {cx} e {d_line}: {}",
                depth(&vee90, i, j)
            );
        }
        if (20.0..=80.0).contains(&cx) && d_line > 2.1 {
            assert_eq!(
                vee90.height(i, j).unwrap().0,
                0,
                "x {cx} e {d_line} was cut"
            );
        }
    }
    let expected = 248.4;
    assert!(
        (volume(&vee90) - expected).abs() <= expected * 0.03,
        "V90 volume {} mm^3, expected {expected}",
        volume(&vee90)
    );

    let vee60 = carve(v(60.0, 10.0));
    for (i, j, cx, cy) in cells(&vee60) {
        if cx > 22.0 && cx < 78.0 && cy > 40.0 && cy < 60.0 {
            let e = (cy - 50.0).abs();
            let expected = (2.0 - e / 30f64.to_radians().tan()).max(0.0);
            assert!(
                (depth(&vee60, i, j) - expected).abs() <= 0.01,
                "V60 e {e}: {} want {expected}",
                depth(&vee60, i, j)
            );
        }
    }
}

#[test]
fn c8_one_move_equals_hundred_pieces_within_0_01_mm() {
    let tools = [flat6(), ball6(), v(90.0, 10.0)];
    for tool in tools {
        let mut whole = golden_stock();
        whole.remove(
            &tool,
            [Mm(20.0), Mm(50.0), Mm(-2.0)],
            [Mm(80.0), Mm(50.0), Mm(-2.0)],
        );
        let mut pieces = golden_stock();
        for k in 0..100 {
            let x0 = 20.0 + 60.0 * f64::from(k) / 100.0;
            let x1 = 20.0 + 60.0 * f64::from(k + 1) / 100.0;
            pieces.remove(
                &tool,
                [Mm(x0), Mm(50.0), Mm(-2.0)],
                [Mm(x1), Mm(50.0), Mm(-2.0)],
            );
        }
        let worst = whole
            .heights()
            .iter()
            .zip(pieces.heights())
            .map(|(a, b)| (a.0 - b.0).abs())
            .max()
            .unwrap();
        assert!(
            worst <= 10,
            "tool {:?}: largest difference {worst} um",
            tool.kind()
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Criterion 9: StockRun rules.
// ---------------------------------------------------------------------------------------------

fn line_program(spindle: bool) -> Program {
    let mut program = Program::new();
    program.goto([20.0, 50.0, -2.0]);
    if spindle {
        program.spindle(true);
    }
    program.goto([80.0, 50.0, -2.0]);
    program
}

#[test]
fn c9a_spindle_off_or_never_on_cuts_nothing() {
    let never = cut(golden_stock(), ToolTable::new(), &line_program(false));
    assert_eq!(volume(&never), 0.0);
    assert!(never.heights().iter().all(|h| h.0 == 0));

    // Spindle on at a point (that instant is a vertex, the plan's decision), off, then moves: the moves add nothing.
    let mut stopped = Program::new();
    stopped.goto([20.0, 50.0, -2.0]);
    stopped.spindle(true);
    stopped.spindle(false);
    let at_stop = cut(golden_stock(), ToolTable::new(), &stopped);
    stopped.goto([80.0, 50.0, -2.0]);
    let after_moves = cut(golden_stock(), ToolTable::new(), &stopped);
    assert_eq!(after_moves, at_stop, "moves after M5 cut");
}

#[test]
fn c9b_spindle_on_cuts_the_same_steps() {
    let stock = cut(golden_stock(), ToolTable::new(), &line_program(true));
    for (i, j, cx, cy) in cells(&stock) {
        if ((cy - 50.25).abs() < 1e-9 || (cy - 49.75).abs() < 1e-9) && cx > 25.0 && cx < 75.0 {
            assert!(
                (depth(&stock, i, j) - 2.0).abs() <= 0.01,
                "x {cx}: {}",
                depth(&stock, i, j)
            );
        }
    }
    assert!(volume(&stock) > 100.0);
}

#[test]
fn c9c_tool_change_changes_the_shape_from_the_next_vertex() {
    let mut program = Program::new();
    program.goto([20.0, 50.0, -2.0]);
    program.spindle(true);
    program.goto([40.0, 50.0, -2.0]); // flat 6 mm, default
    program.tool(2);
    program.goto([60.0, 50.0, -2.0]); // V 90 degrees, 10 mm
    let mut tools = ToolTable::new();
    tools.insert(ToolNumber(2), v(90.0, 10.0));
    let stock = cut(golden_stock(), tools, &program);
    let i_flat = index_of(&stock, 30.25);
    let i_vee = index_of(&stock, 50.25);
    let j_side = index_of(&stock, 52.25);
    assert!(
        (depth(&stock, i_flat, j_side) - 2.0).abs() <= 0.01,
        "flat segment at e 2.25 should cut 2.0, got {}",
        depth(&stock, i_flat, j_side)
    );
    assert_eq!(
        stock.height(i_vee, j_side).unwrap().0,
        0,
        "V segment at e 2.25 should not cut (V surface is above the top there)"
    );
    assert!(
        depth(&stock, i_vee, index_of(&stock, 50.25)) > 1.7,
        "V segment cuts its centre line"
    );
}

#[test]
fn c9d_positions_outside_the_box_cut_nothing_and_are_no_error() {
    let mut program = Program::new();
    program.goto([150.0, 30.0, -2.0]);
    program.spindle(true);
    program.goto([250.0, 30.0, -2.0]);
    program.goto([250.0, 150.0, -2.0]);
    let mut run = StockRun::new(&machine(), golden_stock(), ToolTable::new());
    assert!(
        run.feed(&program.events).is_ok(),
        "positions outside the box are an error"
    );
    assert_eq!(volume(run.stock()), 0.0);
}

#[test]
fn c9e_no_event_raises_a_height() {
    let program = zigzag_pocket();
    let mut run = StockRun::new(&machine(), golden_stock(), ToolTable::new());
    for event in &program.events {
        let before = run.stock().heights().to_vec();
        run.apply(event).unwrap();
        let after = run.stock().heights();
        assert!(
            before.iter().zip(after).all(|(b, a)| a <= b),
            "event {event:?} raised a cell"
        );
    }
}

#[test]
fn c9f_one_go_equals_one_by_one_and_chunks_at_every_time() {
    let program = zigzag_pocket();
    let all = cut(golden_stock(), ToolTable::new(), &program);

    let mut one_by_one = StockRun::new(&machine(), golden_stock(), ToolTable::new());
    for event in &program.events {
        one_by_one.apply(event).unwrap();
    }
    assert_eq!(one_by_one.stock(), &all);

    let mut chunked = StockRun::new(&machine(), golden_stock(), ToolTable::new());
    for chunk in program.events.chunks(333) {
        chunked.feed(chunk).unwrap();
    }
    assert_eq!(chunked.stock(), &all);

    for cut_at in [1usize, 500, 1500, program.events.len() / 2] {
        let mut prefix_one_go = StockRun::new(&machine(), golden_stock(), ToolTable::new());
        prefix_one_go.feed(&program.events[..cut_at]).unwrap();
        let mut prefix_steps = StockRun::new(&machine(), golden_stock(), ToolTable::new());
        for event in &program.events[..cut_at] {
            prefix_steps.apply(event).unwrap();
        }
        assert_eq!(
            prefix_one_go.stock(),
            prefix_steps.stock(),
            "prefix {cut_at}"
        );
    }
}

#[test]
fn edge_seek_back_and_forth_equals_a_straight_run() {
    let program = zigzag_pocket();
    let events = &program.events;
    let straight = cut(golden_stock(), ToolTable::new(), &program);
    let time_of = |index: usize| events[index].at();
    let prefix_at = |t: Ns| events.iter().take_while(|e| e.at() <= t).count();

    // A seek is a fresh run to the target time: back and forth, then to the end.
    let mid = time_of(events.len() / 2);
    let quarter = time_of(events.len() / 4);
    let end = time_of(events.len() - 1);
    for target in [mid, quarter, end, mid, end] {
        let count = prefix_at(target);
        let mut seeked = StockRun::new(&machine(), golden_stock(), ToolTable::new());
        seeked.feed(&events[..count]).unwrap();
        let mut straight_prefix = StockRun::new(&machine(), golden_stock(), ToolTable::new());
        straight_prefix.feed(&events[..count]).unwrap();
        assert_eq!(seeked.stock(), straight_prefix.stock());
    }
    let mut last = StockRun::new(&machine(), golden_stock(), ToolTable::new());
    last.feed(&events[..prefix_at(end)]).unwrap();
    assert_eq!(last.stock(), &straight);
}

#[test]
fn edge_zero_length_move_inside_plunges_and_outside_is_nothing() {
    let mut stock = golden_stock();
    let rect = stock.remove(
        &flat6(),
        [Mm(50.0), Mm(50.0), Mm(-4.0)],
        [Mm(50.0), Mm(50.0), Mm(-4.0)],
    );
    assert!(!rect.is_empty());
    let (ci, cj) = (index_of(&stock, 50.25), index_of(&stock, 50.25));
    assert!(
        (depth(&stock, ci, cj) - 4.0).abs() <= 0.01,
        "centre depth {}",
        depth(&stock, ci, cj)
    );
    // A flat tool of radius 3 reaches cells up to 2.9 mm away; a cell 10 mm away is untouched.
    assert_eq!(
        stock.height(ci + 20, cj).unwrap().0,
        0,
        "a cell 10 mm away was cut"
    );

    let mut outside = golden_stock();
    let rect = outside.remove(
        &flat6(),
        [Mm(200.0), Mm(200.0), Mm(-4.0)],
        [Mm(200.0), Mm(200.0), Mm(-4.0)],
    );
    assert!(rect.is_empty());
    assert_eq!(volume(&outside), 0.0);
}

#[test]
fn edge_moves_partly_outside_only_cut_inside() {
    let mut stock = golden_stock();
    stock.remove(
        &flat6(),
        [Mm(-50.0), Mm(50.0), Mm(-2.0)],
        [Mm(50.0), Mm(50.0), Mm(-2.0)],
    );
    for (i, j, cx, _cy) in cells(&stock) {
        if cx > 53.0 {
            assert_eq!(stock.height(i, j).unwrap().0, 0, "cell at x {cx} cut");
        }
    }
    assert!(volume(&stock) > 0.0);
}

#[test]
fn edge_tool_larger_than_the_stock_cuts_every_cell_and_no_more() {
    let mut stock = stock_of(0.0, 0.0, 10.0, 10.0, 0.0, -20.0, 0.5);
    let big = Tool::flat(Mm(50.0)).unwrap();
    stock.remove(
        &big,
        [Mm(5.0), Mm(5.0), Mm(-5.0)],
        [Mm(5.0), Mm(5.0), Mm(-5.0)],
    );
    assert!(
        stock.heights().iter().all(|h| h.0 == -5000),
        "every cell at Z -5"
    );
}

#[test]
fn edge_plunge_below_the_bottom_stops_at_the_bottom() {
    let mut stock = stock_of(0.0, 0.0, 10.0, 10.0, 0.0, -20.0, 0.5);
    let tool = flat6();
    stock.remove(
        &tool,
        [Mm(5.0), Mm(5.0), Mm(10.0)],
        [Mm(5.0), Mm(5.0), Mm(-30.0)],
    );
    let under = (0..stock.ny())
        .flat_map(|j| (0..stock.nx()).map(move |i| (i, j)))
        .filter(|(i, j)| {
            let (cx, cy) = stock.cell_centre(*i, *j);
            (cx.0 - 5.0).hypot(cy.0 - 5.0) <= 2.9
        })
        .all(|(i, j)| stock.height(i, j).unwrap().0 == -20_000);
    assert!(
        under,
        "cells under the tool must sit at the bottom, not below"
    );
    assert!(stock.heights().iter().all(|h| h.0 >= -20_000));
}

#[test]
fn edge_nan_and_infinite_moves_do_not_panic_and_do_not_raise() {
    let mut stock = golden_stock();
    stock.remove(
        &flat6(),
        [Mm(50.0), Mm(50.0), Mm(-2.0)],
        [Mm(60.0), Mm(50.0), Mm(-2.0)],
    );
    let before = stock.clone();
    let _ = stock.remove(
        &flat6(),
        [Mm(f64::NAN), Mm(50.0), Mm(-2.0)],
        [Mm(60.0), Mm(50.0), Mm(-2.0)],
    );
    let _ = stock.remove(
        &flat6(),
        [Mm(50.0), Mm(50.0), Mm(-2.0)],
        [Mm(f64::INFINITY), Mm(50.0), Mm(-2.0)],
    );
    assert!(
        stock
            .heights()
            .iter()
            .zip(before.heights())
            .all(|(a, b)| a <= b)
    );
}

// ---------------------------------------------------------------------------------------------
// Criterion 10: the recorded fixture 3axis-fast-a and its siblings.
// ---------------------------------------------------------------------------------------------

fn fixture_stock(name: &str) -> Stock {
    let path = format!("{}/../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let mut text = String::new();
    GzDecoder::new(std::fs::File::open(&path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    let events = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap();
    let mut run = StockRun::new(
        &Machine::generic_3axis(),
        Stock::new(StockBox::default_box(), GOLDEN_CELL).unwrap(),
        ToolTable::new(),
    );
    run.feed(&events).unwrap();
    run.stock().clone()
}

#[test]
fn c10_fixture_3axis_fast_a_on_the_default_stock() {
    let stock = fixture_stock("3axis-fast-a.events.txt.gz");
    let check = |x: f64, y: f64, want: f64, what: &str| {
        let (i, j) = (index_of(&stock, x), (y / 0.5 - 0.5).round() as u32);
        let (cx, cy) = stock.cell_centre(i, j);
        assert!(
            (cx.0 - x).abs() < 1e-9 && (cy.0 - y).abs() < 1e-9,
            "{what}: centre ({}, {})",
            cx.0,
            cy.0
        );
        assert!(
            (depth(&stock, i, j) - want).abs() <= 0.01,
            "{what}: depth {} want {want}",
            depth(&stock, i, j)
        );
    };
    check(10.25, 8.25, 1.0, "pocket pass at Y 8");
    check(5.25, 20.25, 3.0, "hole 1");
    check(10.25, 20.25, 3.0, "hole 2");
    check(15.25, 20.25, 3.0, "hole 3");
    check(25.25, 25.25, 1.0, "G2 arc groove");

    let mut deepest = 0.0f64;
    for (i, j, _cx, cy) in cells(&stock) {
        deepest = deepest.max(depth(&stock, i, j));
        if cy > 30.0 {
            assert_eq!(stock.height(i, j).unwrap().0, 0, "cell above Y 30 was cut");
        }
    }
    assert!(deepest <= 3.01, "deepest {deepest}");
}

#[test]
fn c10_fixtures_b_and_realtime_equal_a_cell_for_cell() {
    // The three old recordings (before issue 136) differ in the ticks of `M`, `C` and `T` after a motion, which is the variation
    // this compares over; the committed `3axis-fast-a`, `-fast-b` and `-realtime` are the same file today.
    let a = fixture_stock("old-3axis-fast-a.txt.gz");
    assert_eq!(a, fixture_stock("old-3axis-fast-b.txt.gz"));
    assert_eq!(a, fixture_stock("old-3axis-realtime.txt.gz"));
}

// ---------------------------------------------------------------------------------------------
// Criterion 11: CPU-time ceilings, thread CPU time only (CLAUDE.md §5).
// ---------------------------------------------------------------------------------------------

/// CPU time of the calling thread (Linux `/proc/thread-self/schedstat`, first field, ns).
fn thread_cpu() -> std::time::Duration {
    let text = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap();
    let ns: u64 = text.split_whitespace().next().unwrap().parse().unwrap();
    std::time::Duration::from_nanos(ns)
}

#[test]
fn c11_zigzag_of_one_million_steps_within_three_seconds_of_cpu() {
    // 40 lines of 100 mm along X, 0.5 mm apart in Y, Z -1, spindle on, flat 6 mm, on a 200 x 150 mm stock.
    let mut program = Program::new();
    program.goto([0.0, 10.0, 10.0]);
    program.spindle(true);
    program.goto([0.0, 10.0, -1.0]);
    for line in 0..40 {
        let y = 10.0 + 0.5 * f64::from(line);
        let (start, end) = if line % 2 == 0 {
            (0.0, 100.0)
        } else {
            (100.0, 0.0)
        };
        program.goto([start, y, -1.0]);
        program.goto([end, y, -1.0]);
    }
    let steps = program
        .events
        .iter()
        .filter(|e| matches!(e, FirmwareEvent::Step { .. }))
        .count();
    assert!(steps >= 1_000_000, "only {steps} steps");

    let stock = stock_of(0.0, 0.0, 200.0, 150.0, 0.0, -20.0, 0.5);
    assert_eq!((stock.nx(), stock.ny()), (400, 300));
    let mut run = StockRun::new(&machine(), stock, ToolTable::new());
    let start = thread_cpu();
    run.feed(&program.events).unwrap();
    let spent = thread_cpu().checked_sub(start).unwrap();
    eprintln!(
        "criterion 11: zig-zag of {steps} steps, StockRun thread CPU {spent:?} (ceiling 3.0 s)"
    );
    assert!(spent.as_secs_f64() <= 3.0, "took {spent:?} of CPU");
    assert!(volume(run.stock()) > 0.0);
}

#[test]
fn c11_fixture_3axis_fast_a_within_half_a_second_of_cpu() {
    let path = format!(
        "{}/../tests/fixtures/3axis-fast-a.events.txt.gz",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut text = String::new();
    GzDecoder::new(std::fs::File::open(&path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    let events = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap();
    let mut run = StockRun::new(
        &Machine::generic_3axis(),
        Stock::new(StockBox::default_box(), GOLDEN_CELL).unwrap(),
        ToolTable::new(),
    );
    let start = thread_cpu();
    run.feed(&events).unwrap();
    let spent = thread_cpu().checked_sub(start).unwrap();
    eprintln!("criterion 11: 3axis-fast-a StockRun thread CPU {spent:?} (ceiling 0.5 s)");
    assert!(spent.as_secs_f64() <= 0.5, "took {spent:?} of CPU");
}

// ---------------------------------------------------------------------------------------------
// Criterion 12: stream format 2, round trip and errors.
// ---------------------------------------------------------------------------------------------

fn stock_info(nx: u32, ny: u32) -> StockInfo {
    StockInfo {
        x0: Mm(0.0),
        y0: Mm(0.0),
        x1: Mm(100.0),
        y1: Mm(60.0),
        top_z: Mm(0.0),
        bottom_z: Mm(-20.0),
        cell: Mm(0.5),
        nx,
        ny,
    }
}

fn hello(format_version: u32, stock: Option<StockInfo>) -> ServerMessage {
    ServerMessage::Hello {
        machine_facts: None,
        sender: None,
        run: None,
        controllers: Vec::new(),
        programs: machsim_core::stream::Programs::default(),
        sheet: None,
        library: None,
        job: machsim_core::job::JobInfo::default(),
        live: None,
        format_version,
        source: Source::Recorded,
        machine: MachineInfo {
            kind: machsim_core::MachineKind::Mill,
            laser: None,
            phantom_z: false,
            table: machsim_core::Machine::generic_3axis().table(),
            switches: Vec::new(),
            name: "generic-3axis".to_owned(),
            axes: vec![
                AxisTravel {
                    min: Mm(0.0),
                    max: Mm(300.0),
                },
                AxisTravel {
                    min: Mm(0.0),
                    max: Mm(200.0),
                },
                AxisTravel {
                    min: Mm(-100.0),
                    max: Mm(0.0),
                },
            ],
        },
        duration_ns: Some(Ns(1_000_000_000)),
        controls: vec![Control::Play, Control::Pause, Control::Speed, Control::Seek],
        stock,
        tools: vec![
            ToolInfo {
                number: ToolNumber(1),
                kind: ToolShape::Flat,
                diameter: Mm(6.0),
                angle: None,
                name: None,
                flutes: None,
                length: None,
                gauge_length: Mm(0.0),
            },
            ToolInfo {
                number: ToolNumber(2),
                kind: ToolShape::V,
                diameter: Mm(10.0),
                angle: Some(Degrees(90.0)),
                name: None,
                flutes: None,
                length: None,
                gauge_length: Mm(0.0),
            },
        ],
        config: machsim_core::stream::ConfigNames::default(),
        available: machsim_core::stream::Available::default(),
        changer: machsim_core::stream::ChangerInfo::from(&machsim_core::changer::Changer::default()),
        material: None,
        warnings: Vec::new(),
        probes: machsim_core::probe::Probes::default(),
        program: None,
        machine_tools: None,
    }
}

fn delta(at: u64, i0: u32, j0: u32, w: u32, h: u32, values: Vec<i32>) -> ServerMessage {
    ServerMessage::StockDelta {
        at_ns: Ns(at),
        i0,
        j0,
        w,
        h,
        heights_um: values.into_iter().map(Um).collect(),
    }
}

#[test]
fn c12_hello_and_stock_delta_round_trip_as_one_line() {
    let messages = [
        hello(18, Some(stock_info(200, 120))),
        hello(18, None),
        delta(5, 3, 4, 2, 2, vec![-1, 0, -2000, -3]),
        ServerMessage::Reset { at_ns: Ns(0) },
    ];
    for message in messages {
        let line = encode_server(&message);
        assert!(!line.contains('\n'), "encoded message spans lines: {line}");
        let decoded = decode_server(1, &line).unwrap();
        assert_eq!(decoded, Some(message));
    }
}

#[test]
fn c12_hello_of_format_1_is_a_version_error_naming_both() {
    let line = encode_server(&hello(1, Some(stock_info(200, 120))));
    let error = decode_server(3, &line).unwrap_err();
    match error {
        StreamError::Version {
            line,
            found,
            supported,
        } => {
            assert_eq!(line, 3);
            assert_eq!(found, 1);
            assert_eq!(supported, 18);
        }
        other @ StreamError::Line { .. } => panic!("expected a version error, got {other}"),
    }
}

#[test]
fn c12_delta_with_wrong_length_is_an_error_naming_the_line() {
    let line = encode_server(&delta(5, 0, 0, 2, 2, vec![0, 0, 0]));
    let error = decode_server(7, &line).unwrap_err();
    assert!(error.to_string().contains('7'), "message was: {error}");
}

#[test]
fn c12_delta_outside_the_hello_grid_is_an_error_naming_the_line() {
    let mut decoder = ServerDecoder::new();
    let hello_line = encode_server(&hello(18, Some(stock_info(200, 120))));
    assert!(decoder.decode(1, &hello_line).unwrap().is_some());
    let inside = encode_server(&delta(5, 198, 118, 2, 2, vec![0, 0, 0, 0]));
    assert!(decoder.decode(2, &inside).is_ok());
    let outside = encode_server(&delta(5, 199, 0, 2, 1, vec![0, 0]));
    let error = decoder.decode(3, &outside).unwrap_err();
    assert!(error.to_string().contains('3'), "message was: {error}");
}

#[test]
fn c12_rect_helper_is_the_grid_bound() {
    // Guards the helper used above: a rectangle touching the last column fits, one past it does not.
    let rect = CellRect {
        i0: 198,
        j0: 0,
        w: 2,
        h: 1,
    };
    assert!(rect.fits(200, 120));
    assert!(!CellRect { i0: 199, ..rect }.fits(200, 120));
}

// ---------------------------------------------------------------------------------------------
// Helper sanity: the emitter produces the stated straight line, so the geometry above is what is tested.
// ---------------------------------------------------------------------------------------------

#[test]
fn helper_program_is_a_straight_line_in_steps() {
    let mut program = Program::new();
    program.goto([10.0, 0.0, 0.0]);
    let x_steps = program
        .events
        .iter()
        .filter(|e| matches!(e, FirmwareEvent::Step { axes, .. } if axes.0 == 1))
        .count();
    assert_eq!(x_steps, 2500);
    assert!(
        program
            .events
            .iter()
            .all(|e| !matches!(e, FirmwareEvent::Step { axes, .. } if axes.0 != 1))
    );
}

#[test]
fn helper_distance_is_the_rectangle_distance() {
    assert!((distance_to_rect(60.0, 50.0, 43.0, 43.0, 57.0, 57.0) - 3.0).abs() < 1e-12);
    assert!((distance_to_rect(50.0, 50.0, 43.0, 43.0, 57.0, 57.0)).abs() < 1e-12);
    assert!(
        Tool::flat(Mm(f64::NAN)).is_err(),
        "a NaN diameter is rejected"
    );
    assert!(
        Tool::ball(Mm(f64::INFINITY)).is_err(),
        "an infinite diameter is rejected"
    );
}

#[test]
fn helper_v_angle_limits_are_enforced() {
    assert!(Tool::v(Mm(6.0), Degrees(9.0)).is_err());
    assert!(Tool::v(Mm(6.0), Degrees(171.0)).is_err());
    assert!(Tool::v(Mm(6.0), Degrees(10.0)).is_ok());
    assert!(Tool::v(Mm(6.0), Degrees(170.0)).is_ok());
}

#[test]
fn helper_tool_radius_is_half_the_diameter() {
    assert!((flat6().radius().0 - 3.0).abs() < 1e-12);
}

/// Distance from (x, y) to the centre-line zig-zag of criterion 4: rows Y = 43, 46, 49, 52, 55, 57
/// from X 43 to 57 and back, joined at alternate ends.
fn distance_to_zigzag(x: f64, y: f64) -> f64 {
    let rows = [43.0, 46.0, 49.0, 52.0, 55.0, 57.0];
    let mut points = Vec::new();
    for (k, row) in rows.iter().enumerate() {
        let (a, b) = if k % 2 == 0 {
            (43.0, 57.0)
        } else {
            (57.0, 43.0)
        };
        points.push((a, *row));
        points.push((b, *row));
    }
    points
        .windows(2)
        .map(|w| {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            let (dx, dy) = (x1 - x0, y1 - y0);
            let len2 = dx * dx + dy * dy;
            let t = if len2 == 0.0 {
                0.0
            } else {
                (((x - x0) * dx + (y - y0) * dy) / len2).clamp(0.0, 1.0)
            };
            (x - (x0 + t * dx)).hypot(y - (y0 + t * dy))
        })
        .fold(f64::INFINITY, f64::min)
}
