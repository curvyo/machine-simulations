//! Issue 32: no gantry by default (`M` brings it back), the stock lies on the table, a detailed cutter that turns while
//! the spindle runs.

use std::f32::consts::TAU;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use machsim_app::controls::{Intent, Intents, key_intent};
use machsim_app::cutter::{
    CORE, Holder, Surface, collet_surface, cutting_length, flutes, nose_surface, nut_surface,
    shank_radius, spin_rate, tip_height, tool_surface, twist_per_mm,
};
use machsim_app::machine_shape::{MachineShape, ShapeInput, TOLERANCE, TableBox};
use machsim_app::scene::{FrameShown, Machine, Tool as ToolEntity};
use machsim_app::tool_shape::{SHANK, ShownTool, ToolDetail};
use machsim_core::stock::{Tool, ToolKind};
use machsim_core::stream::{ServerMessage, ToolInfo, ToolShape};
use machsim_core::{Degrees, Mm, Ns, SpindleS, ToolNumber};

use crate::support::{Harness, default_stock_info, position, stock_hello};

const TOL: f32 = 1e-3;

fn detail(flutes: u32, length: f64) -> ToolDetail {
    ToolDetail {
        flutes: Some(flutes),
        length: Some(Mm(length)),
        gauge_length: machsim_core::Mm(0.0),
    }
}

/// The ATC library's tools: flat 6 and 3, ball 6 and 3, V 60 degrees 10 mm, V 90 degrees 20 mm.
fn library() -> Vec<(Tool, ToolDetail)> {
    vec![
        (Tool::flat(Mm(6.0)).unwrap(), detail(3, 25.0)),
        (Tool::flat(Mm(3.0)).unwrap(), detail(2, 15.0)),
        (Tool::ball(Mm(6.0)).unwrap(), detail(2, 25.0)),
        (Tool::ball(Mm(3.0)).unwrap(), detail(2, 15.0)),
        (Tool::v(Mm(10.0), Degrees(60.0)).unwrap(), detail(2, 10.0)),
        (Tool::v(Mm(20.0), Degrees(90.0)).unwrap(), detail(2, 12.0)),
        (Tool::default_flat(), ToolDetail::default()),
    ]
}

fn radial(p: [f32; 3]) -> f32 {
    p[0].hypot(p[1])
}

fn well_formed(surface: &Surface) {
    assert_eq!(surface.positions.len(), surface.normals.len());
    assert_eq!(surface.positions.len(), surface.shade.len());
    assert_eq!(surface.indices.len() % 3, 0);
    assert!(
        surface
            .indices
            .iter()
            .all(|i| (*i as usize) < surface.positions.len())
    );
    for n in &surface.normals {
        let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!((length - 1.0).abs() < 1e-3, "{n:?}");
    }
}

#[test]
fn issue32_every_tool_has_its_tip_at_the_origin_its_diameter_and_its_tip_shape() {
    for (tool, detail) in library() {
        let name = format!("{:?} {:?}", tool.kind(), tool.diameter());
        let surface = tool_surface(&tool, detail);
        well_formed(&surface);
        // Cheap: built once per tool.
        assert!(surface.positions.len() < 20_000, "{name}");
        let r = tool.radius().0 as f32;
        let low = surface
            .positions
            .iter()
            .map(|p| p[2])
            .fold(f32::MAX, f32::min);
        let high = surface
            .positions
            .iter()
            .map(|p| p[2])
            .fold(f32::MIN, f32::max);
        assert!(low.abs() <= TOL, "{name}: lowest point {low}");
        assert!((high - SHANK).abs() <= TOL, "{name}: up to the collet");
        let cutting = cutting_length(&tool, detail);
        let widest = surface
            .positions
            .iter()
            .filter(|p| p[2] <= cutting)
            .map(|p| radial(*p))
            .fold(0.0, f32::max);
        assert!((widest - r).abs() <= TOL, "{name}: cutting radius {widest}");
        // Nothing reaches outside the tip shape of the kind.
        for p in &surface.positions {
            let limit = match tool.kind() {
                ToolKind::Flat => r,
                ToolKind::Ball if p[2] < r => (r * r - (r - p[2]).powi(2)).max(0.0).sqrt(),
                ToolKind::V if p[2] < tip_height(&tool) => r * p[2] / tip_height(&tool),
                ToolKind::Ball | ToolKind::V => r.max(shank_radius(&tool)),
            };
            assert!(radial(*p) <= limit + TOL, "{name}: {p:?} outside {limit}");
        }
        // The shank is round and in the collet's range.
        let shank = shank_radius(&tool);
        assert!((1.5..=3.0).contains(&shank), "{name}");
        let top: Vec<f32> = surface
            .positions
            .iter()
            .filter(|p| (p[2] - SHANK).abs() <= TOL && radial(**p) > 0.1)
            .map(|p| radial(*p))
            .collect();
        assert!(!top.is_empty());
        assert!(top.iter().all(|t| (t - shank).abs() <= TOL), "{name}");
    }
    // The V's cone has the angle of the table: 60 degrees and 5 mm radius are 5 / tan 30 high.
    let v = Tool::v(Mm(10.0), Degrees(60.0)).unwrap();
    assert!((tip_height(&v) - 5.0 / 30_f32.to_radians().tan()).abs() <= TOL);
    assert!((cutting_length(&v, detail(2, 10.0)) - 10.0).abs() <= TOL);
    // Without a length the flutes are three diameters long.
    let flat = Tool::flat(Mm(6.0)).unwrap();
    assert!((cutting_length(&flat, ToolDetail::default()) - 18.0).abs() <= TOL);
}

/// The radii of the ring of `surface` at height `z`, in the order of their angle.
fn ring(surface: &Surface, z: f32) -> Vec<(f32, f32)> {
    let mut points: Vec<(f32, f32)> = surface
        .positions
        .iter()
        .filter(|p| (p[2] - z).abs() <= 1e-4 && radial(**p) > 1e-3)
        .map(|p| (p[1].atan2(p[0]).rem_euclid(TAU), radial(*p)))
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-5);
    points
}

/// The ring heights inside the fluted part.
fn fluted_heights(surface: &Surface, from: f32, to: f32) -> Vec<f32> {
    let mut zs: Vec<f32> = surface
        .positions
        .iter()
        .map(|p| p[2])
        .filter(|z| *z > from && *z < to)
        .collect();
    zs.sort_by(f32::total_cmp);
    zs.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    zs
}

/// The number of gullets (runs below the middle of land and core) around a ring.
fn gullets(points: &[(f32, f32)]) -> usize {
    let land = points.iter().map(|(_, radius)| *radius).fold(0.0, f32::max);
    let middle = land * (1.0 + CORE) / 2.0;
    let below: Vec<bool> = points.iter().map(|(_, radius)| *radius < middle).collect();
    (0..below.len())
        .filter(|&i| below[i] && !below[(i + below.len() - 1) % below.len()])
        .count()
}

#[test]
fn issue32_the_flutes_follow_the_table_and_wind_as_a_helix() {
    for (tool, detail) in library() {
        let name = format!("{:?} {:?} {:?}", tool.kind(), tool.diameter(), detail);
        let surface = tool_surface(&tool, detail);
        let cutting = cutting_length(&tool, detail);
        // A V-bit's flutes run down its cone.
        let from = match tool.kind() {
            ToolKind::V => 0.3 * tip_height(&tool),
            ToolKind::Flat | ToolKind::Ball => tip_height(&tool) + 0.2,
        };
        let zs = fluted_heights(&surface, from, cutting - 0.2);
        assert!(zs.len() >= 2, "{name}: {zs:?}");
        let n = flutes(detail);
        for z in [zs[0], zs[zs.len() - 1]] {
            assert_eq!(gullets(&ring(&surface, z)), n as usize, "{name} at {z}");
        }
        // The deepest point of a gullet turns with the height: a right-hand helix, straight for a V-bit.
        let deepest = |z: f32| {
            ring(&surface, z)
                .into_iter()
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap()
                .0
        };
        let (z0, z1) = (zs[0], zs[zs.len() / 3]);
        let pitch = TAU / n as f32;
        let turned = (deepest(z1) - deepest(z0)).rem_euclid(pitch);
        let expected = (twist_per_mm(&tool) * (z1 - z0)).rem_euclid(pitch);
        let step = TAU / (16 * n).max(32) as f32;
        let off = (turned - expected)
            .abs()
            .min(pitch - (turned - expected).abs());
        assert!(
            off <= 1.5 * step,
            "{name}: turned {turned}, wanted {expected}"
        );
    }
    assert_eq!(flutes(ToolDetail::default()), 2);
    assert!(twist_per_mm(&Tool::flat(Mm(6.0)).unwrap()) > 0.0);
    assert!(twist_per_mm(&Tool::ball(Mm(6.0)).unwrap()) > 0.0);
    assert_eq!(
        twist_per_mm(&Tool::v(Mm(10.0), Degrees(60.0)).unwrap()),
        0.0
    );
}

fn z_range(surface: &Surface) -> (f32, f32) {
    surface
        .positions
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), p| {
            (lo.min(p[2]), hi.max(p[2]))
        })
}

fn widest(surface: &Surface) -> f32 {
    surface
        .positions
        .iter()
        .map(|p| radial(*p))
        .fold(0.0, f32::max)
}

#[test]
fn issue32_collet_nut_and_nose_stack_over_the_tool() {
    for spindle in [40.0, 52.0, 80.0] {
        let holder = Holder::of(spindle);
        for shank in [1.5, 3.0] {
            let (collet, nut, nose) = (
                collet_surface(holder, shank),
                nut_surface(holder, shank),
                nose_surface(holder),
            );
            for s in [&collet, &nut, &nose] {
                well_formed(s);
            }
            let (c, n, o) = (z_range(&collet), z_range(&nut), z_range(&nose));
            assert!(
                (c.0 - SHANK).abs() <= TOL,
                "the collet starts at the stick-out"
            );
            assert!((n.0 - c.1).abs() <= TOL && (o.0 - n.1).abs() <= TOL);
            assert!((o.1 - SHANK - holder.height()).abs() <= TOL);
            // The collet grips the shank; the nut is wider than the collet, the nose wider than the nut.
            let inner = collet
                .positions
                .iter()
                .map(|p| radial(*p))
                .fold(f32::MAX, f32::min);
            assert!((inner - shank).abs() <= TOL);
            assert!(widest(&collet) < holder.nut_radius);
            assert!(holder.nut_radius < widest(&nut) && widest(&nut) < widest(&nose));
        }
    }
}

fn pine() -> (Vec3, Vec3) {
    (Vec3::new(0.0, 0.0, -20.0), Vec3::new(100.0, 60.0, 0.0))
}

#[test]
fn issue32_the_stock_lies_on_the_table_and_the_head_clears_the_cutter() {
    for travel in [
        (Vec3::new(0.0, 0.0, -100.0), Vec3::new(300.0, 200.0, 0.0)),
        (Vec3::new(0.0, 0.0, -60.0), Vec3::new(300.0, 180.0, 0.0)),
        (Vec3::new(0.0, 0.0, -10.0), Vec3::new(300.0, 200.0, 0.0)),
    ] {
        // Spec mr92 part B: the machine states a table top at the stock's bottom (-20), whatever its travel.
        let shape = MachineShape::new(ShapeInput {
            table: TableBox {
                min: (travel.0.x - 20.0, travel.0.y - 20.0),
                max: (travel.1.x + 20.0, travel.1.y + 20.0),
                top: Some(-20.0),
            },
            travel,
            stock: Some(pine()),
            rack: None,
        });
        assert!((shape.table_top + 20.0).abs() <= TOLERANCE, "{travel:?}");
        assert!((shape.base[0].max().z + 20.0).abs() <= TOLERANCE);
        assert_eq!(shape.base.len(), 1, "no riser");
        // The spindle body starts above the round cutter assembly.
        let body = shape.head[shape.head.len() - 1];
        let top = SHANK + Holder::of(shape.spindle).height();
        assert!((body.min().z - top).abs() <= TOLERANCE);
        for part in &shape.head {
            assert!(part.min().z >= SHANK - TOLERANCE);
        }
    }
    let bare = MachineShape::new(ShapeInput {
        // A table as the server states it (here: the travel plus 20 mm, its top at -100); the app draws what it is told.
        table: TableBox {
            min: (-20.0, -20.0),
            max: (320.0, 220.0),
            top: Some(-100.0),
        },
        travel: (Vec3::new(0.0, 0.0, -100.0), Vec3::new(300.0, 200.0, 0.0)),
        stock: None,
        rack: None,
    });
    assert!((bare.table_top + 100.0).abs() <= TOLERANCE);
}

#[test]
fn issue32_the_frame_is_hidden_by_default_and_m_toggles_it() {
    assert_eq!(key_intent(KeyCode::KeyM, false), Some(Intent::ToggleFrame));
    let mut h = Harness::new();
    h.feed(stock_hello(Some(default_stock_info()), Vec::new()));
    assert_eq!(*h.app.world().resource::<FrameShown>(), FrameShown(false));
    for wanted in [true, false] {
        h.app
            .world_mut()
            .resource_mut::<Intents>()
            .0
            .push(Intent::ToggleFrame);
        h.app.update();
        assert_eq!(h.app.world().resource::<FrameShown>().0, wanted);
    }
    // Without the frame the whole view is lower than the gantry's beam.
    let shape = h.app.world().resource::<Machine>().0.clone().unwrap();
    assert!(shape.bounds(false).1.z < shape.bounds(true).1.z);
    let (low, high) = shape.bounds(false);
    assert!(low.z <= shape.floor + TOLERANCE);
    assert!(high.z >= SHANK + Holder::of(shape.spindle).height() - TOLERANCE);
}

fn spindle(on: bool, ccw: bool) -> ServerMessage {
    ServerMessage::Spindle {
        at_ns: Ns(1),
        on,
        ccw,
        s: SpindleS::whole(18_000),
    }
}

fn turn(h: &mut Harness) -> Quat {
    h.app.update();
    let world = h.app.world_mut();
    world
        .query_filtered::<&Transform, With<ToolEntity>>()
        .single(world)
        .unwrap()
        .rotation
}

#[test]
fn issue32_the_cutter_turns_while_the_spindle_runs() {
    assert_eq!(spin_rate(false, false), 0.0);
    assert!(spin_rate(true, false) < 0.0, "M3 is clockwise from above");
    assert!(spin_rate(true, true) > 0.0);
    // Visible, far below a real spindle: between half a turn and five turns per second.
    assert!((0.5 * TAU..=5.0 * TAU).contains(&spin_rate(true, false).abs()));

    let mut h = Harness::new();
    h.app
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            50,
        )));
    h.feed(stock_hello(Some(default_stock_info()), Vec::new()));
    h.feed(position(1, 12.0, 8.0, -2.0));
    let still = turn(&mut h);
    assert!(turn(&mut h).abs_diff_eq(still, 1e-6), "off: still");
    h.feed(spindle(true, false));
    let a = turn(&mut h);
    let b = turn(&mut h);
    let (axis, angle) = (a.inverse() * b).to_axis_angle();
    assert!(angle > 1e-3, "on: turning");
    assert!(axis.z.abs() > 0.999, "about the tool axis: {axis}");
    let tip = h.tip();
    assert!((tip - Vec3::new(12.0, 8.0, -2.0)).abs().max_element() <= 0.001);
    h.feed(spindle(false, false));
    let stopped = turn(&mut h);
    assert!(turn(&mut h).abs_diff_eq(stopped, 1e-6), "off again");
}

#[test]
fn issue32_the_shown_tool_carries_the_tables_flutes_and_length() {
    let mut h = Harness::new();
    h.feed(stock_hello(
        Some(default_stock_info()),
        vec![ToolInfo {
            number: ToolNumber(3),
            kind: ToolShape::Ball,
            diameter: Mm(6.0),
            angle: None,
            name: None,
            flutes: Some(4),
            length: Some(Mm(22.0)),
            gauge_length: machsim_core::Mm(0.0),
        }],
    ));
    h.feed(ServerMessage::Tool {
        programmed: None,
        at_ns: Ns(1),
        tool: ToolNumber(3),
    });
    let shown = *h.app.world().resource::<ShownTool>();
    assert_eq!(shown.0.kind(), ToolKind::Ball);
    assert_eq!(shown.1, detail(4, 22.0));
    h.feed(ServerMessage::Tool {
        programmed: None,
        at_ns: Ns(2),
        tool: ToolNumber(9),
    });
    assert_eq!(
        h.app.world().resource::<ShownTool>().1,
        ToolDetail::default()
    );
}
