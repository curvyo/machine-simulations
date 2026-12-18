//! Issue 83 part B review: the table's edge counts within a tolerance, `stock_in_table` is decided and worded in the core.
//! Expected values are written by hand from the spec (mr92 part B).

use machsim_core::Mm;
use machsim_core::table::{TableSpec, stock_in_table};

fn table() -> machsim_core::table::Table {
    // size [100, 60] with offset [0, 0] on X 0..80, Y 0..40: the table spans X 0..100, Y 0..60.
    TableSpec {
        top_z: None,
        size: Some([Mm(100.0), Mm(60.0)]),
        offset: Some([Mm(0.0), Mm(0.0)]),
    }
    .resolve(
        (Mm(0.0), Mm(80.0)),
        (Mm(0.0), Mm(40.0)),
        Some((Mm(-50.0), Mm(0.0))),
    )
}

#[test]
fn a_tool_a_rounding_error_beyond_the_table_edge_still_stands_on_it() {
    let table = table();
    // 15748 steps at 157.48 steps/mm is 100.00000000000001 mm.
    assert!(table.covers(Mm(100.000_000_000_000_01), Mm(30.0)));
    assert!(table.covers(Mm(100.0), Mm(60.0)));
    assert!(table.covers(Mm(0.0), Mm(0.0)));
}

#[test]
fn a_tool_a_micrometre_beyond_the_table_edge_is_off_it() {
    let table = table();
    assert!(!table.covers(Mm(100.001), Mm(30.0)));
    assert!(!table.covers(Mm(50.0), Mm(-0.001)));
}

#[test]
fn stock_in_table_words_the_depth_and_prints_no_negative_zero() {
    let text = stock_in_table(Mm(-145.0), Mm(-150.0)).unwrap();
    assert_eq!(
        text,
        "The stock's bottom Z -150 is 5 mm below the table top -145"
    );
    // a bottom of -0.0004 on a top of 5: 5.0004 below; and a top of 0 with a bottom of -0.0004 is within the tolerance.
    assert_eq!(stock_in_table(Mm(0.0), Mm(-0.0004)), None);
    assert_eq!(
        stock_in_table(Mm(0.0), Mm(-0.002)).unwrap(),
        "The stock's bottom Z -0.002 is 0.002 mm below the table top 0"
    );
    assert_eq!(stock_in_table(Mm(-145.0), Mm(-145.0)), None);
    assert_eq!(stock_in_table(Mm(-145.0), Mm(-100.0)), None);
}
