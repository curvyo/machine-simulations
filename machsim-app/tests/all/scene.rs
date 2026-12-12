//! Criteria 18 to 21: travel box, tool, moving parts and trail.

use bevy::prelude::*;
use machsim_app::camera::OrbitCamera;
use machsim_app::controls::Intent;
use machsim_app::model::{TRAIL_CAP, Trail};
use machsim_app::scene::{Base, Bridge, Carriage, Head, TravelBox, ViewAspect};
use machsim_core::Ns;
use machsim_core::stream::ServerMessage;

use crate::support::{Harness, position, recorded_hello};

#[test]
fn c18_hello_gives_the_travel_box_and_the_camera_frames_it() {
    let mut h = Harness::new();
    h.feed(recorded_hello());
    let (min, max) = h.app.world().resource::<TravelBox>().0.unwrap();
    assert!(
        (max - min - Vec3::new(300.0, 200.0, 100.0))
            .abs()
            .max_element()
            <= 0.001
    );
    assert!((min - Vec3::new(0.0, 0.0, -100.0)).abs().max_element() <= 0.001);

    let camera = *h.app.world().resource::<OrbitCamera>();
    let aspect = h.app.world().resource::<ViewAspect>().0;
    let view = camera.view_projection(aspect);
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            for z in [min.z, max.z] {
                let clip = view * Vec4::new(x, y, z, 1.0);
                assert!(clip.w > 0.0, "corner behind the camera");
                let ndc = clip.truncate() / clip.w;
                assert!(
                    ndc.x.abs() <= 1.0 && ndc.y.abs() <= 1.0 && ndc.z.abs() <= 1.0,
                    "{ndc}"
                );
            }
        }
    }
}

#[test]
fn c18_every_view_direction_still_holds_the_box_after_framing() {
    let mut h = Harness::new();
    h.feed(recorded_hello());
    for aspect in [0.5, 1.0, 1.6, 3.0] {
        let (min, max) = h.app.world().resource::<TravelBox>().0.unwrap();
        for (yaw, pitch) in [
            (0.0, 0.0),
            (90.0, 0.0),
            (0.0, 89.0),
            (45.0, 30.0),
            (200.0, -40.0),
        ] {
            let mut camera = OrbitCamera {
                yaw,
                pitch,
                ..OrbitCamera::default()
            };
            camera.frame(min, max, aspect);
            let view = camera.view_projection(aspect);
            for corner in [
                min,
                max,
                Vec3::new(min.x, max.y, min.z),
                Vec3::new(max.x, min.y, max.z),
            ] {
                let clip = view * corner.extend(1.0);
                let ndc = clip.truncate() / clip.w;
                assert!(
                    ndc.x.abs() <= 1.0 && ndc.y.abs() <= 1.0,
                    "aspect {aspect} yaw {yaw}: {ndc}"
                );
            }
        }
    }
}

#[test]
fn c19_the_tool_tip_is_at_the_machine_point() {
    let mut h = Harness::new();
    h.feed(recorded_hello());
    h.feed(position(1, 10.0, 20.0, -5.0));
    let tip = h.tip();
    assert!(
        (tip - Vec3::new(10.0, 20.0, -5.0)).abs().max_element() <= 0.001,
        "{tip}"
    );
}

#[test]
fn c20_the_parts_move_with_their_axes_and_the_base_stays() {
    let mut h = Harness::new();
    h.feed(recorded_hello());
    h.feed(position(1, 10.0, 20.0, -5.0));
    assert_eq!(h.translation::<Bridge>(), Vec3::new(0.0, 20.0, 0.0));
    assert_eq!(h.translation::<Carriage>(), Vec3::new(10.0, 20.0, 0.0));
    assert_eq!(h.translation::<Head>(), Vec3::new(10.0, 20.0, -5.0));
    assert_eq!(h.translation::<Base>(), Vec3::ZERO);
    // Y alone moves the bridge and what sits on it, not the base.
    h.feed(position(2, 10.0, 50.0, -5.0));
    assert_eq!(h.translation::<Bridge>().y, 50.0);
    assert_eq!(h.translation::<Base>(), Vec3::ZERO);
    // The tool is attached to the head: it follows all three.
    assert_eq!(h.tip(), Vec3::new(10.0, 50.0, -5.0));
}

fn trail(h: &Harness) -> Vec<Vec3> {
    h.app
        .world()
        .resource::<Trail>()
        .points()
        .copied()
        .collect()
}

#[test]
fn c21_the_trail_gets_a_point_per_move_and_reset_clears_it() {
    let mut h = Harness::new();
    h.feed(recorded_hello());
    h.feed(position(1, 0.0, 0.0, 0.0));
    h.feed(position(2, 0.0, 0.0, 0.0)); // did not move
    h.feed(position(3, 1.0, 0.0, 0.0));
    h.feed(position(4, 1.0, 2.0, 0.0));
    assert_eq!(trail(&h), [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 2.0, 0.0)]);
    h.feed(ServerMessage::Reset { at_ns: Ns(10) });
    assert!(trail(&h).is_empty());
    h.feed(position(5, 3.0, 3.0, 0.0));
    assert_eq!(trail(&h), [Vec3::new(3.0, 3.0, 0.0)]);
}

#[test]
fn c21_the_trail_keeps_the_newest_100_000_points() {
    let mut h = Harness::new();
    h.feed(recorded_hello());
    for i in 0..(TRAIL_CAP + 5) {
        h.events
            .send(machsim_app::net::NetEvent::Message(position(
                u64::try_from(i).unwrap(),
                i as f64 * 0.01,
                0.0,
                0.0,
            )))
            .unwrap();
    }
    h.app.update();
    let points = trail(&h);
    assert_eq!(points.len(), TRAIL_CAP);
    assert!(
        (points[0].x - 0.05).abs() < 1e-4,
        "the oldest five were dropped: {}",
        points[0].x
    );
    assert!((points[TRAIL_CAP - 1].x - (TRAIL_CAP + 4) as f32 * 0.01).abs() < 1e-2);
}

#[test]
fn c21_toggling_the_trail_hides_it_without_losing_points() {
    let mut h = Harness::new();
    h.feed(recorded_hello());
    h.feed(position(1, 0.0, 0.0, 0.0));
    h.feed(position(2, 5.0, 0.0, 0.0));
    h.app
        .world_mut()
        .resource_mut::<machsim_app::controls::Intents>()
        .0
        .push(Intent::ToggleTrail);
    h.app.update();
    assert!(!h.app.world().resource::<Trail>().visible);
    assert_eq!(trail(&h).len(), 2);
    h.app
        .world_mut()
        .resource_mut::<machsim_app::controls::Intents>()
        .0
        .push(Intent::ToggleTrail);
    h.app.update();
    assert!(h.app.world().resource::<Trail>().visible);
    assert_eq!(trail(&h).len(), 2);
}

#[test]
fn c19_c20_placement_is_a_pure_function_of_the_position() {
    use machsim_app::scene::placement;
    let at = placement(Vec3::new(10.0, 20.0, -5.0));
    assert_eq!(at.tool_tip, Vec3::new(10.0, 20.0, -5.0));
    assert_eq!(at.bridge, Vec3::new(0.0, 20.0, 0.0));
    assert_eq!(at.carriage, Vec3::new(10.0, 20.0, 0.0));
    assert_eq!(at.head, Vec3::new(10.0, 20.0, -5.0));
    // Y alone moves the bridge, the carriage and below; X only the carriage and below; Z only the head.
    let moved_y = placement(Vec3::new(10.0, 50.0, -5.0));
    assert_eq!(moved_y.bridge.y - at.bridge.y, 30.0);
    assert_eq!(moved_y.carriage - at.carriage, Vec3::new(0.0, 30.0, 0.0));
    let moved_x = placement(Vec3::new(40.0, 20.0, -5.0));
    assert_eq!(moved_x.bridge, at.bridge);
    assert_eq!(moved_x.carriage - at.carriage, Vec3::new(30.0, 0.0, 0.0));
    let moved_z = placement(Vec3::new(10.0, 20.0, -9.0));
    assert_eq!((moved_z.bridge, moved_z.carriage), (at.bridge, at.carriage));
    assert_eq!(moved_z.head - at.head, Vec3::new(0.0, 0.0, -4.0));
}
