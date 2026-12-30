//! Spec m585 criteria 9 and 10: `StockRun` fed with firmware events, and the recorded fixtures on the default stock.

use machsim_core::cut::{StockRun, ToolTable};
use machsim_core::stock::{Stock, StockBox, Tool};
use machsim_core::{
    ClockRate, Degrees, FirmwareEvent, Machine, Mm, Ns, SpindleS, ToolNumber, parse_events,
};

use crate::stock::test_stock;
use crate::support::{GOLDEN_CELL, fixture, polyline_events, step};

fn spindle(at: u64, on: bool) -> FirmwareEvent {
    FirmwareEvent::Spindle {
        at: Ns(at),
        on,
        ccw: false,
        s: SpindleS::whole(if on { 10_000 } else { 0 }),
    }
}

fn run(table: ToolTable) -> StockRun {
    StockRun::new(&Machine::generic_3axis(), test_stock(), table)
}

/// The steps of a polyline without the helper's tool change and spindle start, from time `after` on.
fn steps_only(points: &[[f64; 3]], after: u64) -> Vec<FirmwareEvent> {
    polyline_events(points, 1)
        .into_iter()
        .filter_map(|event| match event {
            FirmwareEvent::Step { at, axes, negative } => Some(FirmwareEvent::Step {
                at: Ns(at.0 + after),
                axes,
                negative,
            }),
            _ => None,
        })
        .collect()
}

const DOWN_AND_ACROSS: [[f64; 3]; 4] = [
    [20.0, 20.0, 5.0],
    [20.0, 20.0, -2.0],
    [40.0, 20.0, -2.0],
    [40.0, 20.0, 5.0],
];

#[test]
fn c09a_b_steps_cut_only_while_the_spindle_runs() {
    let steps = steps_only(&DOWN_AND_ACROSS, 0);
    let mut never_on = run(ToolTable::new());
    never_on.feed(&steps).unwrap();
    assert_eq!(never_on.stock(), &test_stock());
    assert!(never_on.take_changes().is_empty());

    let mut off_again = run(ToolTable::new());
    off_again.apply(&spindle(0, true)).unwrap();
    off_again.apply(&spindle(0, false)).unwrap();
    off_again.feed(&steps).unwrap();
    assert_eq!(off_again.stock(), &test_stock());

    let mut on = run(ToolTable::new());
    on.apply(&spindle(0, true)).unwrap();
    on.feed(&steps).unwrap();
    let (i, j) = (60, 40); // centre (30.25, 20.25), on the line
    assert_eq!(on.stock().height(i, j).unwrap().0, -2000);
    assert!(!on.take_changes().is_empty());
    assert!(on.take_changes().is_empty(), "changes are taken once");
}

#[test]
fn c09c_a_tool_change_changes_the_shape_from_the_next_vertex() {
    let mut table = ToolTable::new();
    table.insert(ToolNumber(1), Tool::flat(Mm(6.0)).unwrap());
    table.insert(ToolNumber(2), Tool::v(Mm(10.0), Degrees(90.0)).unwrap());
    let mut run = run(table);
    let mut events = polyline_events(&DOWN_AND_ACROSS, 1);
    let end = events.last().unwrap().at().0;
    events.push(FirmwareEvent::ToolChanged {
        at: Ns(end + 1),
        tool: ToolNumber(2),
    });
    let second = [
        [40.0, 60.0, 5.0],
        [40.0, 60.0, -2.0],
        [60.0, 60.0, -2.0],
        [60.0, 60.0, 5.0],
    ];
    let mut steps: Vec<FirmwareEvent> = Vec::new();
    // From where the first line ended, to the second line.
    let all = polyline_events(&[DOWN_AND_ACROSS, second].concat(), 1);
    let first_len = polyline_events(&DOWN_AND_ACROSS, 1).len();
    steps.extend(all[first_len..].iter().map(|event| match event.clone() {
        FirmwareEvent::Step { at, axes, negative } => FirmwareEvent::Step {
            at: Ns(at.0 + 1_000_000),
            axes,
            negative,
        },
        other => other,
    }));
    events.extend(steps);
    run.feed(&events).unwrap();
    let depth = |x: f64, y: f64| {
        let (i, j) = ((x / 0.5 - 0.5) as u32, (y / 0.5 - 0.5) as u32);
        -run.stock().height(i, j).unwrap().to_mm().0
    };
    // First line, flat: 2 mm also 2.25 mm off the line; second line, V 90: 2 - e.
    assert!((depth(30.25, 22.25) - 2.0).abs() <= 0.01);
    assert!((depth(50.25, 60.25) - 1.75).abs() <= 0.01);
    assert!((depth(50.25, 61.25) - 0.75).abs() <= 0.01);
}

#[test]
fn c09d_positions_outside_the_stock_cut_nothing_and_are_no_error() {
    let mut run = run(ToolTable::new());
    run.feed(&polyline_events(
        &[
            [-50.0, -40.0, 0.0],
            [-50.0, -40.0, -5.0],
            [-20.0, 150.0, -5.0],
        ],
        1,
    ))
    .unwrap();
    assert_eq!(run.stock(), &test_stock());
}

#[test]
fn c09e_no_event_raises_a_height() {
    let mut run = run(ToolTable::new());
    let events = polyline_events(
        &[
            [10.0, 10.0, -1.0],
            [60.0, 30.0, -4.0],
            [60.0, 30.0, 3.0],
            [20.0, 80.0, -0.5],
            [90.0, 90.0, -6.0],
        ],
        3,
    );
    let mut before = run.stock().heights().to_vec();
    for (n, event) in events.iter().enumerate() {
        run.apply(event).unwrap();
        if n % 97 == 0 || n + 1 == events.len() {
            assert!(
                before
                    .iter()
                    .zip(run.stock().heights())
                    .all(|(a, b)| b <= a)
            );
            before = run.stock().heights().to_vec();
        }
    }
    assert!(run.stock().removed_volume().0 > 0.0);
}

fn fixture_events(name: &str) -> Vec<FirmwareEvent> {
    parse_events(&fixture(name), ClockRate::GRBLHAL_SIM).unwrap()
}

fn default_run() -> StockRun {
    let stock = Stock::new(StockBox::default_box(), GOLDEN_CELL).unwrap();
    StockRun::new(&Machine::generic_3axis(), stock, ToolTable::new())
}

#[test]
fn c09f_one_go_equals_one_by_one_with_takes_in_between() {
    let events = fixture_events("3axis-fast-a.events.txt.gz");
    let mut whole = default_run();
    whole.feed(&events).unwrap();
    let mut single = default_run();
    let checkpoints = [events.len() / 5, events.len() / 2, events.len() * 4 / 5];
    for (n, event) in events.iter().enumerate() {
        single.apply(event).unwrap();
        single.take_changes();
        if checkpoints.contains(&(n + 1)) {
            // The state after the first n + 1 events, fed in one go.
            let mut prefix = default_run();
            prefix.feed(&events[..=n]).unwrap();
            assert_eq!(prefix.stock(), single.stock(), "after {} events", n + 1);
        }
    }
    assert_eq!(whole.stock(), single.stock());
}

fn depth_at(stock: &Stock, x: f64, y: f64) -> f64 {
    let (i, j) = (
        (x / 0.5 - 0.5).round() as u32,
        (y / 0.5 - 0.5).round() as u32,
    );
    assert_eq!(stock.cell_centre(i, j), (Mm(x), Mm(y)));
    -stock.height(i, j).unwrap().to_mm().0
}

#[test]
fn c10_the_spike_program_cuts_pocket_holes_and_arc() {
    let mut run = default_run();
    run.feed(&fixture_events("3axis-fast-a.events.txt.gz"))
        .unwrap();
    let stock = run.stock();
    assert!((depth_at(stock, 10.25, 8.25) - 1.0).abs() <= 0.01);
    for x in [5.25, 10.25, 15.25] {
        assert!(
            (depth_at(stock, x, 20.25) - 3.0).abs() <= 0.01,
            "hole at {x}"
        );
    }
    assert!((depth_at(stock, 25.25, 25.25) - 1.0).abs() <= 0.01);
    let (_, _, deepest) = stock.deepest();
    assert!(-deepest.to_mm().0 <= 3.01, "{deepest:?}");
    for j in 0..stock.ny() {
        for i in 0..stock.nx() {
            if stock.cell_centre(i, j).1.0 > 30.0 {
                assert_eq!(stock.height(i, j), Some(stock.top()), "({i}, {j})");
            }
        }
    }
    // The old recordings (before issue 136) differ in the ticks of `M`, `C` and `T` after a motion; the committed three are one file.
    let mut old = default_run();
    old.feed(&fixture_events("old-3axis-fast-a.txt.gz"))
        .unwrap();
    assert_eq!(old.stock(), stock, "old-3axis-fast-a");
    for other in ["old-3axis-fast-b.txt.gz", "old-3axis-realtime.txt.gz"] {
        let mut again = default_run();
        again.feed(&fixture_events(other)).unwrap();
        assert_eq!(again.stock(), stock, "{other}");
    }
}

#[test]
fn c09_a_step_on_a_missing_axis_is_an_error() {
    let mut run = run(ToolTable::new());
    assert!(run.apply(&step(1, 1 << 5, 0)).is_err());
}
