//! Issue 33: the default heightmap cell is finer (0.15 mm), so a cut looks milled rather than coarse.

use machsim_core::Mm;
use machsim_core::stock::{DEFAULT_CELL, Stock, StockBox};

#[test]
fn issue33_the_default_stock_has_cells_of_0_15_mm() {
    assert_eq!(DEFAULT_CELL, Mm(0.15));
    let stock = Stock::new(StockBox::default_box(), DEFAULT_CELL).unwrap();
    // 100 / 0.15 = 666.7 and 60 / 0.15 = 400 cells: the last column reaches 0.05 mm past the box.
    assert_eq!((stock.nx(), stock.ny()), (667, 400));
    let (x, y) = stock.cell_centre(0, 0);
    assert!((x.0 - 0.075).abs() <= 1e-9 && (y.0 - 0.075).abs() <= 1e-9);
}
