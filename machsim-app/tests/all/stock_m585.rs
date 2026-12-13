//! Spec m585 criteria 19 to 24: the stock block and its mesh data, deltas, reset, the toggle and the tool shape,
//! under `MinimalPlugins` without a window or GPU.

use std::time::Duration;

use bevy::prelude::*;
use machsim_app::controls::{Intent, Intents, key_intent};
use machsim_app::model::Trail;
use machsim_app::net::NetEvent;
use machsim_app::readout;
use machsim_app::scene::{StockBlock, StockGeometry};
use machsim_app::stock::StockView;
use machsim_app::stock_mesh::{SideMesh, TOP_COLOUR, TopMesh};
use machsim_app::tool_shape::{ShownTool, Solid, parts};
use machsim_core::stock::{CellRect, Stock, StockBox, Tool, ToolKind};
use machsim_core::stream::{ServerMessage, ToolInfo, ToolShape};
use machsim_core::{Degrees, Mm, Ns, ToolNumber, Um};

use crate::support::{Harness, default_stock_info, position, stock_hello};

fn delta(i0: u32, j0: u32, w: u32, h: u32, height: i32) -> ServerMessage {
    ServerMessage::StockDelta {
        at_ns: Ns(1),
        i0,
        j0,
        w,
        h,
        heights_um: vec![Um(height); (w * h) as usize],
    }
}

fn geometry(h: &Harness) -> &StockGeometry {
    h.app.world().resource::<StockGeometry>()
}

fn view(h: &Harness) -> &StockView {
    h.app.world().resource::<StockView>()
}

fn block_visibility(h: &mut Harness) -> Visibility {
    let world = h.app.world_mut();
    *world
        .query_filtered::<&Visibility, With<StockBlock>>()
        .single(world)
        .unwrap()
}

fn with_stock() -> Harness {
    let mut h = Harness::new();
    h.feed(stock_hello(Some(default_stock_info()), Vec::new()));
    h
}

#[test]
fn c19_hello_gives_a_block_with_one_top_vertex_per_cell_centre() {
    let mut h = with_stock();
    assert_eq!(block_visibility(&mut h), Visibility::Inherited);
    let top = geometry(&h).top.as_ref().unwrap();
    assert_eq!(top.positions.len(), 200 * 120);
    for j in 0..120_u32 {
        for i in 0..200_u32 {
            let [x, y, z] = top.positions[(j * 200 + i) as usize];
            let (cx, cy) = (0.25 + 0.5 * f64::from(i), 0.25 + 0.5 * f64::from(j));
            assert!((f64::from(x) - cx).abs() <= 0.001 && (f64::from(y) - cy).abs() <= 0.001);
            assert!(z.abs() <= 0.001, "top at top_z");
        }
    }
    let sides = geometry(&h).sides.as_ref().unwrap();
    let range = |axis: usize| {
        sides
            .positions
            .iter()
            .map(|p| p[axis])
            .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
    };
    for (axis, (lo, hi)) in [(0, (0.0, 100.0)), (1, (0.0, 60.0)), (2, (-20.0, 0.0))] {
        let (min, max) = range(axis);
        assert!(
            (min - lo).abs() <= 0.001 && (max - hi).abs() <= 0.001,
            "axis {axis}: {min}..{max}"
        );
    }
}

#[test]
fn c20_a_delta_moves_exactly_its_vertices_and_their_neighbours_normals() {
    let mut h = with_stock();
    let before = geometry(&h).top.clone().unwrap();
    h.feed(delta(10, 20, 3, 2, -1500));
    let after = geometry(&h).top.clone().unwrap();
    let inside =
        |i: u32, j: u32, r: CellRect| i >= r.i0 && i < r.i0 + r.w && j >= r.j0 && j < r.j0 + r.h;
    let rect = CellRect {
        i0: 10,
        j0: 20,
        w: 3,
        h: 2,
    };
    let grown = CellRect {
        i0: 9,
        j0: 19,
        w: 5,
        h: 4,
    };
    assert_eq!(geometry(&h).last_written, grown);
    for j in 0..120 {
        for i in 0..200 {
            let index = (j * 200 + i) as usize;
            if inside(i, j, rect) {
                assert!((after.positions[index][2] + 1.5).abs() <= 0.001);
            } else {
                assert_eq!(
                    after.positions[index], before.positions[index],
                    "({i}, {j})"
                );
            }
            if !inside(i, j, grown) {
                assert_eq!(
                    after.normals[index], before.normals[index],
                    "normal ({i}, {j})"
                );
            }
        }
    }
    // The neighbours' normals lean towards the hole.
    assert!(after.normals[(20 * 200 + 9) as usize][0] > 0.1);
    // The data equals a fresh build from the same heights.
    let grid = view(&h).grid.clone().unwrap();
    assert_eq!(after, TopMesh::build(&grid, TOP_COLOUR));

    h.feed(ServerMessage::Reset { at_ns: Ns(0) });
    let reset = geometry(&h).top.clone().unwrap();
    assert!(reset.positions.iter().all(|p| p[2].abs() <= 0.001));
    assert_eq!(reset, before);
}

#[test]
fn c20_a_delta_outside_the_grid_is_ignored() {
    let mut h = with_stock();
    let revision = geometry(&h).revision;
    h.feed(delta(199, 119, 2, 1, -1000));
    h.feed(delta(500, 0, 1, 1, -1000));
    assert_eq!(geometry(&h).revision, revision);
    assert!(
        view(&h)
            .grid
            .as_ref()
            .unwrap()
            .heights()
            .iter()
            .all(|h| *h == Um(0))
    );
    // Without a stock a delta is ignored too.
    let mut none = Harness::new();
    none.feed(stock_hello(None, Vec::new()));
    none.feed(delta(0, 0, 1, 1, -1000));
    assert!(view(&none).grid.is_none());
}

#[test]
fn c21_one_frame_applies_every_delta_that_arrived() {
    let mut h = with_stock();
    let revision = geometry(&h).revision;
    for (n, i) in [5_u32, 50, 150].into_iter().enumerate() {
        h.events
            .send(NetEvent::Message(delta(
                i,
                30,
                4,
                4,
                -1000 * (i32::try_from(n).unwrap() + 1),
            )))
            .unwrap();
    }
    h.app.update();
    assert_eq!(
        geometry(&h).revision,
        revision + 1,
        "one mesh update for three deltas"
    );
    let top = geometry(&h).top.as_ref().unwrap();
    for (n, i) in [5_usize, 50, 150].into_iter().enumerate() {
        assert!((top.positions[30 * 200 + i][2] + (n as f32 + 1.0)).abs() <= 0.001);
    }
}

/// CPU time of the calling thread (Linux `schedstat`, ns).
fn thread_cpu() -> Duration {
    let text = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap();
    Duration::from_nanos(text.split_whitespace().next().unwrap().parse().unwrap())
}

#[test]
fn c21_rebuild_and_a_32_by_32_delta_stay_within_their_cpu_ceilings() {
    let mut grid = default_stock_info().flat_stock().unwrap();
    let start = thread_cpu();
    let mut mesh = TopMesh::build(&grid, TOP_COLOUR);
    let sides = SideMesh::build(&grid, TOP_COLOUR);
    let build = thread_cpu().checked_sub(start).unwrap();
    let rect = CellRect {
        i0: 80,
        j0: 40,
        w: 32,
        h: 32,
    };
    grid.set_cells(rect, &vec![Um(-2000); 32 * 32]);
    let start = thread_cpu();
    mesh.update(&grid, rect);
    let update = thread_cpu().checked_sub(start).unwrap();
    println!("rebuild 200 x 120: {build:?}, delta 32 x 32: {update:?} thread CPU time");
    assert!(!sides.positions.is_empty());
    assert!(build <= Duration::from_millis(50), "{build:?}");
    assert!(update <= Duration::from_millis(2), "{update:?}");
}

#[test]
fn c22_s_toggles_the_stock_and_keeps_its_heights() {
    assert_eq!(key_intent(KeyCode::KeyS, false), Some(Intent::ToggleStock));
    let mut h = with_stock();
    // Four cells of 0.25 mm^2, 0.5 mm deep: 0.5 mm^3.
    h.feed(delta(0, 0, 2, 2, -500));
    let heights = view(&h).grid.clone().unwrap();
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::ToggleStock);
    h.app.update();
    assert!(!view(&h).visible);
    assert_eq!(block_visibility(&mut h), Visibility::Hidden);
    assert_eq!(view(&h).grid.as_ref(), Some(&heights));
    assert!(h.app.world().resource::<Trail>().visible, "the trail stays");
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::ToggleStock);
    h.app.update();
    assert_eq!(block_visibility(&mut h), Visibility::Inherited);
    assert!(
        readout::stock(view(&h)).starts_with("removed 0.5 mm^3"),
        "{}",
        readout::stock(view(&h))
    );
}

#[test]
fn c22_without_a_stock_there_is_no_block_and_the_toggle_does_nothing() {
    let mut h = Harness::new();
    h.feed(stock_hello(None, Vec::new()));
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::ToggleStock);
    h.app.update();
    assert!(view(&h).grid.is_none() && view(&h).visible);
    assert_eq!(block_visibility(&mut h), Visibility::Hidden);
    assert!(geometry(&h).top.is_none());
    assert_eq!(readout::stock(view(&h)), "no stock");
}

fn tool_entry(number: u32, kind: ToolShape, diameter: f64, angle: Option<f64>) -> ToolInfo {
    ToolInfo {
        number: ToolNumber(number),
        kind,
        diameter: Mm(diameter),
        angle: angle.map(Degrees),
        name: None,
        flutes: None,
        length: None,
        gauge_length: machsim_core::Mm(0.0),
    }
}

/// Lowest point and widest radius of the drawn parts (tool axis Z, tip at 0).
fn extent(tool: &Tool) -> (f32, f32) {
    parts(tool)
        .iter()
        .fold((f32::MAX, 0.0_f32), |(low, wide), part| match part.solid {
            Solid::Cylinder { radius, height } | Solid::Cone { radius, height } => {
                (low.min(part.centre_z - height / 2.0), wide.max(radius))
            }
            Solid::Sphere { radius } => (low.min(part.centre_z - radius), wide.max(radius)),
        })
}

#[test]
fn c23_the_tool_has_the_diameter_and_tip_of_its_table_entry() {
    let mut h = Harness::new();
    h.feed(stock_hello(
        Some(default_stock_info()),
        vec![
            tool_entry(1, ToolShape::Ball, 4.0, None),
            tool_entry(2, ToolShape::V, 10.0, Some(60.0)),
        ],
    ));
    for (number, kind, diameter) in [
        (1, ToolKind::Ball, 4.0),
        (2, ToolKind::V, 10.0),
        (5, ToolKind::Flat, 6.0),
    ] {
        h.feed(ServerMessage::Tool {
            programmed: None,
            at_ns: Ns(2),
            tool: ToolNumber(number),
        });
        h.feed(position(3, 12.5, 7.25, -1.5));
        let shown = h.app.world().resource::<ShownTool>().0;
        assert_eq!(
            (shown.kind(), shown.diameter()),
            (kind, Mm(diameter)),
            "T{number}"
        );
        let (low, wide) = extent(&shown);
        assert!(low.abs() <= 0.001, "T{number}: lowest point {low}");
        assert!(
            (f64::from(wide) - diameter / 2.0).abs() <= 0.001,
            "T{number}: radius {wide}"
        );
        let tip = h.tip();
        assert!(
            (tip - Vec3::new(12.5, 7.25, -1.5)).abs().max_element() <= 0.001,
            "{tip}"
        );
    }
    // The V tip: a cone of 60 degrees and 5 mm radius is 5 / tan 30 high.
    let v = Tool::v(Mm(10.0), Degrees(60.0)).unwrap();
    let Solid::Cone { height, .. } = parts(&v)[0].solid else {
        panic!()
    };
    assert!((f64::from(height) - 5.0 / 30_f64.to_radians().tan()).abs() <= 0.001);
}

#[test]
fn c24_another_format_interprets_no_stock_and_a_new_hello_replaces_the_stock() {
    let mut h = with_stock();
    h.feed(delta(0, 0, 1, 1, -700));
    h.event(NetEvent::Closed);
    assert_eq!(
        view(&h).grid.as_ref().unwrap().height(0, 0),
        Some(Um(-700)),
        "kept while the server is away"
    );
    // A new server: Hello with another stock, then Reset.
    let mut other = default_stock_info();
    other.x1 = Mm(50.0);
    other.nx = 100;
    h.event(NetEvent::Connected);
    h.feed(stock_hello(Some(other), Vec::new()));
    h.feed(ServerMessage::Reset { at_ns: Ns(0) });
    let grid = view(&h).grid.clone().unwrap();
    assert_eq!((grid.nx(), grid.height(0, 0)), (100, Some(Um(0))));
    assert_eq!(
        geometry(&h).top.as_ref().unwrap().positions.len(),
        100 * 120
    );
    // Another format: nothing after it is interpreted.
    h.event(NetEvent::Unsupported {
        found: 3,
        supported: 2,
    });
    h.feed(delta(0, 0, 1, 1, -900));
    assert_eq!(view(&h).grid.as_ref().unwrap().height(0, 0), Some(Um(0)));
    let _ = Stock::new(StockBox::default_box(), Mm(0.5)).unwrap();
}
