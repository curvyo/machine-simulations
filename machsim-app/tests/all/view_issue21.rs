//! Issue 21: the machine model derives from the travel, the default camera frames the work, `F` the machine.

use bevy::prelude::*;
use machsim_app::camera::{OrbitCamera, View};
use machsim_app::controls::{Intent, Intents};
use machsim_app::cutter::Holder;
use machsim_app::framing::{Framing, with_cutter, work_box};
use machsim_app::machine_shape::{MachineShape, Part, ShapeInput, TOLERANCE, TableBox};
use machsim_app::scene::{Machine, ViewAspect};
use machsim_app::tool_shape::SHANK;

use crate::support::{Harness, default_stock_info, position, stock_hello};

/// A table X `x`, Y `y` with its top at `top` (what `MachineInfo.table` says, spec mr92 part B).
fn table(x: (f32, f32), y: (f32, f32), top: f32) -> TableBox {
    TableBox {
        min: (x.0, y.0),
        max: (x.1, y.1),
        top: Some(top),
    }
}

/// The built-in machine with the default stock, the hobby router and the ATC router with pine and its rack, each with its
/// table and the stock lying on it (spec mr92 part B changed these inputs: the table is the machine's, the stock lies on it).
fn machines() -> Vec<(&'static str, ShapeInput)> {
    let pine = |bottom: f32| {
        Some((
            Vec3::new(0.0, 0.0, bottom),
            Vec3::new(100.0, 60.0, bottom + 20.0),
        ))
    };
    vec![
        (
            "generic-3axis",
            ShapeInput {
                table: table((-20.0, 320.0), (-20.0, 220.0), -20.0),
                travel: (Vec3::new(0.0, 0.0, -100.0), Vec3::new(300.0, 200.0, 0.0)),
                stock: pine(-20.0),
                rack: None,
            },
        ),
        (
            "hobby-router",
            ShapeInput {
                table: table((-20.0, 320.0), (-20.0, 200.0), -60.0),
                travel: (Vec3::new(0.0, 0.0, -60.0), Vec3::new(300.0, 180.0, 0.0)),
                stock: pine(-60.0),
                rack: None,
            },
        ),
        (
            "atc-router",
            ShapeInput {
                table: table((-40.0, 640.0), (-60.0, 460.0), -120.0),
                travel: (Vec3::new(0.0, 0.0, -120.0), Vec3::new(600.0, 400.0, 0.0)),
                stock: pine(-120.0),
                rack: Some((Vec3::new(150.0, 380.0, 0.0), Vec3::new(400.0, 380.0, 0.0))),
            },
        ),
        (
            "no stock",
            ShapeInput {
                table: table((-20.0, 320.0), (-20.0, 220.0), -100.0),
                travel: (Vec3::new(0.0, 0.0, -100.0), Vec3::new(300.0, 200.0, 0.0)),
                stock: None,
                rack: None,
            },
        ),
    ]
}

fn corners((min, max): (Vec3, Vec3)) -> Vec<Vec3> {
    let mut all = Vec::new();
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            for z in [min.z, max.z] {
                all.push(Vec3::new(x, y, z));
            }
        }
    }
    all
}

fn contains_xy(part: &Part, (min, max): (Vec3, Vec3)) -> bool {
    part.min().x <= min.x + TOLERANCE
        && part.min().y <= min.y + TOLERANCE
        && part.max().x >= max.x - TOLERANCE
        && part.max().y >= max.y - TOLERANCE
}

#[test]
fn issue21_the_table_lies_under_the_travel_box_and_the_stock_and_the_rack() {
    for (name, input) in machines() {
        let shape = MachineShape::new(input);
        let table = shape.base[0];
        let (min, max) = input.travel;
        // Spec mr92 part B: the table top is the machine's own (here the lowest tip), the stock lies on it.
        let top = input.table.top.unwrap();
        assert!(
            (table.max().z - top).abs() <= TOLERANCE,
            "{name}: the table top is the stock bottom or the lowest tip"
        );
        assert!(
            contains_xy(&table, input.travel),
            "{name}: the table covers the travel"
        );
        if let Some(stock) = input.stock {
            assert!(
                contains_xy(&table, stock),
                "{name}: the table covers the stock"
            );
        }
        if let Some((first, last)) = input.rack {
            assert!(
                contains_xy(&table, (first, last)),
                "{name}: the table covers the rack"
            );
        }
        assert!(max.z > min.z);
    }
}

#[test]
fn issue21_the_stock_stands_on_the_table_at_its_coordinates() {
    // Lead note (2026-12-12, issue 32): the riser of issue 21 is gone; the stock lies on the table at every travel.
    for (name, input) in machines() {
        let shape = MachineShape::new(input);
        let Some((low, _)) = input.stock else {
            continue;
        };
        assert!(
            (shape.table_top - low.z).abs() <= TOLERANCE,
            "{name}: the stock lies on the table"
        );
    }
    let shape = MachineShape::new(ShapeInput {
        table: table((-20.0, 320.0), (-20.0, 220.0), -20.0),
        travel: (Vec3::new(0.0, 0.0, -10.0), Vec3::new(300.0, 200.0, 0.0)),
        stock: Some((Vec3::new(0.0, 0.0, -20.0), Vec3::new(100.0, 60.0, 0.0))),
        rack: None,
    });
    assert!((shape.table_top + 20.0).abs() <= TOLERANCE);
}

#[test]
fn issue21_the_gantry_spans_the_travel_and_clears_the_work() {
    for (name, input) in machines() {
        let shape = MachineShape::new(input);
        let (min, max) = input.travel;
        let beam = shape.bridge[2];
        let table = shape.base[0];
        // The side plates stand outside the table and reach from the floor to the beam.
        for side in &shape.bridge[..2] {
            assert!(
                !side.overlaps(&table),
                "{name}: a side plate cuts the table"
            );
            assert!((side.min().z - shape.floor).abs() <= TOLERANCE, "{name}");
            assert!(side.max().z >= beam.max().z - TOLERANCE, "{name}");
        }
        assert!(
            beam.min().x <= shape.bridge[0].min().x + TOLERANCE,
            "{name}"
        );
        assert!(
            beam.max().x >= shape.bridge[1].max().x - TOLERANCE,
            "{name}"
        );
        // The beam runs above everything the tool passes over, and behind the tool tip.
        let mut under = max.z;
        if let Some((_, high)) = input.stock {
            under = under.max(high.z);
        }
        if let Some((first, _)) = input.rack {
            under = under.max(first.z + SHANK);
        }
        assert!(beam.min().z > under, "{name}: the beam is above the work");
        assert!(beam.min().y > 0.0, "{name}: the beam is behind the tool");
        assert!(shape.carriage[0].min().z > under, "{name}");
        // At every corner of the travel no moving part cuts another or the base, except the head over the work
        // (a deep plunge is the travel's, not the model's).
        for tip in corners(input.travel) {
            let at = machsim_app::scene::placement(tip);
            let bridge: Vec<Part> = shape.bridge.iter().map(|p| p.moved(at.bridge)).collect();
            let carriage: Vec<Part> = shape
                .carriage
                .iter()
                .map(|p| p.moved(at.carriage))
                .collect();
            let head: Vec<Part> = shape.head.iter().map(|p| p.moved(at.head)).collect();
            for moving in bridge.iter().chain(&carriage) {
                for fixed in &shape.base {
                    assert!(
                        !moving.overlaps(fixed),
                        "{name} at {tip}: {moving:?} cuts {fixed:?}"
                    );
                }
            }
            for h in &head {
                for other in bridge.iter().chain(&carriage) {
                    assert!(
                        !h.overlaps(other),
                        "{name} at {tip}: head {h:?} cuts {other:?}"
                    );
                }
                assert!(
                    h.min().z >= tip.z + SHANK - TOLERANCE,
                    "{name}: the tool hangs free"
                );
            }
            for c in &carriage {
                for b in &bridge {
                    assert!(!c.overlaps(b), "{name} at {tip}: carriage cuts the bridge");
                }
            }
            // The Z plate stays on the carriage over the whole Z travel.
            let (plate, slide) = (head[0], carriage[0]);
            assert!(
                plate.max().z > slide.min().z && plate.min().z < slide.max().z,
                "{name} at {tip}: the Z plate left the carriage"
            );
        }
        let (low, high) = shape.bounds(true);
        assert!(low.cmple(min).all() && high.cmpge(max).all(), "{name}");
    }
}

#[test]
fn issue21_the_work_is_the_stock_and_the_trail() {
    let travel = (Vec3::new(0.0, 0.0, -100.0), Vec3::new(300.0, 200.0, 0.0));
    let stock = (Vec3::new(0.0, 0.0, -20.0), Vec3::new(100.0, 60.0, 0.0));
    let trail = (Vec3::new(-5.0, 10.0, -3.0), Vec3::new(30.0, 25.0, 5.0));
    assert_eq!(work_box(None, None, travel), travel);
    assert_eq!(work_box(Some(stock), None, travel), stock);
    assert_eq!(work_box(None, Some(trail), travel), trail);
    assert_eq!(
        work_box(Some(stock), Some(trail), travel),
        (Vec3::new(-5.0, 0.0, -20.0), Vec3::new(100.0, 60.0, 5.0))
    );
}

fn ndc(camera: &OrbitCamera, aspect: f32, point: Vec3) -> Vec3 {
    let clip = camera.view_projection(aspect) * point.extend(1.0);
    assert!(clip.w > 0.0, "{point} behind the camera");
    clip.truncate() / clip.w
}

/// The share of the view's width and height the box fills, after asserting every corner is inside.
fn fill(camera: &OrbitCamera, aspect: f32, b: (Vec3, Vec3)) -> f32 {
    let points: Vec<Vec3> = corners(b)
        .into_iter()
        .map(|c| ndc(camera, aspect, c))
        .collect();
    for p in &points {
        assert!(
            p.x.abs() <= 1.0 && p.y.abs() <= 1.0 && p.z.abs() <= 1.0,
            "{p}"
        );
    }
    let span = |f: fn(&Vec3) -> f32| {
        let (lo, hi) = points
            .iter()
            .map(f)
            .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        (hi - lo) / 2.0
    };
    span(|p| p.x).max(span(|p| p.y))
}

#[test]
fn issue21_framing_fits_the_box_tightly_from_every_direction() {
    let stock = (Vec3::new(0.0, 0.0, -20.0), Vec3::new(100.0, 60.0, 0.0));
    let machine = MachineShape::new(machines()[2].1).bounds(true);
    for aspect in [0.5, 1.0, 1.6, 3.0] {
        for (yaw, pitch) in [
            (0.0, 0.0),
            (90.0, 0.0),
            (0.0, 89.0),
            (45.0, 30.0),
            (200.0, -40.0),
        ] {
            for b in [stock, machine] {
                let mut camera = OrbitCamera {
                    yaw,
                    pitch,
                    ..OrbitCamera::default()
                };
                camera.frame(b.0, b.1, aspect);
                if camera.distance > 50.0 {
                    let share = fill(&camera, aspect, b);
                    assert!(
                        share >= 0.8,
                        "aspect {aspect} yaw {yaw} pitch {pitch}: {share}"
                    );
                }
            }
        }
    }
}

fn camera(h: &Harness) -> (OrbitCamera, f32) {
    let world = h.app.world();
    (
        *world.resource::<OrbitCamera>(),
        world.resource::<ViewAspect>().0,
    )
}

fn push(h: &mut Harness, intent: Intent) {
    h.app.world_mut().resource_mut::<Intents>().0.push(intent);
    h.app.update();
}

#[test]
fn issue21_the_default_camera_follows_the_work_and_f_frames_the_machine() {
    let mut h = Harness::new();
    h.feed(stock_hello(Some(default_stock_info()), Vec::new()));
    let stock = (Vec3::new(0.0, 0.0, -20.0), Vec3::new(100.0, 60.0, 0.0));
    let (cam, aspect) = camera(&h);
    assert_eq!((cam.yaw, cam.pitch), (45.0, 30.0));
    // Lead note (2026-12-12, issue 32): the framed work has room for the cutter over it; the stock and the cutter fill
    // the view together.
    let shape = h.app.world().resource::<Machine>().0.clone().unwrap();
    let holder = Holder::of(shape.spindle);
    let framed = with_cutter(stock, SHANK + holder.height(), holder.nose_radius);
    assert!(
        fill(&cam, aspect, framed) >= 0.8,
        "the stock and the cutter fill the view"
    );

    // The trail grows the work; the camera follows.
    h.feed(position(1, 0.0, 0.0, 5.0));
    h.feed(position(2, -40.0, 30.0, 5.0));
    h.app.update();
    let (cam, aspect) = camera(&h);
    fill(
        &cam,
        aspect,
        (Vec3::new(-40.0, 0.0, -20.0), Vec3::new(100.0, 60.0, 5.0)),
    );

    // F frames the whole machine (issue 32: without the hidden frame) and stops following.
    push(&mut h, Intent::Frame);
    let shape = h.app.world().resource::<Machine>().0.clone().unwrap();
    let (cam, aspect) = camera(&h);
    fill(&cam, aspect, shape.bounds(false));
    assert_eq!(*h.app.world().resource::<Framing>(), Framing::Free);
    h.feed(position(3, 200.0, 150.0, 5.0));
    assert_eq!(camera(&h).0, cam, "a free camera stays");

    // `0` is the default camera again: isometric, following the work.
    h.app
        .world_mut()
        .resource_mut::<OrbitCamera>()
        .orbit(50.0, 20.0);
    push(&mut h, Intent::View(View::Isometric));
    let (cam, aspect) = camera(&h);
    assert_eq!((cam.yaw, cam.pitch), (45.0, 30.0));
    assert_eq!(*h.app.world().resource::<Framing>(), Framing::Work);
    fill(
        &cam,
        aspect,
        (Vec3::new(-40.0, 0.0, -20.0), Vec3::new(200.0, 150.0, 5.0)),
    );
}

#[test]
fn issue21_moving_the_camera_by_hand_stops_following() {
    use bevy::input::mouse::AccumulatedMouseMotion;
    let mut h = Harness::new();
    h.feed(stock_hello(Some(default_stock_info()), Vec::new()));
    {
        let world = h.app.world_mut();
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        world.resource_mut::<AccumulatedMouseMotion>().delta = Vec2::new(10.0, 0.0);
    }
    h.app.update();
    {
        let world = h.app.world_mut();
        world.resource_mut::<AccumulatedMouseMotion>().delta = Vec2::ZERO;
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
    }
    h.app.update();
    assert_eq!(*h.app.world().resource::<Framing>(), Framing::Free);
    let before = camera(&h).0;
    h.feed(position(1, 250.0, 180.0, 0.0));
    assert_eq!(camera(&h).0, before);
}
