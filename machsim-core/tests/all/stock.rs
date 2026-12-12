//! Spec m585 criteria 1, 2, 3 and 8: building a stock, the invariants of `remove`, determinism and pieces.

use machsim_core::stock::{CellRect, Stock, StockBox, StockError, Tool};
use machsim_core::{Degrees, Mm, Um};

/// The golden test stock: X 0..100, Y 0..100, Z -20..0 mm, cell 0.5 mm.
pub fn test_stock() -> Stock {
    Stock::new(
        StockBox {
            x0: Mm(0.0),
            y0: Mm(0.0),
            x1: Mm(100.0),
            y1: Mm(100.0),
            top_z: Mm(0.0),
            bottom_z: Mm(-20.0),
        },
        Mm(0.5),
    )
    .unwrap()
}

pub fn tools() -> [Tool; 3] {
    [
        Tool::flat(Mm(6.0)).unwrap(),
        Tool::ball(Mm(4.0)).unwrap(),
        Tool::v(Mm(10.0), Degrees(90.0)).unwrap(),
    ]
}

fn bounds(x0: f64, y0: f64, x1: f64, y1: f64, top: f64, bottom: f64) -> StockBox {
    StockBox {
        x0: Mm(x0),
        y0: Mm(y0),
        x1: Mm(x1),
        y1: Mm(y1),
        top_z: Mm(top),
        bottom_z: Mm(bottom),
    }
}

fn p(x: f64, y: f64, z: f64) -> [Mm; 3] {
    [Mm(x), Mm(y), Mm(z)]
}

#[test]
fn c01_bad_values_are_errors_naming_the_value() {
    let good = bounds(0.0, 0.0, 100.0, 60.0, 0.0, -20.0);
    for (cell, text) in [(0.04, "0.04"), (5.1, "5.1"), (0.0, "0"), (f64::NAN, "NaN")] {
        let error = Stock::new(good, Mm(cell)).unwrap_err();
        assert!(matches!(error, StockError::Cell(_)), "{error:?}");
        assert!(error.to_string().contains(text), "{error}");
    }
    // 2000 x 2001 cells of 0.5 mm.
    let error = Stock::new(bounds(0.0, 0.0, 1000.0, 1000.5, 0.0, -1.0), Mm(0.5)).unwrap_err();
    assert_eq!(error, StockError::TooManyCells { nx: 2000, ny: 2001 });
    assert!(error.to_string().contains("2000 x 2001"), "{error}");
    let error = Stock::new(bounds(10.0, 0.0, 10.0, 60.0, 0.0, -20.0), Mm(0.5)).unwrap_err();
    assert!(matches!(error, StockError::Width { .. }) && error.to_string().contains("10"));
    let error = Stock::new(bounds(0.0, 7.0, 100.0, 3.0, 0.0, -20.0), Mm(0.5)).unwrap_err();
    assert!(matches!(error, StockError::Depth { .. }) && error.to_string().contains('7'));
    let error = Stock::new(bounds(0.0, 0.0, 100.0, 60.0, -4.0, -4.0), Mm(0.5)).unwrap_err();
    assert!(matches!(error, StockError::Thickness { .. }) && error.to_string().contains("-4"));
    // The limits themselves are allowed; exactly 4 000 000 cells too.
    assert!(Stock::new(bounds(0.0, 0.0, 10.0, 10.0, 0.0, -1.0), Mm(0.05)).is_ok());
    assert!(Stock::new(bounds(0.0, 0.0, 10.0, 10.0, 0.0, -1.0), Mm(5.0)).is_ok());
    assert!(Stock::new(bounds(0.0, 0.0, 1000.0, 1000.0, 0.0, -1.0), Mm(0.5)).is_ok());
}

#[test]
fn c01_a_new_stock_is_flat_with_centred_cells() {
    let stock = Stock::new(bounds(-10.0, 5.0, 90.0, 65.0, 2.5, -17.5), Mm(0.5)).unwrap();
    assert_eq!((stock.nx(), stock.ny()), (200, 120));
    assert!(stock.heights().iter().all(|h| *h == Um(2500)));
    assert_eq!(stock.removed_volume().0, 0.0);
    assert_eq!(stock.cell_centre(0, 0), (Mm(-9.75), Mm(5.25)));
    assert_eq!(stock.cell_centre(199, 119), (Mm(89.75), Mm(64.75)));
    assert_eq!(stock.height(199, 119), Some(Um(2500)));
    assert_eq!(stock.height(200, 0), None);
    assert_eq!(stock.bottom(), Um(-17_500));
}

/// A fixed-seed generator (64-bit LCG, Knuth's constants), uniform in `lo..hi`.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, lo: f64, hi: f64) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        lo + (hi - lo) * ((self.0 >> 11) as f64 / (1_u64 << 53) as f64)
    }
}

fn random_moves(seed: u64, count: usize) -> Vec<(usize, [Mm; 3], [Mm; 3])> {
    let mut rng = Lcg(seed);
    (0..count)
        .map(|n| {
            let mut point = || {
                p(
                    rng.next(-30.0, 130.0),
                    rng.next(-30.0, 130.0),
                    rng.next(-25.0, 5.0),
                )
            };
            (n % 3, point(), point())
        })
        .collect()
}

#[test]
fn c02_remove_never_raises_never_goes_below_the_bottom() {
    let tools = tools();
    let mut stock = test_stock();
    let bottom = stock.bottom();
    for (tool, from, to) in random_moves(7, 300) {
        let before = stock.heights().to_vec();
        let rect = stock.remove(&tools[tool], from, to);
        for (index, (old, new)) in before.iter().zip(stock.heights()).enumerate() {
            assert!(new <= old, "cell {index} rose from {old:?} to {new:?}");
            assert!(*new >= bottom, "cell {index} is below the bottom");
            if new != old {
                let (i, j) = (index as u32 % stock.nx(), index as u32 / stock.nx());
                assert!(
                    i >= rect.i0 && i < rect.i0 + rect.w && j >= rect.j0 && j < rect.j0 + rect.h,
                    "changed cell ({i}, {j}) outside {rect:?}"
                );
            }
        }
    }
    assert!(stock.removed_volume().0 > 0.0);
    assert_eq!(
        stock.deepest().2,
        bottom,
        "300 moves down to Z -25 reach the bottom"
    );
}

#[test]
fn c02_moves_above_the_top_change_nothing() {
    let tools = tools();
    let mut stock = test_stock();
    let mut rng = Lcg(11);
    for n in 0..200 {
        let from = p(
            rng.next(-10.0, 110.0),
            rng.next(-10.0, 110.0),
            rng.next(0.001, 20.0),
        );
        let to = p(
            rng.next(-10.0, 110.0),
            rng.next(-10.0, 110.0),
            rng.next(0.001, 20.0),
        );
        let rect = stock.remove(&tools[n % 3], from, to);
        assert!(rect.is_empty(), "{rect:?}");
        assert_eq!(rect, CellRect::EMPTY);
    }
    assert_eq!(stock, test_stock());
}

#[test]
fn c03_the_same_calls_give_the_same_stock_and_repeating_them_changes_nothing() {
    let tools = tools();
    let moves = random_moves(42, 200);
    let mut a = test_stock();
    let mut b = test_stock();
    for (tool, from, to) in &moves {
        a.remove(&tools[*tool], *from, *to);
    }
    for (tool, from, to) in &moves {
        b.remove(&tools[*tool], *from, *to);
    }
    assert_eq!(a.heights(), b.heights());
    let once = a.clone();
    for (tool, from, to) in &moves {
        assert!(a.remove(&tools[*tool], *from, *to).is_empty());
    }
    assert_eq!(a, once);
}

#[test]
fn c08_one_line_and_the_same_line_in_100_pieces_agree_within_10_um() {
    let (from, to) = ([10.0, 20.0, -1.0], [90.0, 70.0, -4.0]);
    for tool in tools() {
        let mut whole = test_stock();
        whole.remove(&tool, from.map(Mm), to.map(Mm));
        let mut pieces = test_stock();
        let at = |k: usize| {
            let s = k as f64 / 100.0;
            [0, 1, 2].map(|a| Mm(from[a] + (to[a] - from[a]) * s))
        };
        for k in 0..100 {
            pieces.remove(&tool, at(k), at(k + 1));
        }
        let worst = whole
            .heights()
            .iter()
            .zip(pieces.heights())
            .map(|(a, b)| (a.0 - b.0).abs())
            .max()
            .unwrap();
        assert!(worst <= 10, "{tool:?}: {worst} um apart");
        assert!(whole.removed_volume().0 > 100.0);
    }
}
