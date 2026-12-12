//! Criterion 24: mouse drags, the wheel and the views.

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use machsim_app::camera::{Drag, DragState, OrbitCamera, View};
use machsim_app::controls::{Intent, Intents};

use machsim_app::scene::{TravelBox, ViewAspect};

use crate::support::{Harness, recorded_hello};

#[test]
fn c24_a_drag_turns_yaw_and_pitch_by_0_4_degrees_per_pixel() {
    let mut camera = OrbitCamera::default();
    let (yaw, pitch) = (camera.yaw, camera.pitch);
    camera.orbit(10.0, 5.0);
    assert!((camera.yaw - (yaw + 4.0)).abs() < 1e-4);
    assert!((camera.pitch - (pitch + 2.0)).abs() < 1e-4);
    camera.orbit(-100.0, 0.0);
    assert!((camera.yaw - (yaw + 4.0 - 40.0)).abs() < 1e-3);
}

#[test]
fn c24_pitch_is_clamped_to_89_degrees() {
    let mut camera = OrbitCamera::default();
    camera.orbit(0.0, 10_000.0);
    assert_eq!(camera.pitch, 89.0);
    camera.orbit(0.0, -100_000.0);
    assert_eq!(camera.pitch, -89.0);
}

#[test]
fn c24_the_wheel_zooms_between_50_and_5000_mm() {
    let mut camera = OrbitCamera::default();
    let before = camera.distance;
    camera.zoom(1.0);
    assert!(camera.distance < before, "positive wheel zooms in");
    camera.zoom(-1.0);
    assert!((camera.distance - before).abs() < 1e-2);
    camera.zoom(1_000.0);
    assert_eq!(camera.distance, 50.0);
    camera.zoom(-1_000.0);
    assert_eq!(camera.distance, 5_000.0);
}

#[test]
fn c24_a_right_or_middle_drag_pans_the_target_and_keeps_the_distance() {
    let mut camera = OrbitCamera::default();
    let (target, distance) = (camera.target, camera.distance);
    camera.pan(30.0, 0.0);
    assert!((camera.target - target).length() > 1.0);
    assert_eq!(camera.distance, distance);
    // Panning sideways moves along the camera's right axis only.
    let right = camera.transform().right();
    let moved = camera.target - target;
    assert!(moved.normalize().dot(-*right) > 0.999, "{moved}");
}

#[test]
fn c24_a_drag_that_starts_over_a_panel_moves_nothing() {
    let mut drag = DragState::default();
    let mut camera = OrbitCamera::default();
    let before = camera;
    drag.press(Drag::Orbit, true);
    drag.motion(&mut camera, 50.0, 50.0);
    assert_eq!(camera, before);
    drag.release(Drag::Orbit);
    drag.press(Drag::Orbit, false);
    drag.motion(&mut camera, 50.0, 0.0);
    assert_ne!(camera, before);
    // A drag that starts on the scene goes on when the pointer crosses a panel.
    drag.press(Drag::Pan, true);
    let after = camera;
    drag.motion(&mut camera, 10.0, 0.0);
    assert_ne!(camera.yaw, after.yaw);
}

#[test]
fn c24_the_mouse_resources_drive_the_camera_and_the_ui_flag_blocks_them() {
    let mut h = Harness::new();
    h.feed(recorded_hello());
    let start = *h.app.world().resource::<OrbitCamera>();
    {
        let world = h.app.world_mut();
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        world.resource_mut::<AccumulatedMouseMotion>().delta = Vec2::new(10.0, 0.0);
    }
    h.app.update();
    let moved = *h.app.world().resource::<OrbitCamera>();
    assert!(
        (moved.yaw - start.yaw - 4.0).abs() < 1e-3,
        "{} -> {}",
        start.yaw,
        moved.yaw
    );

    // Wheel over a panel zooms nothing.
    {
        let world = h.app.world_mut();
        world.resource_mut::<machsim_app::scene::UiHover>().pointer = true;
        let mut scroll = world.resource_mut::<AccumulatedMouseScroll>();
        scroll.unit = MouseScrollUnit::Line;
        scroll.delta = Vec2::new(0.0, 3.0);
    }
    h.app.update();
    assert_eq!(
        h.app.world().resource::<OrbitCamera>().distance,
        moved.distance
    );
}

#[test]
fn c24_f_frames_the_box_again_and_the_number_keys_pick_views() {
    // Issue 21: `F` frames the whole machine (which holds the travel box), `0` returns to the default framing.
    let mut h = Harness::new();
    h.feed(recorded_hello());
    let framed = *h.app.world().resource::<OrbitCamera>();
    h.app.world_mut().resource_mut::<OrbitCamera>().zoom(5.0);
    h.app
        .world_mut()
        .resource_mut::<OrbitCamera>()
        .pan(40.0, 10.0);
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::Frame);
    h.app.update();
    let machine = *h.app.world().resource::<OrbitCamera>();
    let (min, max) = h.app.world().resource::<TravelBox>().0.unwrap();
    let aspect = h.app.world().resource::<ViewAspect>().0;
    let view = machine.view_projection(aspect);
    for corner in [
        min,
        max,
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(max.x, min.y, max.z),
    ] {
        let clip = view * corner.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        assert!(
            clip.w > 0.0 && ndc.x.abs() <= 1.0 && ndc.y.abs() <= 1.0,
            "{ndc}"
        );
    }
    assert!(
        machine.distance > framed.distance,
        "the machine is larger than its travel"
    );
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::View(View::Isometric));
    h.app.update();
    let again = *h.app.world().resource::<OrbitCamera>();
    assert!((again.distance - framed.distance).abs() < 1e-3);
    assert!((again.target - framed.target).length() < 1e-3);

    let mut camera = again;
    camera.view(View::Top);
    assert_eq!((camera.yaw, camera.pitch), (0.0, 89.0));
    camera.view(View::Front);
    assert_eq!((camera.yaw, camera.pitch), (0.0, 0.0));
    camera.view(View::Side);
    assert_eq!((camera.yaw, camera.pitch), (90.0, 0.0));
    camera.view(View::Isometric);
    assert_eq!((camera.yaw, camera.pitch), (45.0, 30.0));
    // From the side the camera is on +X, in front it is on -Y, above it is above.
    camera.view(View::Side);
    assert!(camera.transform().translation.x > camera.target.x + 1.0);
    camera.view(View::Front);
    assert!(camera.transform().translation.y < camera.target.y - 1.0);
    camera.view(View::Top);
    assert!(camera.transform().translation.z > camera.target.z + 1.0);
}

#[test]
fn issue36_a_press_over_the_bar_belongs_to_the_ui_even_before_egui_knows() {
    use bevy_egui::egui::{Pos2, Rect, vec2};
    use machsim_app::ui::pointer_on_ui;
    let free = Rect::from_min_size(Pos2::new(300.0, 0.0), vec2(700.0, 700.0));
    // The timeline slider sits in the bottom bar, below the free rect; egui has not seen the press yet.
    assert!(pointer_on_ui(Some(Pos2::new(600.0, 740.0)), free, false));
    assert!(pointer_on_ui(Some(Pos2::new(100.0, 300.0)), free, false));
    assert!(!pointer_on_ui(Some(Pos2::new(600.0, 300.0)), free, false));
    assert!(pointer_on_ui(Some(Pos2::new(600.0, 300.0)), free, true));
    assert!(!pointer_on_ui(None, free, false));
}
