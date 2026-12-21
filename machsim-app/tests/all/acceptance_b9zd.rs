//! Acceptance tests of spec b9zd part B for `machsim-app` (criteria 18, 21 to 25 and the key and control
//! parts of 22 and 24), on the app's pure seams: the folded state (`Sim`, `Trail`), the controls' messages,
//! the readout texts, the camera and the link thread with an in-process fake server. No window, no GPU.
//! Criteria 19 and 20 (tool tip and bridge placement) need the Bevy scene systems; they are not here.
//! Expected values are hand-written from the spec; messages are JSON lines of the spec's table.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::float_cmp,
    clippy::similar_names,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]

use std::io::Write;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use bevy::input::keyboard::KeyCode;
use bevy::math::{Vec3, Vec4};
use machsim_app::camera::{Drag, DragState, OrbitCamera, View};
use machsim_app::controls::{Intent, SPEED_STEPS, key_intent, messages};
use machsim_app::model::{Connection, Sim, TRAIL_CAP, Trail};
use machsim_app::net::{self, NetConfig, NetEvent};
use machsim_app::readout;
use machsim_core::Ns;
use machsim_core::stream::{ClientMessage, ServerMessage, decode_server, encode_client};

// ---------------------------------------------------------------------------------------------
// Adapter.
// ---------------------------------------------------------------------------------------------

const RECORDED_HELLO: &str = r#"{"t":"Hello","format_version":15,"source":"recorded","machine":{"name":"generic-3axis","axes":[{"min":0.0,"max":300.0},{"min":0.0,"max":200.0},{"min":-100.0,"max":0.0}],"table":{"x0":-20.0,"y0":-20.0,"x1":320.0,"y1":220.0,"top_z":-20.0}},"duration_ns":5000000000,"controls":["Play","Pause","Speed","Seek"],"stock":null,"tools":[],"config":{"machine":null,"tools":null,"material":null},"available":{"machines":[],"tools":[],"materials":[]},"changer":{"kind":"manual","change_time_ns":0,"slots":[],"rack":null},"material":null,"warnings":[]}"#;
const LIVE_HELLO: &str = r#"{"t":"Hello","format_version":15,"source":"live","machine":{"name":"generic-3axis","axes":[{"min":0.0,"max":300.0},{"min":0.0,"max":200.0},{"min":-100.0,"max":0.0}],"table":{"x0":-20.0,"y0":-20.0,"x1":320.0,"y1":220.0,"top_z":-20.0}},"controls":[],"stock":null,"tools":[],"config":{"machine":null,"tools":null,"material":null},"available":{"machines":[],"tools":[],"materials":[]},"changer":{"kind":"manual","change_time_ns":0,"slots":[],"rack":null},"material":null,"warnings":[]}"#;

fn msg(json: &str) -> ServerMessage {
    decode_server(1, json)
        .expect("line decodes")
        .expect("not blank")
}

fn feed(sim: &mut Sim, trail: &mut Trail, json: &str) {
    sim.apply(NetEvent::Message(msg(json)), trail);
}

fn recorded_sim() -> (Sim, Trail) {
    let mut sim = Sim::new(PathBuf::from("/run/user/1000/machsim.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    feed(&mut sim, &mut trail, RECORDED_HELLO);
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"State","playing":false,"speed":1.0,"at_ns":0}"#,
    );
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Position","at_ns":0,"x":0.0,"y":0.0,"z":0.0}"#,
    );
    (sim, trail)
}

fn sent(messages: Vec<ClientMessage>) -> Vec<String> {
    messages.iter().map(encode_client).collect()
}

fn camera_at(yaw: f32, pitch: f32, distance: f32) -> OrbitCamera {
    OrbitCamera {
        target: Vec3::ZERO,
        yaw,
        pitch,
        distance,
    }
}

/// Where a world point lands in normalised device coordinates (x, y, depth), if in front of the camera.
fn ndc(camera: &OrbitCamera, aspect: f32, point: Vec3) -> Option<Vec3> {
    let clip: Vec4 = camera.view_projection(aspect) * point.extend(1.0);
    if clip.w <= 0.0 {
        return None;
    }
    Some(Vec3::new(clip.x / clip.w, clip.y / clip.w, clip.z / clip.w))
}

// ---------------------------------------------------------------------------------------------
// Criterion 18: the travel box of generic-3axis and the framing that holds all its corners.
// ---------------------------------------------------------------------------------------------

#[test]
fn criterion_18_hello_gives_the_travel_and_framing_holds_all_corners() {
    let (sim, _trail) = recorded_sim();
    let info = sim.info.as_ref().expect("Hello folded");
    assert_eq!(info.machine, "generic-3axis");
    assert_eq!(info.travel, vec![(0.0, 300.0), (0.0, 200.0), (-100.0, 0.0)]);

    let (min, max) = (Vec3::new(0.0, 0.0, -100.0), Vec3::new(300.0, 200.0, 0.0));
    for aspect in [1280.0_f32 / 800.0, 4.0 / 3.0, 0.6] {
        let mut camera = camera_at(45.0, 30.0, 1000.0);
        camera.frame(min, max, aspect);
        for x in [min.x, max.x] {
            for y in [min.y, max.y] {
                for z in [min.z, max.z] {
                    let p = ndc(&camera, aspect, Vec3::new(x, y, z)).unwrap_or_else(|| {
                        panic!("corner {x},{y},{z} behind the camera (aspect {aspect})")
                    });
                    assert!(
                        p.x.abs() <= 1.0 && p.y.abs() <= 1.0,
                        "corner {x},{y},{z} outside the view at aspect {aspect}: {p:?}"
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Criterion 21: the trail.
// ---------------------------------------------------------------------------------------------

#[test]
fn criterion_21_trail_gets_a_point_per_moving_position_and_reset_clears_it() {
    let (mut sim, mut trail) = recorded_sim();
    let start = trail.points().count();
    assert_eq!(start, 1, "the start Position is the first point");

    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Position","at_ns":1,"x":10.0,"y":20.0,"z":-5.0}"#,
    );
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Position","at_ns":2,"x":10.0,"y":20.0,"z":-5.0}"#,
    );
    assert_eq!(
        trail.len(),
        2,
        "a Position that did not move the tool adds no point"
    );
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Position","at_ns":3,"x":11.0,"y":20.0,"z":-5.0}"#,
    );
    assert_eq!(trail.len(), 3);

    feed(&mut sim, &mut trail, r#"{"t":"Reset","at_ns":0}"#);
    assert!(trail.is_empty(), "Reset clears the trail");
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Position","at_ns":0,"x":0.0,"y":0.0,"z":0.0}"#,
    );
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Position","at_ns":4,"x":1.0,"y":0.0,"z":0.0}"#,
    );
    assert_eq!(trail.len(), 2, "the Positions after Reset refill it");
}

#[test]
fn criterion_21_trail_keeps_at_most_100_000_points_oldest_dropped() {
    assert_eq!(TRAIL_CAP, 100_000);
    let mut trail = Trail::default();
    for i in 0..(TRAIL_CAP + 5) {
        trail.push(Vec3::new(i as f32, 0.0, 0.0));
    }
    assert_eq!(trail.len(), TRAIL_CAP, "capped");
    let first = trail.points().next().expect("a point");
    assert_eq!(first.x, 5.0, "the five oldest were dropped");
    assert_eq!(trail.points().last().unwrap().x, (TRAIL_CAP + 4) as f32);
}

#[test]
fn criterion_21_hiding_the_trail_keeps_its_points() {
    let mut trail = Trail::default();
    for i in 0..10 {
        trail.push(Vec3::new(i as f32, 0.0, 0.0));
    }
    assert!(trail.visible, "shown by default");
    trail.visible = false;
    assert_eq!(trail.len(), 10, "hidden trail keeps its points");
    trail.visible = true;
    assert_eq!(trail.len(), 10);
}

// ---------------------------------------------------------------------------------------------
// Criterion 22: controls send the messages of the UX section; speed steps and their ends; live disables.
// ---------------------------------------------------------------------------------------------

#[test]
fn criterion_22_speed_steps_are_the_listed_ones_and_brackets_map_to_them() {
    let steps: Vec<Option<f64>> = SPEED_STEPS.to_vec();
    assert_eq!(
        steps,
        vec![
            Some(0.1),
            Some(0.25),
            Some(0.5),
            Some(1.0),
            Some(2.0),
            Some(5.0),
            Some(10.0),
            Some(50.0),
            Some(100.0),
            None
        ],
        "speed steps, max last"
    );
    assert_eq!(
        key_intent(KeyCode::BracketLeft, false),
        Some(Intent::SpeedDown)
    );
    assert_eq!(
        key_intent(KeyCode::BracketRight, false),
        Some(Intent::SpeedUp)
    );
}

#[test]
fn criterion_22_speed_does_not_go_below_0_1_or_above_max() {
    let (mut sim, mut trail) = recorded_sim();
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"State","playing":false,"speed":0.1,"at_ns":0}"#,
    );
    for factor in sent(messages(&sim, Intent::SpeedDown)) {
        assert!(
            !factor.contains("0.05") && !factor.contains("\"factor\":0.0"),
            "below 0.1 sent: {factor}"
        );
    }
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"State","playing":false,"speed":"max","at_ns":0}"#,
    );
    for line in sent(messages(&sim, Intent::SpeedUp)) {
        assert!(
            !line.contains("\"factor\":1") && !line.contains("\"factor\":2"),
            "above max sent: {line}"
        );
    }
}

#[test]
fn criterion_22_play_pause_and_replay_send_the_listed_messages() {
    let (mut sim, mut trail) = recorded_sim();
    assert_eq!(
        sent(messages(&sim, Intent::PlayPause)),
        vec![r#"{"t":"Play"}"#]
    );
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"State","playing":true,"speed":1.0,"at_ns":10}"#,
    );
    assert_eq!(
        sent(messages(&sim, Intent::PlayPause)),
        vec![r#"{"t":"Pause"}"#]
    );
    assert_eq!(
        sent(messages(&sim, Intent::Restart)),
        vec![r#"{"t":"Seek","at_ns":0}"#]
    );
    assert_eq!(
        sent(messages(&sim, Intent::SeekBy(1.0))).len(),
        1,
        "one seek for a seek by seconds"
    );
    feed(&mut sim, &mut trail, r#"{"t":"Ended","at_ns":5000000000}"#);
    assert_eq!(
        sent(messages(&sim, Intent::PlayPause)),
        vec![r#"{"t":"Seek","at_ns":0}"#, r#"{"t":"Play"}"#],
        "at the end the button is replay: seek 0, then play"
    );
}

#[test]
fn criterion_22_live_source_sends_nothing_for_unsupported_controls() {
    let mut sim = Sim::new(PathBuf::from("/tmp/x.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    feed(&mut sim, &mut trail, LIVE_HELLO);
    for intent in [
        Intent::PlayPause,
        Intent::Restart,
        Intent::SeekBy(-1.0),
        Intent::SeekTo(1000),
        Intent::SeekFraction(0.5),
        Intent::SpeedUp,
        Intent::SpeedDown,
        Intent::SpeedStep(0),
    ] {
        assert!(
            messages(&sim, intent).is_empty(),
            "live: {intent:?} sends nothing"
        );
    }
    assert!(!sim.supports(machsim_core::stream::Control::Play));
}

#[test]
fn criterion_22_keys_map_to_intents() {
    assert_eq!(key_intent(KeyCode::Space, false), Some(Intent::PlayPause));
    assert_eq!(key_intent(KeyCode::Home, false), Some(Intent::Restart));
    assert_eq!(
        key_intent(KeyCode::ArrowLeft, false),
        Some(Intent::SeekBy(-1.0))
    );
    assert_eq!(
        key_intent(KeyCode::ArrowRight, true),
        Some(Intent::SeekBy(10.0))
    );
    assert_eq!(key_intent(KeyCode::KeyF, false), Some(Intent::Frame));
    assert_eq!(key_intent(KeyCode::KeyT, false), Some(Intent::ToggleTrail));
    assert_eq!(key_intent(KeyCode::Tab, false), Some(Intent::TogglePanel));
    assert_eq!(
        key_intent(KeyCode::Digit1, false),
        Some(Intent::View(View::Front))
    );
    assert_eq!(
        key_intent(KeyCode::Digit3, false),
        Some(Intent::View(View::Side))
    );
    assert_eq!(
        key_intent(KeyCode::Digit7, false),
        Some(Intent::View(View::Top))
    );
    assert_eq!(
        key_intent(KeyCode::Digit0, false),
        Some(Intent::View(View::Isometric))
    );
    assert_eq!(key_intent(KeyCode::KeyQ, false), None);
}

// ---------------------------------------------------------------------------------------------
// Criterion 23: readout texts and the timeline handle.
// ---------------------------------------------------------------------------------------------

#[test]
fn criterion_23_readout_shows_position_spindle_coolant_tool_and_time() {
    let (mut sim, mut trail) = recorded_sim();
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Position","at_ns":2500000000,"x":10.0,"y":20.0,"z":-5.0}"#,
    );
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"State","playing":true,"speed":1.0,"at_ns":2500000000}"#,
    );
    assert_eq!(readout::axes(&sim), ["10.000", "20.000", "-5.000"]);
    assert_eq!(readout::spindle(&sim), "off");
    assert_eq!(readout::coolant(&sim), "off");
    assert_eq!(readout::tool(&sim), "-", "no tool before the first change");
    assert_eq!(readout::time_line(&sim), "00:02.5 / 00:05.0");
    assert!(
        (readout::timeline_fraction(&sim) - 0.5).abs() < 1e-9,
        "handle at at_ns / duration_ns"
    );

    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Spindle","at_ns":2500000000,"on":true,"ccw":false,"s":1200000}"#,
    );
    assert!(
        readout::spindle(&sim).contains("1200") && readout::spindle(&sim).contains("cw"),
        "{}",
        readout::spindle(&sim)
    );
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Coolant","at_ns":2500000000,"flood":true,"mist":false}"#,
    );
    assert_eq!(readout::coolant(&sim), "flood");
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Tool","at_ns":2500000000,"tool":2}"#,
    );
    assert!(
        readout::tool(&sim).contains('2'),
        "tool 2 shown: {}",
        readout::tool(&sim)
    );
}

#[test]
fn criterion_23_clock_format_is_mm_ss_tenths() {
    assert_eq!(readout::clock(Ns(0)), "00:00.0");
    assert_eq!(readout::clock(Ns(65_300_000_000)), "01:05.3");
}

#[test]
fn criterion_23_live_time_is_elapsed_only() {
    let mut sim = Sim::new(PathBuf::from("/tmp/x.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    feed(&mut sim, &mut trail, LIVE_HELLO);
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"State","playing":true,"speed":1.0,"at_ns":65000000000}"#,
    );
    assert_eq!(
        readout::time_line(&sim),
        "01:05.0",
        "no total for a live run"
    );
}

// ---------------------------------------------------------------------------------------------
// Criterion 24: mouse drags, wheel zoom, the drag that starts over a panel, and the named views.
// ---------------------------------------------------------------------------------------------

#[test]
fn criterion_24_orbit_is_0_4_degrees_per_pixel_and_pitch_is_clamped() {
    let mut drag = DragState::default();
    let mut camera = camera_at(0.0, 0.0, 1000.0);
    drag.press(Drag::Orbit, false);
    drag.motion(&mut camera, 10.0, 0.0);
    assert!(
        (camera.yaw - 4.0).abs() < 1e-4,
        "yaw changes by 0.4 degrees per px, got {}",
        camera.yaw
    );
    drag.release(Drag::Orbit);

    let mut up = camera_at(0.0, 0.0, 1000.0);
    drag.press(Drag::Orbit, false);
    drag.motion(&mut up, 0.0, 100_000.0);
    drag.release(Drag::Orbit);
    assert!(up.pitch.abs() <= 89.0 + 1e-4, "pitch clamped: {}", up.pitch);
    let mut down = camera_at(0.0, 0.0, 1000.0);
    drag.press(Drag::Orbit, false);
    drag.motion(&mut down, 0.0, -100_000.0);
    drag.release(Drag::Orbit);
    assert!(
        down.pitch.abs() <= 89.0 + 1e-4,
        "pitch clamped the other way: {}",
        down.pitch
    );
    assert!(
        (up.pitch.abs() - 89.0).abs() < 1e-3 || (down.pitch.abs() - 89.0).abs() < 1e-3,
        "clamped to 89"
    );
}

#[test]
fn criterion_24_pan_moves_the_target_and_a_drag_over_a_panel_moves_nothing() {
    let mut drag = DragState::default();
    let mut camera = camera_at(0.0, 0.0, 1000.0);
    drag.press(Drag::Pan, false);
    drag.motion(&mut camera, 5.0, 5.0);
    drag.release(Drag::Pan);
    assert_ne!(camera.target, Vec3::ZERO, "right or middle drag pans");

    let mut blocked = camera_at(30.0, 20.0, 1000.0);
    let before = blocked;
    drag.press(Drag::Orbit, true);
    drag.motion(&mut blocked, 40.0, 40.0);
    drag.release(Drag::Orbit);
    drag.press(Drag::Pan, true);
    drag.motion(&mut blocked, 40.0, 40.0);
    drag.release(Drag::Pan);
    assert_eq!(
        blocked, before,
        "a drag that starts over an egui panel moves nothing"
    );
}

#[test]
fn criterion_24_wheel_zooms_between_50_and_5000_mm() {
    let mut zoom_in = camera_at(0.0, 0.0, 1000.0);
    zoom_in.zoom(1.0e6);
    let mut zoom_out = camera_at(0.0, 0.0, 1000.0);
    zoom_out.zoom(-1.0e6);
    let mut ends = [zoom_in.distance, zoom_out.distance];
    ends.sort_by(f32::total_cmp);
    assert_eq!(ends, [50.0, 5000.0], "clamped to 50 mm and 5000 mm");
}

#[test]
fn criterion_24_f_frames_and_named_views_turn_the_camera() {
    assert_eq!(key_intent(KeyCode::KeyF, false), Some(Intent::Frame));
    let mut camera = camera_at(10.0, 10.0, 800.0);
    camera.view(View::Front);
    assert_eq!(camera.pitch, 0.0, "front looks level");
    camera.view(View::Top);
    assert!(camera.pitch > 80.0, "top looks down: {}", camera.pitch);
    camera.view(View::Isometric);
    assert!(
        (camera.yaw - 45.0).abs() < 1e-3 && (camera.pitch - 30.0).abs() < 1e-3,
        "isometric yaw 45, pitch 30"
    );
    assert_eq!(camera.distance, 800.0, "a named view keeps the distance");
}

// ---------------------------------------------------------------------------------------------
// Criterion 25: waiting, connected, disconnected, unsupported; the link thread with a fake server.
// ---------------------------------------------------------------------------------------------

#[test]
fn criterion_25_waiting_then_connected_then_disconnected_keeps_the_last_scene() {
    let socket = PathBuf::from("/run/user/1000/machsim.sock");
    let mut sim = Sim::new(socket.clone());
    let mut trail = Trail::default();
    assert_eq!(
        readout::status(&sim),
        format!("No server at {}", socket.display())
    );
    sim.apply(NetEvent::Waiting, &mut trail);
    assert_eq!(sim.connection, Connection::Waiting);
    assert!(
        readout::status(&sim).starts_with("No server at "),
        "{}",
        readout::status(&sim)
    );

    sim.apply(NetEvent::Connected, &mut trail);
    feed(&mut sim, &mut trail, RECORDED_HELLO);
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Position","at_ns":1,"x":10.0,"y":20.0,"z":-5.0}"#,
    );
    assert_eq!(sim.connection, Connection::Connected);

    sim.apply(NetEvent::Closed, &mut trail);
    assert_eq!(sim.connection, Connection::Disconnected);
    assert_eq!(readout::status(&sim), "Disconnected");
    assert!(sim.info.is_some(), "the last scene is kept");
    assert_eq!(
        readout::axes(&sim),
        ["10.000", "20.000", "-5.000"],
        "the last position is kept"
    );
    assert!(!trail.is_empty(), "the trail is kept while disconnected");

    sim.apply(NetEvent::Connected, &mut trail);
    feed(&mut sim, &mut trail, RECORDED_HELLO);
    assert!(trail.is_empty(), "reconnecting clears the trail");
}

#[test]
fn criterion_25_other_format_version_is_shown_and_nothing_more_is_interpreted() {
    let mut sim = Sim::new(PathBuf::from("/tmp/x.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    sim.apply(
        NetEvent::Unsupported {
            found: 2,
            supported: 1,
        },
        &mut trail,
    );
    assert_eq!(
        sim.connection,
        Connection::Unsupported {
            found: 2,
            supported: 1
        }
    );
    assert_eq!(
        readout::status(&sim),
        "stream format 2 not supported, this app speaks 1"
    );
    let before = sim.position;
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Position","at_ns":1,"x":10.0,"y":20.0,"z":-5.0}"#,
    );
    assert_eq!(sim.position, before, "no further messages are interpreted");
}

fn temp_socket(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(format!("b9zd-app-{tag}-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

fn wait_event(
    events: &std::sync::mpsc::Receiver<NetEvent>,
    want: impl Fn(&NetEvent) -> bool,
) -> NetEvent {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(left) {
            Ok(event) if want(&event) => return event,
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => panic!("no wanted event within 10 s"),
            Err(RecvTimeoutError::Disconnected) => panic!("link thread ended"),
        }
    }
}

#[test]
fn criterion_25_link_reports_waiting_without_blocking_then_connects_when_the_server_appears() {
    let socket = temp_socket("wait");
    let started = Instant::now();
    let link = net::spawn(NetConfig {
        socket: socket.clone(),
        retry: Duration::from_millis(50),
    });
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "spawn does not block"
    );

    // No server yet: Waiting is reported again and again, once per retry.
    let _ = wait_event(&link.events, |e| matches!(e, NetEvent::Waiting));
    let _ = wait_event(&link.events, |e| matches!(e, NetEvent::Waiting));

    // The server appears: it accepts, sends Hello and a Position.
    let listener = UnixListener::bind(&socket).expect("fake server binds");
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("app connects");
        stream.write_all(RECORDED_HELLO.as_bytes()).unwrap();
        stream.write_all(b"\n").unwrap();
        stream
            .write_all(br#"{"t":"Position","at_ns":0,"x":1.0,"y":2.0,"z":-3.0}"#)
            .unwrap();
        stream.write_all(b"\n").unwrap();
        std::thread::sleep(Duration::from_millis(500));
    });
    let _ = wait_event(&link.events, |e| matches!(e, NetEvent::Connected));
    let hello = wait_event(&link.events, |e| matches!(e, NetEvent::Message(_)));
    assert!(matches!(hello, NetEvent::Message(_)));
    server.join().unwrap();
    drop(link);
    let _ = std::fs::remove_file(&socket);
}

#[test]
fn criterion_25_link_stops_at_another_format_version() {
    let socket = temp_socket("fmt");
    let listener = UnixListener::bind(&socket).expect("fake server binds");
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("app connects");
        // Format 3 since spec ed3f: a version 1 Hello is another format.
        let hello = RECORDED_HELLO.replace("\"format_version\":15", "\"format_version\":1");
        // The app closes the link as soon as it has read the version, so these writes may hit a closed peer
        // (EPIPE, issue 39): that is what the test expects, not a failure of the fake server.
        let _ = stream.write_all(hello.as_bytes());
        let _ = stream.write_all(b"\n");
        let _ = stream.write_all(br#"{"t":"Position","at_ns":0,"x":1.0,"y":2.0,"z":-3.0}"#);
        let _ = stream.write_all(b"\n");
        std::thread::sleep(Duration::from_millis(800));
    });
    let link = net::spawn(NetConfig {
        socket: socket.clone(),
        retry: Duration::from_millis(50),
    });
    let event = wait_event(&link.events, |e| matches!(e, NetEvent::Unsupported { .. }));
    assert_eq!(
        event,
        NetEvent::Unsupported {
            found: 1,
            supported: 15
        }
    );
    let deadline = Instant::now() + Duration::from_millis(400);
    while Instant::now() < deadline {
        if let Ok(NetEvent::Message(message)) = link.events.recv_timeout(Duration::from_millis(50))
        {
            panic!("message after an unsupported format: {message:?}");
        }
    }
    drop(link);
    server.join().unwrap();
    let _ = std::fs::remove_file(&socket);
}
