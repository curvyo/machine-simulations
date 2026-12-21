//! Spec mr92 part B criteria 19 to 23 (app): the table as the machine states it, the risers, the travel box's dashed part
//! and the label. Expected values come from the spec, written by hand.

use bevy::prelude::*;
use machsim_app::machine_shape::{MachineShape, RISER_WIDTH, ShapeInput, TOLERANCE, TableBox};
use machsim_app::scene::{Machine as MachineResource, TravelBox};
use machsim_app::travel_box::{travel_edges, travel_label};
use machsim_core::stream::{MachineInfo, ServerMessage};

use crate::support::{Harness, default_stock_info, stock_hello};

fn travel(min: [f32; 3], max: [f32; 3]) -> (Vec3, Vec3) {
    (Vec3::from(min), Vec3::from(max))
}

#[test]
fn c19_a_stock_above_the_table_stands_on_two_risers_and_one_in_it_has_none() {
    // `probe-router`: table top -100, the blank `pine-probe` at -80..-60.
    let table = TableBox {
        min: (-20.0, -20.0),
        max: (320.0, 200.0),
        top: Some(-100.0),
    };
    let travel = travel([0.0, 0.0, -100.0], [300.0, 180.0, 0.0]);
    let raised = MachineShape::new(ShapeInput {
        table,
        travel,
        stock: Some((Vec3::new(0.0, 0.0, -80.0), Vec3::new(100.0, 60.0, -60.0))),
        rack: None,
    });
    assert_eq!(raised.risers.len(), 2);
    for riser in &raised.risers {
        assert!((riser.min().z + 100.0).abs() <= TOLERANCE, "{riser:?}");
        assert!((riser.max().z + 80.0).abs() <= TOLERANCE, "{riser:?}");
        assert!((riser.size.x - RISER_WIDTH).abs() <= TOLERANCE);
        assert!(
            (riser.size.y - 60.0).abs() <= TOLERANCE,
            "the stock's full depth"
        );
    }
    // Under the left and right ends of the stock.
    assert!((raised.risers[0].min().x - 0.0).abs() <= TOLERANCE);
    assert!((raised.risers[1].max().x - 100.0).abs() <= TOLERANCE);
    // A stock lying on the table, or sunk into it, has none.
    for bottom in [-100.0_f32, -105.0] {
        let shape = MachineShape::new(ShapeInput {
            table,
            travel,
            stock: Some((
                Vec3::new(0.0, 0.0, bottom),
                Vec3::new(100.0, 60.0, bottom + 20.0),
            )),
            rack: None,
        });
        assert!(shape.risers.is_empty(), "bottom {bottom}");
    }
}

#[test]
fn c21_the_table_is_exactly_the_machines_with_even_margins_and_nothing_behind_for_the_bridge() {
    // The built-in machine: X -20..320, Y -20..220, top -20; the margin is the same on all four sides.
    let travel = travel([0.0, 0.0, -100.0], [300.0, 200.0, 0.0]);
    let table = TableBox {
        min: (-20.0, -20.0),
        max: (320.0, 220.0),
        top: Some(-20.0),
    };
    let shape = MachineShape::new(ShapeInput {
        table,
        travel,
        stock: Some((Vec3::new(0.0, 0.0, -20.0), Vec3::new(100.0, 60.0, 0.0))),
        rack: None,
    });
    let base = shape.base[0];
    assert!((base.min().x + 20.0).abs() <= TOLERANCE);
    assert!((base.max().x - 320.0).abs() <= TOLERANCE);
    assert!((base.min().y + 20.0).abs() <= TOLERANCE);
    assert!((base.max().y - 220.0).abs() <= TOLERANCE);
    assert!(
        (base.max().z + 20.0).abs() <= TOLERANCE,
        "the top is the table's"
    );
    // Margins: front, behind, left, right.
    let margins = [
        travel.0.x - base.min().x,
        base.max().x - travel.1.x,
        travel.0.y - base.min().y,
        base.max().y - travel.1.y,
    ];
    for margin in margins {
        assert!((margin - 20.0).abs() <= TOLERANCE, "{margins:?}");
    }
    // Nothing of the table lies behind it for the bridge: the table ends at Y 220 although the beam stands behind that.
    assert!(shape.bridge[2].max().y > 0.0);
}

#[test]
fn c22_edges_below_the_table_top_are_flagged() {
    // VF1: the table top is the Z travel minimum; nothing is below it.
    let (min, max) = travel([0.0, 0.0, -145.0], [560.0, 910.0, 0.0]);
    let edges = travel_edges(min, max, Some(-145.0));
    assert_eq!(edges.len(), 12);
    assert!(edges.iter().all(|edge| !edge.below_table));
    // The built-in machine: Z -100..0, top -20.
    let (min, max) = travel([0.0, 0.0, -100.0], [300.0, 200.0, 0.0]);
    let edges = travel_edges(min, max, Some(-20.0));
    for edge in &edges {
        let (low, high) = (edge.from.z.min(edge.to.z), edge.from.z.max(edge.to.z));
        if edge.below_table {
            assert!(high <= -20.0 + TOLERANCE, "{edge:?}");
        } else {
            assert!(low >= -20.0 - TOLERANCE, "{edge:?}");
        }
    }
    // The four bottom edges, and the four vertical ones from -100 to -20, are dashed; the four top edges and the vertical
    // pieces from -20 to 0 are solid.
    let dashed: Vec<_> = edges.iter().filter(|edge| edge.below_table).collect();
    assert_eq!(dashed.len(), 8);
    assert_eq!(edges.len() - dashed.len(), 8);
    // A laser has no top: nothing dashed.
    assert!(
        travel_edges(min, max, None)
            .iter()
            .all(|edge| !edge.below_table)
    );
}

#[test]
fn c23_the_labels() {
    let label = |min, max, top, z| {
        let (min, max) = travel(min, max);
        travel_label(min, max, top, z)
    };
    assert_eq!(
        label([0.0, 0.0, -145.0], [560.0, 910.0, 0.0], Some(-145.0), true),
        "Travel 560 × 910 × 145 mm"
    );
    assert_eq!(
        label([0.0, 0.0, -100.0], [300.0, 200.0, 0.0], Some(-20.0), true),
        "Travel 300 × 200 × 100 mm · 80 below the table"
    );
    assert_eq!(
        label([0.0, 0.0, 0.0], [400.0, 400.0, 0.0], None, false),
        "Travel 400 × 400 mm"
    );
    // One decimal at most, trailing zeros dropped.
    assert_eq!(
        label([0.0, 0.0, -50.0], [203.2, 203.2, 0.0], Some(-50.0), true),
        "Travel 203.2 × 203.2 × 50 mm"
    );
}

#[test]
fn c23_the_scene_follows_a_new_hello_with_the_machines_table() {
    let mut h = Harness::new();
    h.feed(stock_hello(Some(default_stock_info()), Vec::new()));
    let shape = |h: &Harness| {
        h.app
            .world()
            .resource::<MachineResource>()
            .0
            .clone()
            .unwrap()
    };
    // The built-in machine: its table top is -20.
    assert!((shape(&h).table_top + 20.0).abs() <= TOLERANCE);
    // A machine whose table is larger: the stream's table is what is drawn.
    let machine =
        machsim_core::Machine::generic_3axis().with_table(machsim_core::table::TableSpec {
            top_z: Some(machsim_core::Mm(-40.0)),
            size: Some([machsim_core::Mm(500.0), machsim_core::Mm(400.0)]),
            offset: None,
        });
    let info = MachineInfo::from(&machine);
    let mut hello = stock_hello(Some(default_stock_info()), Vec::new());
    if let ServerMessage::Hello { machine, .. } = &mut hello {
        *machine = info;
    }
    h.feed(hello);
    let base = shape(&h).base[0];
    assert!((base.min().x + 100.0).abs() <= TOLERANCE);
    assert!((base.max().x - 400.0).abs() <= TOLERANCE);
    assert!((base.max().z + 40.0).abs() <= TOLERANCE);
    assert!(h.app.world().resource::<TravelBox>().0.is_some());
}

/// The shape the scene builds for a `Hello` of `machine`: the base's first part is the table.
fn scene_table_of(
    machine: &machsim_core::Machine,
) -> (machsim_app::machine_shape::Part, MachineInfo) {
    let info = MachineInfo::from(machine);
    let mut hello = stock_hello(Some(default_stock_info()), Vec::new());
    if let ServerMessage::Hello { machine, .. } = &mut hello {
        *machine = info.clone();
    }
    let mut h = Harness::new();
    h.feed(hello);
    let shape = h
        .app
        .world()
        .resource::<MachineResource>()
        .0
        .clone()
        .unwrap();
    (shape.base[0], info)
}

#[test]
fn c21_the_scene_table_box_is_machine_info_table_for_shipped_machines_with_even_default_margins() {
    for stem in ["hobby-router", "probe-router", "atc-router"] {
        let path = format!(
            "{}/../config/machines/{stem}.toml",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).unwrap();
        let machine = machsim_core::config::parse_machine(&path, &text)
            .unwrap()
            .machine;
        let (table, info) = scene_table_of(&machine);
        let (x0, y0, x1, y1) = (
            info.table.x0.0 as f32,
            info.table.y0.0 as f32,
            info.table.x1.0 as f32,
            info.table.y1.0 as f32,
        );
        let top = info.table.top_z.unwrap().0 as f32;
        for (got, want, what) in [
            (table.min().x, x0, "x0"),
            (table.min().y, y0, "y0"),
            (table.max().x, x1, "x1"),
            (table.max().y, y1, "y1"),
            (table.max().z, top, "top"),
        ] {
            assert!(
                (got - want).abs() <= TOLERANCE,
                "{stem} {what}: {got} vs {want}"
            );
        }
        // The old thickness below the top.
        assert!(table.min().z < top - 1.0, "{stem}");
        // Nothing of the table behind the travel for the bridge: it ends where the stream says.
        let travel = |axis: u8| {
            let config = machine.axis(machsim_core::Axis(axis)).unwrap();
            (config.travel_min.0 as f32, config.travel_max.0 as f32)
        };
        let (tx, ty) = (travel(0), travel(1));
        if stem != "atc-router" {
            // The default table: the same margin in front, behind, left and right.
            let margins = [tx.0 - x0, x1 - tx.1, ty.0 - y0, y1 - ty.1];
            for margin in margins {
                assert!((margin - 20.0).abs() <= TOLERANCE, "{stem} {margins:?}");
            }
        }
    }
}

mod label_plate {
    use bevy_egui::egui::{Rect, pos2, vec2};
    use machsim_app::ui::travel_label::plate_at;

    fn free() -> Rect {
        Rect::from_min_max(pos2(300.0, 0.0), pos2(1280.0, 780.0))
    }

    /// The status chip as laid out at 1280 x 800 with the left column 300 points wide.
    fn chip() -> Rect {
        Rect::from_min_max(pos2(312.0, 12.0), pos2(638.0, 44.0))
    }

    #[test]
    fn a_plate_under_a_corner_inside_the_view_stands_above_it() {
        let plate = plate_at(pos2(700.0, 400.0), vec2(200.0, 24.0), free(), chip());
        assert_eq!(plate.min, pos2(700.0, 400.0 - 8.0 - 24.0));
    }

    #[test]
    fn a_plate_never_leaves_the_view() {
        let plate = plate_at(pos2(2000.0, 900.0), vec2(200.0, 24.0), free(), chip());
        assert_eq!(plate.max, pos2(1280.0, 780.0));
    }

    #[test]
    fn a_plate_for_a_corner_above_the_view_slides_right_of_the_chip_not_under_it() {
        let size = vec2(200.0, 24.0);
        let plate = plate_at(pos2(400.0, -50.0), size, free(), chip());
        assert!(!plate.intersects(chip()), "{plate:?}");
        assert!(free().contains_rect(plate), "{plate:?}");
    }

    #[test]
    fn a_plate_that_fits_nowhere_beside_the_chip_goes_below_it() {
        // A small window: the chip spans most of the view's width.
        let free = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0));
        let chip = Rect::from_min_max(pos2(12.0, 12.0), pos2(380.0, 44.0));
        let plate = plate_at(pos2(50.0, -50.0), vec2(200.0, 24.0), free, chip);
        assert!(!plate.intersects(chip), "{plate:?}");
        assert!(free.contains_rect(plate), "{plate:?}");
    }

    #[test]
    fn a_view_shorter_than_chip_and_plate_puts_the_plate_beside_or_clear_of_the_chip_not_under_it()
    {
        // Chip bottom 44 + gap 8 + plate 24 would need 76; the view is 60 high and the chip spans most of its width.
        let free = Rect::from_min_max(pos2(0.0, 0.0), pos2(600.0, 60.0));
        let chip = Rect::from_min_max(pos2(12.0, 12.0), pos2(380.0, 44.0));
        let plate = plate_at(pos2(50.0, -50.0), vec2(200.0, 24.0), free, chip);
        assert!(!plate.intersects(chip), "{plate:?}");
        assert!(free.contains_rect(plate), "{plate:?}");
    }

    #[test]
    fn a_view_too_short_and_a_chip_too_wide_for_any_free_spot_overlaps_the_chip_least() {
        // Free 400 x 60, chip 12..380: beside, aside and below all overlap the chip. The plate then takes the spot
        // with the least overlap (the bottom right), not the one under the chip's left end.
        let free = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 60.0));
        let chip = Rect::from_min_max(pos2(12.0, 12.0), pos2(380.0, 44.0));
        let plate = plate_at(pos2(50.0, -50.0), vec2(200.0, 24.0), free, chip);
        assert!(free.contains_rect(plate), "{plate:?}");
        assert_eq!(plate.max, pos2(400.0, 60.0), "{plate:?}");
    }
}
