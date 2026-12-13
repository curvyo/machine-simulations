//! Spec hzak part A in the app (criteria 12 to 21): the Job panel's texts, typed fields, picking, dragging, snapping,
//! handles, arrow keys, undo, the discard question and the live and disconnected states. The geometry runs as pure
//! functions of camera, viewport and block; the keys and the mouse also run through the scene app without a window.

use std::time::Duration;

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::math::{Vec2, Vec3};
use bevy::prelude::{ButtonInput, KeyCode, MouseButton};
use machsim_app::camera::{OrbitCamera, PITCH_LIMIT};
use machsim_app::job_edit::{
    FieldState, HISTORY_MAX, JobIntent, JobUi, Pending, Typed, commit_text, format_mm,
};
use machsim_app::job_panel;
use machsim_app::model::{LIVE_JOB_FIXED, Sim};
use machsim_app::net::NetEvent;
use machsim_app::scene::{UiHover, ViewRect};
use machsim_app::stock_edit::{JobIntents, Nudger, Pointer, PointerInput, StockEdit};
use machsim_app::stock_pick::{
    DragKind, Guide, HANDLES, Handle, Hit, Limits, View, drag, handle_point, hit_test,
};
use machsim_core::job::{Anchor, JobInfo, JobValues, OriginPoint, StockField, StockValues};
use machsim_core::stream::{ClientMessage, Control, ServerMessage, Source};
use machsim_core::{Mm, Ns};

use crate::support::{ALL, Harness, hello};

const TOP: f32 = -2.0;
const TRAVEL: ((f64, f64), (f64, f64)) = ((0.0, 300.0), (0.0, 200.0));

fn pine_sign() -> StockValues {
    StockValues {
        x: Mm(50.0),
        y: Mm(40.0),
        length: Mm(160.0),
        width: Mm(90.0),
        thickness: Mm(18.0),
        top_z: Mm(-2.0),
    }
}

fn job_info(dirty: bool) -> JobInfo {
    JobInfo {
        name: Some("pine-sign".to_owned()),
        dirty,
        values: JobValues {
            machine: Some("hobby-router".to_owned()),
            tools: Some("hobby-tools".to_owned()),
            material: Some("pine".to_owned()),
            stock: Some(pine_sign()),
            anchor: Anchor::FrontLeft,
            start_tool: Some(2),
            confirm: true,
            ..JobValues::default()
        },
        cell: Some(Mm(0.15)),
        origin_point: Some(OriginPoint {
            x: Mm(50.0),
            y: Mm(40.0),
            z: Mm(-2.0),
        }),
    }
}

fn job_hello(source: Source, dirty: bool) -> ServerMessage {
    let controls: &[Control] = if source == Source::Recorded {
        &ALL
    } else {
        &[]
    };
    let mut message = hello(source, Some(60_000_000_000), controls);
    if let ServerMessage::Hello {
        job,
        available,
        config,
        ..
    } = &mut message
    {
        *job = job_info(dirty);
        available.jobs = vec!["my-sign".to_owned(), "pine-sign".to_owned()];
        config.job = Some("pine-sign".to_owned());
    }
    message
}

/// A harness that has connected and been told about `pine-sign`.
pub fn connected(source: Source, dirty: bool) -> Harness {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(job_hello(source, dirty));
    h
}

fn sent_jobs(h: &Harness) -> Vec<ClientMessage> {
    h.sent()
}

// ---- criterion 12: what the panel shows -------------------------------------------------------------------------

#[test]
fn c12_the_panel_shows_the_job_choice_and_the_stock_in_the_shortest_form() {
    let h = connected(Source::Recorded, true);
    let sim = h.sim();
    assert_eq!(job_panel::title(sim), "pine-sign \u{2022}");
    assert_eq!(
        job_panel::entries(sim),
        [
            ("my-sign".to_owned(), false),
            ("pine-sign".to_owned(), true)
        ]
    );
    let fields = job_panel::stock_fields(sim).unwrap();
    let shown: Vec<(&str, &str)> = fields.iter().map(|(_, l, t)| (*l, t.as_str())).collect();
    assert_eq!(
        shown,
        [
            ("X", "50"),
            ("Y", "40"),
            ("Length", "160"),
            ("Width", "90"),
            ("Thickness", "18")
        ]
    );
    assert_eq!(job_panel::top_line(sim).as_deref(), Some("Top Z -2"));
    assert_eq!(job_panel::cell_line(sim).as_deref(), Some("Cell 0.15 mm"));
    let clean = connected(Source::Recorded, false);
    assert_eq!(job_panel::title(clean.sim()), "pine-sign");
    assert_eq!(job_panel::heading(clean.sim()), "Job");
    assert_eq!(
        [
            format_mm(160.0),
            format_mm(0.15),
            format_mm(-2.0),
            format_mm(73.4),
            format_mm(0.0004)
        ],
        ["160", "0.15", "-2", "73.4", "0"]
    );
}

// ---- criterion 13: typed fields ---------------------------------------------------------------------------------

#[test]
fn c13_enter_sends_one_set_job_with_only_that_value_changed() {
    let h = connected(Source::Recorded, false);
    let mut ui = JobUi::default();
    let sent = ui.handle(
        JobIntent::Typed(StockField::Length, "120".to_owned()),
        h.sim(),
    );
    let mut expected = h.sim().job.values.clone();
    expected.stock.as_mut().unwrap().length = Mm(120.0);
    assert_eq!(sent, [ClientMessage::SetJob { job: expected }]);
    // The thickness moves only the top: the bottom stays at -20.
    let mut ui = JobUi::default();
    let sent = ui.handle(
        JobIntent::Typed(StockField::Thickness, "10".to_owned()),
        h.sim(),
    );
    let ClientMessage::SetJob { job } = &sent[0] else {
        panic!("{sent:?}")
    };
    let stock = job.stock.unwrap();
    assert_eq!((stock.thickness, stock.top_z), (Mm(10.0), Mm(-10.0)));
}

#[test]
fn c13_esc_restores_the_value_and_wrong_texts_send_nothing_and_mark_the_field() {
    let h = connected(Source::Recorded, false);
    let mut ui = JobUi::default();
    assert!(
        ui.handle(JobIntent::Revert(StockField::Length), h.sim())
            .is_empty()
    );
    assert_eq!(ui.fields[2], FieldState::default());
    for text in ["0", "-5", "abc", "100001", ""] {
        let sent = ui.handle(
            JobIntent::Typed(StockField::Length, text.to_owned()),
            h.sim(),
        );
        assert!(sent.is_empty(), "{text}");
        let state = &ui.fields[2];
        assert_eq!(state.text.as_deref(), Some(text));
        assert_eq!(
            state.error.as_deref(),
            Some("above 0, at most 100000 mm"),
            "{text}"
        );
    }
    // Esc takes the wrong text back.
    ui.handle(JobIntent::Revert(StockField::Length), h.sim());
    assert_eq!(ui.fields[2], FieldState::default());
    // The same value again, and a value with its unit, are not new edits.
    assert_eq!(
        commit_text(&h.sim().job.values, StockField::Length, "160"),
        Typed::Unchanged
    );
    assert!(matches!(
        commit_text(&h.sim().job.values, StockField::X, "-30 mm"),
        Typed::Send(_)
    ));
    assert_eq!(
        commit_text(&h.sim().job.values, StockField::X, "100001"),
        Typed::Invalid("-100000 to 100000 mm".to_owned())
    );
}

// ---- criteria 14 to 16: picking, dragging, snapping, handles -----------------------------------------------------

fn top_view(stock: &StockValues) -> View {
    let centre = Vec3::new(
        (stock.x.0 + stock.length.0 / 2.0) as f32,
        (stock.y.0 + stock.width.0 / 2.0) as f32,
        TOP,
    );
    View {
        camera: OrbitCamera {
            target: centre,
            yaw: 0.0,
            pitch: PITCH_LIMIT,
            distance: 500.0,
        },
        origin: Vec2::new(300.0, 0.0),
        size: Vec2::new(700.0, 700.0),
    }
}

fn at(view: &View, x: f64, y: f64) -> Vec2 {
    view.project(Vec3::new(x as f32, y as f32, TOP)).unwrap()
}

/// What the left button does in a frame.
#[derive(Clone, Copy)]
enum Edge {
    Down,
    Held,
    Up,
}

fn input(cursor: Vec2, edge: Edge, alt: bool) -> PointerInput {
    PointerInput {
        cursor: Some(cursor),
        pressed: matches!(edge, Edge::Down),
        held: matches!(edge, Edge::Down | Edge::Held),
        released: matches!(edge, Edge::Up),
        alt,
        over_ui: false,
    }
}

fn click(edit: &mut StockEdit, view: &View, stock: &StockValues, at: Vec2) -> Option<StockValues> {
    let down = edit.pointer(view, stock, TRAVEL, &input(at, Edge::Down, false));
    let up = edit.pointer(view, stock, TRAVEL, &input(at, Edge::Up, false));
    down.or(up)
}

/// Presses on `from`, moves to `to`, releases; the ghost seen during the move and what the release sends.
fn drag_screen(
    edit: &mut StockEdit,
    view: &View,
    stock: &StockValues,
    (from, to): (Vec2, Vec2),
    alt: bool,
) -> (Option<StockValues>, Option<StockValues>) {
    assert_eq!(
        edit.pointer(view, stock, TRAVEL, &input(from, Edge::Down, alt)),
        None
    );
    assert!(edit.drag.is_some(), "the press grabbed the selected stock");
    assert_eq!(
        edit.pointer(view, stock, TRAVEL, &input(to, Edge::Held, alt)),
        None
    );
    let ghost = edit.ghost;
    let sent = edit.pointer(view, stock, TRAVEL, &input(to, Edge::Up, alt));
    (ghost, sent)
}

#[test]
fn c14_a_click_selects_and_sends_nothing_a_drag_on_the_selection_moves_with_a_1mm_snap() {
    let stock = pine_sign();
    let view = top_view(&stock);
    let inside = at(&view, 130.0, 85.0);
    let mut edit = StockEdit::default();
    // An unselected stock: a press does not grab it (the camera orbits); a click selects.
    assert_eq!(
        edit.pointer(&view, &stock, TRAVEL, &input(inside, Edge::Down, false)),
        None
    );
    assert!(edit.drag.is_none() && !edit.selected);
    assert_eq!(
        edit.pointer(&view, &stock, TRAVEL, &input(inside, Edge::Up, false)),
        None
    );
    assert!(edit.selected, "a click on the top selects it");
    // Selected: +23.4 mm in X during the drag shows the ghost at X 73, the release sends it once.
    let target = at(&view, 130.0 + 23.4, 85.0);
    let (ghost, sent) = drag_screen(&mut edit, &view, &stock, (inside, target), false);
    assert_eq!(ghost.unwrap().x, Mm(73.0));
    let sent = sent.unwrap();
    assert_eq!(
        (sent.x, sent.y, sent.length),
        (Mm(73.0), Mm(40.0), Mm(160.0))
    );
    assert!(edit.drag.is_none() && edit.ghost.is_none());
    // Alt held: no snap.
    let (ghost, sent) = drag_screen(&mut edit, &view, &stock, (inside, target), true);
    assert!((ghost.unwrap().x.0 - 73.4).abs() < 0.01, "{ghost:?}");
    assert!((sent.unwrap().x.0 - 73.4).abs() < 0.01);
}

#[test]
fn c14_a_press_outside_the_selection_or_a_click_without_a_move_sends_nothing() {
    let stock = pine_sign();
    let view = top_view(&stock);
    let mut edit = StockEdit::default();
    edit.selected = true;
    let outside = at(&view, 20.0, 20.0);
    let down = edit.pointer(&view, &stock, TRAVEL, &input(outside, Edge::Down, false));
    assert!(
        down.is_none() && edit.drag.is_none(),
        "the camera orbits instead"
    );
    assert_eq!(
        edit.pointer(&view, &stock, TRAVEL, &input(outside, Edge::Up, false)),
        None
    );
    assert!(!edit.selected, "a click on nothing clears the selection");
    // A press and release on the selection without a move changes nothing.
    edit.selected = true;
    let inside = at(&view, 130.0, 85.0);
    assert_eq!(click(&mut edit, &view, &stock, inside), None);
    assert!(edit.selected);
    // Esc cancels a drag and restores; a second Esc clears the selection.
    edit.pointer(&view, &stock, TRAVEL, &input(inside, Edge::Down, false));
    edit.pointer(
        &view,
        &stock,
        TRAVEL,
        &input(at(&view, 160.0, 85.0), Edge::Held, false),
    );
    assert!(edit.ghost.is_some());
    edit.escape();
    assert!(edit.drag.is_none() && edit.ghost.is_none() && edit.selected);
    edit.escape();
    assert!(!edit.selected);
}

fn limits(x: (f64, f64), y: (f64, f64), snap: bool) -> Limits {
    Limits {
        x,
        y,
        // 8 px at 500 mm over 700 px of a 45 degree view: about 4.7 mm.
        threshold: 4.7,
        snap,
    }
}

#[test]
fn c15_an_edge_within_8px_snaps_to_the_travel_the_origin_or_the_centre_with_a_guide() {
    let stock = pine_sign();
    let on = limits((0.0, 300.0), (0.0, 200.0), true);
    // The left edge 3 mm from the travel's limit snaps to it.
    let moved = drag(&stock, DragKind::Move, (-47.0, 0.0), &on);
    assert_eq!(moved.stock.x, Mm(0.0));
    assert_eq!(
        moved.guides,
        [Guide {
            on_x: true,
            at: 0.0
        }]
    );
    // The right edge near the far limit.
    let moved = drag(&stock, DragKind::Move, (88.0, 0.0), &on);
    assert_eq!(moved.stock.x, Mm(140.0), "right edge at 300");
    assert_eq!(
        moved.guides,
        [Guide {
            on_x: true,
            at: 300.0
        }]
    );
    // The front edge 2 mm from the centre line Y 100.
    let moved = drag(&stock, DragKind::Move, (0.0, 58.0), &on);
    assert_eq!(moved.stock.y, Mm(100.0));
    assert_eq!(
        moved.guides,
        [Guide {
            on_x: false,
            at: 100.0
        }]
    );
    // The machine origin line is a line of its own when the travel does not start there.
    let offset = limits((-100.0, 300.0), (0.0, 200.0), true);
    let moved = drag(&stock, DragKind::Move, (-47.0, 0.0), &offset);
    assert_eq!((moved.stock.x, moved.guides[0].at), (Mm(0.0), 0.0));
    // Alt: nothing snaps, not even to the millimetre.
    let off = limits((0.0, 300.0), (0.0, 200.0), false);
    let moved = drag(&stock, DragKind::Move, (-47.0, 58.4), &off);
    assert_eq!((moved.stock.x, moved.stock.y), (Mm(3.0), Mm(98.4)));
    assert!(moved.guides.is_empty());
    // Away from every line the millimetre grid applies.
    let moved = drag(&stock, DragKind::Move, (23.4, 7.6), &on);
    assert_eq!((moved.stock.x, moved.stock.y), (Mm(73.0), Mm(48.0)));
    assert!(moved.guides.is_empty());
}

#[test]
fn c16_eight_handles_resize_by_edge_or_corner_and_stay_inside_the_travel() {
    let stock = pine_sign();
    assert_eq!(HANDLES.len(), 8);
    let point = |h| handle_point(&stock, h);
    assert_eq!(point(Handle::West), Vec2::new(50.0, 85.0));
    assert_eq!(point(Handle::NorthEast), Vec2::new(210.0, 130.0));
    assert_eq!(point(Handle::South), Vec2::new(130.0, 40.0));
    let on = limits((0.0, 300.0), (0.0, 200.0), true);
    let east = drag(&stock, DragKind::Resize(Handle::East), (40.0, 0.0), &on).stock;
    assert_eq!(
        (east.x, east.length, east.width),
        (Mm(50.0), Mm(200.0), Mm(90.0))
    );
    let west = drag(&stock, DragKind::Resize(Handle::West), (-10.0, 0.0), &on).stock;
    assert_eq!((west.x, west.length), (Mm(40.0), Mm(170.0)));
    let corner = drag(
        &stock,
        DragKind::Resize(Handle::NorthEast),
        (30.0, 10.0),
        &on,
    )
    .stock;
    assert_eq!(
        (corner.length, corner.width, corner.x, corner.y),
        (Mm(190.0), Mm(100.0), Mm(50.0), Mm(40.0))
    );
    let south_west = drag(
        &stock,
        DragKind::Resize(Handle::SouthWest),
        (-20.0, -10.0),
        &on,
    )
    .stock;
    assert_eq!(
        (
            south_west.x,
            south_west.y,
            south_west.length,
            south_west.width
        ),
        (Mm(30.0), Mm(30.0), Mm(180.0), Mm(100.0))
    );
    // Never below 1 mm.
    let thin = drag(&stock, DragKind::Resize(Handle::West), (500.0, 0.0), &on).stock;
    assert_eq!((thin.x, thin.length), (Mm(209.0), Mm(1.0)));
    let flat = drag(&stock, DragKind::Resize(Handle::North), (0.0, -500.0), &on).stock;
    assert_eq!((flat.y, flat.width), (Mm(40.0), Mm(1.0)));
    // Kept inside the travel.
    let wide = drag(&stock, DragKind::Resize(Handle::East), (500.0, 0.0), &on).stock;
    assert_eq!((wide.x, wide.length), (Mm(50.0), Mm(250.0)));
    let pushed = drag(&stock, DragKind::Move, (500.0, 500.0), &on).stock;
    assert_eq!((pushed.x, pushed.y), (Mm(140.0), Mm(110.0)));
    // The thickness and height do not change in a drag.
    assert_eq!((pushed.thickness, pushed.top_z), (Mm(18.0), Mm(-2.0)));
}

#[test]
fn c16_the_handles_are_picked_on_screen_only_while_selected() {
    let stock = pine_sign();
    let view = top_view(&stock);
    let east = at(&view, 210.0, 85.0);
    assert_eq!(
        hit_test(&view, &stock, east, true),
        Some(Hit::Handle(Handle::East))
    );
    // Without a selection there are no handles: the edge belongs to the body (or to nothing, just outside it).
    assert!(!matches!(
        hit_test(&view, &stock, east, false),
        Some(Hit::Handle(_))
    ));
    assert_eq!(
        hit_test(&view, &stock, at(&view, 130.0, 85.0), true),
        Some(Hit::Body)
    );
    assert_eq!(hit_test(&view, &stock, at(&view, 20.0, 20.0), true), None);
    let corner = at(&view, 50.0, 40.0);
    assert_eq!(
        hit_test(&view, &stock, corner, true),
        Some(Hit::Handle(Handle::SouthWest))
    );
}

#[test]
fn c16_dragging_a_handle_through_the_pointer_sends_the_resized_block_once() {
    let stock = pine_sign();
    let view = top_view(&stock);
    let mut edit = StockEdit::default();
    edit.selected = true;
    let (from, to) = (at(&view, 210.0, 85.0), at(&view, 250.0, 85.0));
    let (ghost, sent) = drag_screen(&mut edit, &view, &stock, (from, to), false);
    assert_eq!(ghost.unwrap().length, Mm(200.0));
    let sent = sent.unwrap();
    assert_eq!((sent.x, sent.length), (Mm(50.0), Mm(200.0)));
}

// ---- criterion 17 is the server's; 18: arrows -------------------------------------------------------------------

#[test]
fn c18_arrow_presses_less_than_300ms_apart_are_one_nudge() {
    let mut nudger = Nudger::default();
    nudger.press(1.0, 0.0, 0.0);
    nudger.press(1.0, 0.0, 0.1);
    nudger.press(1.0, 0.0, 0.2);
    assert_eq!(nudger.take_due(0.3), None);
    assert_eq!(nudger.take_due(0.49), None);
    assert_eq!(nudger.take_due(0.5), Some((3.0, 0.0)));
    assert_eq!(nudger.take_due(0.9), None);
}

fn press_key(h: &mut Harness, key: KeyCode, shift: bool) {
    let world = h.app.world_mut();
    let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
    keys.clear();
    keys.release_all();
    if shift {
        keys.press(KeyCode::ShiftLeft);
    }
    keys.press(key);
    h.app.update();
    h.app
        .world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
}

#[test]
fn c18_arrows_nudge_the_selected_stock_by_1mm_or_10mm_and_seek_when_nothing_is_selected() {
    let mut h = connected(Source::Recorded, false);
    // Nothing selected: the arrows seek as before.
    press_key(&mut h, KeyCode::ArrowRight, false);
    assert!(matches!(h.sent().as_slice(), [ClientMessage::Seek { .. }]));
    h.app.world_mut().resource_mut::<StockEdit>().selected = true;
    for _ in 0..3 {
        press_key(&mut h, KeyCode::ArrowRight, false);
    }
    press_key(&mut h, KeyCode::ArrowUp, true);
    assert!(sent_jobs(&h).is_empty(), "the burst is not over yet");
    let ghost = h.app.world().resource::<StockEdit>().ghost.unwrap();
    assert_eq!((ghost.x, ghost.y), (Mm(53.0), Mm(50.0)));
    std::thread::sleep(Duration::from_millis(350));
    h.app.update();
    let sent = h.sent();
    let [ClientMessage::SetJob { job }] = sent.as_slice() else {
        panic!("one SetJob expected: {sent:?}")
    };
    let stock = job.stock.unwrap();
    assert_eq!(
        (stock.x, stock.y, stock.length),
        (Mm(53.0), Mm(50.0), Mm(160.0))
    );
    // Esc clears the selection.
    press_key(&mut h, KeyCode::Escape, false);
    assert!(!h.app.world().resource::<StockEdit>().selected);
}

// ---- the mouse through the whole app ---------------------------------------------------------------------------

fn set_view(h: &mut Harness, stock: &StockValues) -> View {
    let view = top_view(stock);
    let world = h.app.world_mut();
    *world.resource_mut::<OrbitCamera>() = view.camera;
    // The camera follows the work by default and would move away from the view the test computed.
    *world.resource_mut::<machsim_app::framing::Framing>() = machsim_app::framing::Framing::Free;
    world.resource_mut::<ViewRect>().0 = Some((
        bevy::math::UVec2::new(300, 0),
        bevy::math::UVec2::new(700, 700),
    ));
    *world.resource_mut::<Pointer>() = Pointer {
        position: None,
        scale: 1.0,
    };
    view
}

fn mouse(h: &mut Harness, cursor: Vec2, button: Option<bool>) {
    let world = h.app.world_mut();
    world.resource_mut::<Pointer>().position = Some(cursor);
    let mut buttons = world.resource_mut::<ButtonInput<MouseButton>>();
    buttons.clear();
    match button {
        Some(true) => buttons.press(MouseButton::Left),
        Some(false) => buttons.release(MouseButton::Left),
        None => {}
    }
    h.app.update();
}

#[test]
fn c14_the_mouse_selects_drags_and_sends_one_set_job_without_turning_the_camera() {
    let mut h = connected(Source::Recorded, false);
    let stock = pine_sign();
    let view = set_view(&mut h, &stock);
    let inside = at(&view, 130.0, 85.0);
    let before = *h.app.world().resource::<OrbitCamera>();
    // Click: selects.
    mouse(&mut h, inside, Some(true));
    mouse(&mut h, inside, Some(false));
    assert!(h.app.world().resource::<StockEdit>().selected);
    assert!(h.sent().is_empty());
    // Drag: the camera stays, one SetJob at the release.
    mouse(&mut h, inside, Some(true));
    h.app
        .world_mut()
        .resource_mut::<AccumulatedMouseMotion>()
        .delta = Vec2::new(30.0, 0.0);
    mouse(&mut h, at(&view, 130.0 + 23.4, 85.0), None);
    h.app
        .world_mut()
        .resource_mut::<AccumulatedMouseMotion>()
        .delta = Vec2::ZERO;
    assert!(h.sent().is_empty(), "nothing is sent during the drag");
    assert_eq!(
        h.app.world().resource::<StockEdit>().ghost.unwrap().x,
        Mm(73.0)
    );
    mouse(&mut h, at(&view, 130.0 + 23.4, 85.0), Some(false));
    let sent = h.sent();
    let [ClientMessage::SetJob { job }] = sent.as_slice() else {
        panic!("one SetJob expected: {sent:?}")
    };
    assert_eq!(job.stock.unwrap().x, Mm(73.0));
    assert_eq!(
        *h.app.world().resource::<OrbitCamera>(),
        before,
        "the camera did not orbit"
    );
    // A press outside the selection orbits and sends nothing.
    mouse(&mut h, at(&view, 20.0, 20.0), Some(true));
    h.app
        .world_mut()
        .resource_mut::<AccumulatedMouseMotion>()
        .delta = Vec2::new(10.0, 0.0);
    mouse(&mut h, at(&view, 25.0, 20.0), None);
    assert_ne!(h.app.world().resource::<OrbitCamera>().yaw, before.yaw);
    assert!(h.sent().is_empty());
}

// ---- criterion 19: undo ---------------------------------------------------------------------------------------

fn edited(ui: &JobUi, sim: &Sim, f: impl Fn(&mut StockValues)) -> JobValues {
    let mut values = ui.current(sim);
    f(values.stock.as_mut().unwrap());
    values
}

fn set_job(message: &ClientMessage) -> &JobValues {
    let ClientMessage::SetJob { job } = message else {
        panic!("not a SetJob: {message:?}")
    };
    job
}

#[test]
fn c19_undo_and_redo_send_the_earlier_values_in_turn_and_a_new_edit_clears_redo() {
    let h = connected(Source::Recorded, false);
    let sim = h.sim();
    let start = sim.job.values.clone();
    let mut ui = JobUi::default();
    let drag_edit = edited(&ui, sim, |s| s.x = Mm(73.0));
    let first = ui.handle(JobIntent::Commit(drag_edit.clone()), sim);
    let second = ui.handle(JobIntent::Typed(StockField::Length, "120".to_owned()), sim);
    let after_field = set_job(&second[0]).clone();
    assert_eq!(set_job(&first[0]), &drag_edit);
    assert_eq!(after_field.stock.unwrap().length, Mm(120.0));
    assert_eq!(after_field.stock.unwrap().x, Mm(73.0));
    // Ctrl+Z twice: the values after the drag, then the start.
    let undo = ui.handle(JobIntent::Undo, sim);
    assert_eq!(set_job(&undo[0]), &drag_edit);
    let undo = ui.handle(JobIntent::Undo, sim);
    assert_eq!(set_job(&undo[0]), &start);
    assert!(
        ui.handle(JobIntent::Undo, sim).is_empty(),
        "nothing left to undo"
    );
    // Ctrl+Shift+Z (or Ctrl+Y) redoes in turn.
    let redo = ui.handle(JobIntent::Redo, sim);
    assert_eq!(set_job(&redo[0]), &drag_edit);
    let redo = ui.handle(JobIntent::Redo, sim);
    assert_eq!(set_job(&redo[0]), &after_field);
    // A new edit clears the redo steps.
    ui.handle(JobIntent::Undo, sim);
    assert_eq!(ui.history.redo_len(), 1);
    ui.handle(JobIntent::Typed(StockField::Width, "70".to_owned()), sim);
    assert_eq!(ui.history.redo_len(), 0);
}

#[test]
fn c19_the_history_keeps_50_steps_and_loading_a_job_or_a_new_job_clears_it() {
    let h = connected(Source::Recorded, false);
    let sim = h.sim();
    let mut ui = JobUi::default();
    for step in 0..60 {
        let values = edited(&ui, sim, |s| s.x = Mm(f64::from(step)));
        ui.handle(JobIntent::Commit(values), sim);
    }
    assert_eq!(ui.history.undo_len(), HISTORY_MAX);
    ui.handle(JobIntent::Load("my-sign".to_owned()), sim);
    assert_eq!(ui.history.undo_len(), 0);
    let values = edited(&ui, sim, |s| s.x = Mm(99.0));
    ui.handle(JobIntent::Commit(values), sim);
    assert_eq!(ui.history.undo_len(), 1);
    ui.handle(JobIntent::New, sim);
    assert_eq!(ui.history.undo_len(), 0);
}

#[test]
fn c19_an_edit_the_server_refuses_is_taken_back_from_the_history() {
    let mut h = connected(Source::Recorded, false);
    let mut ui = JobUi::default();
    let values = edited(&ui, h.sim(), |s| s.length = Mm(120.0));
    ui.handle(JobIntent::Commit(values), h.sim());
    assert_eq!(ui.history.undo_len(), 1);
    h.feed(ServerMessage::Error {
        code: machsim_core::stream::ErrorCode::Job,
        text: "`length` is 0 mm".to_owned(),
    });
    ui.sync(h.sim());
    assert_eq!(ui.history.undo_len(), 0);
    assert_eq!(h.sim().job_error.as_deref(), Some("`length` is 0 mm"));
}

#[test]
fn c19_ctrl_z_and_ctrl_shift_z_reach_the_outbox_through_the_keys() {
    let mut h = connected(Source::Recorded, false);
    let values = {
        let mut values = h.sim().job.values.clone();
        values.stock.as_mut().unwrap().x = Mm(60.0);
        values
    };
    h.app
        .world_mut()
        .resource_mut::<JobIntents>()
        .0
        .push(JobIntent::Commit(values.clone()));
    h.app.update();
    assert_eq!(
        h.sent(),
        [ClientMessage::SetJob {
            job: values.clone()
        }]
    );
    {
        let mut keys = h.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ControlLeft);
    }
    press_key_keep_ctrl(&mut h, KeyCode::KeyZ);
    let sent = h.sent();
    assert_eq!(
        set_job(&sent[0]),
        &h.sim().job.values,
        "Ctrl+Z goes back to the start"
    );
    press_key_keep_ctrl(&mut h, KeyCode::KeyY);
    assert_eq!(set_job(&h.sent()[0]), &values, "Ctrl+Y redoes");
}

fn press_key_keep_ctrl(h: &mut Harness, key: KeyCode) {
    let mut keys = h.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.clear();
    keys.press(key);
    h.app.update();
    h.app
        .world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
}

// ---- criterion 20: the discard question and saving -------------------------------------------------------------

#[test]
fn c20_a_dirty_job_asks_before_another_job_new_or_reload_and_sends_nothing_until_discard() {
    let h = connected(Source::Recorded, true);
    let sim = h.sim();
    for (intent, pending) in [
        (
            JobIntent::Load("my-sign".to_owned()),
            Pending::Load("my-sign".to_owned()),
        ),
        (JobIntent::New, Pending::New),
        (JobIntent::Reload, Pending::Reload),
    ] {
        let mut ui = JobUi::default();
        assert!(ui.handle(intent.clone(), sim).is_empty());
        assert_eq!(ui.discard, Some(pending));
        // Cancel and Esc keep everything.
        assert!(ui.handle(JobIntent::CancelDiscard, sim).is_empty());
        assert_eq!(ui.discard, None);
        ui.handle(intent, sim);
        let sent = ui.handle(JobIntent::Discard, sim);
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(ui.discard, None);
    }
    let mut ui = JobUi::default();
    ui.handle(JobIntent::Load("my-sign".to_owned()), sim);
    assert_eq!(
        ui.handle(JobIntent::Discard, sim),
        [ClientMessage::Configure {
            machine: None,
            tools: None,
            material: None,
            job: Some("my-sign".to_owned()),
        }]
    );
    // A clean job does not ask.
    let clean = connected(Source::Recorded, false);
    let mut ui = JobUi::default();
    assert_eq!(
        ui.handle(JobIntent::New, clean.sim()),
        [ClientMessage::NewJob]
    );
    assert_eq!(
        ui.handle(JobIntent::Reload, clean.sim()),
        [ClientMessage::Reload]
    );
    assert_eq!(ui.discard, None);
}

#[test]
fn c20_esc_answers_the_question_and_r_asks_it_through_the_whole_app() {
    let mut h = connected(Source::Recorded, true);
    press_key(&mut h, KeyCode::KeyR, false);
    assert!(h.sent().is_empty(), "Reload waits for the answer");
    assert_eq!(
        h.app.world().resource::<JobUi>().discard,
        Some(Pending::Reload)
    );
    press_key(&mut h, KeyCode::Escape, false);
    assert_eq!(h.app.world().resource::<JobUi>().discard, None);
    assert!(h.sent().is_empty());
}

#[test]
fn c20_save_uses_the_current_name_and_save_as_asks_for_one() {
    let h = connected(Source::Recorded, true);
    let mut ui = JobUi::default();
    assert_eq!(
        ui.handle(JobIntent::Save, h.sim()),
        [ClientMessage::SaveJob {
            name: "pine-sign".to_owned()
        }]
    );
    // Save as: the name field opens; an existing name asks before it replaces.
    assert!(ui.handle(JobIntent::SaveAs, h.sim()).is_empty());
    assert!(ui.save_as.is_some());
    assert!(
        ui.handle(JobIntent::SaveNamed("My Sign".to_owned()), h.sim())
            .is_empty()
    );
    assert!(ui.name_error.is_some());
    assert!(
        ui.handle(JobIntent::SaveNamed("my-sign".to_owned()), h.sim())
            .is_empty()
    );
    assert_eq!(ui.replace.as_deref(), Some("my-sign"));
    assert_eq!(
        ui.handle(JobIntent::ConfirmReplace, h.sim()),
        [ClientMessage::SaveJob {
            name: "my-sign".to_owned()
        }]
    );
    assert_eq!((ui.save_as.clone(), ui.replace.clone()), (None, None));
    assert_eq!(
        {
            ui.handle(JobIntent::SaveAs, h.sim());
            ui.handle(JobIntent::SaveNamed("new-one".to_owned()), h.sim())
        },
        [ClientMessage::SaveJob {
            name: "new-one".to_owned()
        }]
    );
    // A job without a name: Save is Save as.
    let mut fresh = Harness::new();
    fresh.event(NetEvent::Connected);
    fresh.feed(hello(Source::Recorded, Some(1), &ALL));
    let mut ui = JobUi::default();
    assert!(ui.handle(JobIntent::Save, fresh.sim()).is_empty());
    assert!(ui.save_as.is_some());
}

#[test]
fn c20_a_saved_job_and_a_refused_save_are_folded_from_the_stream() {
    let mut h = connected(Source::Recorded, true);
    h.feed(ServerMessage::Job {
        job: JobInfo {
            name: Some("my-sign".to_owned()),
            dirty: false,
            ..job_info(false)
        },
        jobs: vec!["my-sign".to_owned(), "pine-sign".to_owned()],
    });
    assert_eq!(job_panel::title(h.sim()), "my-sign");
    h.feed(ServerMessage::Error {
        code: machsim_core::stream::ErrorCode::Save,
        text: "cannot write".to_owned(),
    });
    assert_eq!(h.sim().save_error.as_deref(), Some("cannot write"));
}

// ---- criterion 21: live runs and a server that is gone ----------------------------------------------------------

#[test]
fn c21_a_live_run_disables_the_fields_and_the_handles_with_the_reason() {
    let mut h = connected(Source::Live, false);
    assert_eq!(h.sim().job_editable(), Err(LIVE_JOB_FIXED));
    // Part B (criterion 29) words the reason for a run that runs; a live `Hello` without a state counts as running.
    assert_eq!(
        LIVE_JOB_FIXED,
        "live run running: stop it to change the job"
    );
    let mut ui = JobUi::default();
    let values = edited(&ui, h.sim(), |s| s.x = Mm(60.0));
    assert!(ui.handle(JobIntent::Commit(values), h.sim()).is_empty());
    assert!(
        ui.handle(
            JobIntent::Typed(StockField::Length, "120".to_owned()),
            h.sim()
        )
        .is_empty()
    );
    // The stock cannot be selected.
    let stock = pine_sign();
    let view = set_view(&mut h, &stock);
    let inside = at(&view, 130.0, 85.0);
    mouse(&mut h, inside, Some(true));
    mouse(&mut h, inside, Some(false));
    assert!(!h.app.world().resource::<StockEdit>().selected);
    // Save still works.
    assert_eq!(
        ui.handle(JobIntent::Save, h.sim()),
        [ClientMessage::SaveJob {
            name: "pine-sign".to_owned()
        }]
    );
}

#[test]
fn c21_without_the_server_the_panel_is_read_only_and_marked_disconnected() {
    let mut h = connected(Source::Recorded, false);
    assert_eq!(h.sim().job_editable(), Ok(()));
    h.event(NetEvent::Closed);
    assert_eq!(h.sim().job_editable(), Err("Disconnected"));
    assert_eq!(job_panel::heading(h.sim()), "Job (Disconnected)");
    let mut ui = JobUi::default();
    let values = edited(&ui, h.sim(), |s| s.x = Mm(60.0));
    assert!(ui.handle(JobIntent::Commit(values), h.sim()).is_empty());
    // The last content stays on screen.
    assert!(job_panel::stock_fields(h.sim()).is_some());
    h.app.world_mut().resource_mut::<UiHover>().pointer = false;
    let _ = Ns(0);
}

// ---- the dimension label --------------------------------------------------------------------------------------

#[test]
fn the_dimension_label_names_the_value_being_changed() {
    let mut stock = pine_sign();
    stock.x = Mm(73.0);
    stock.length = Mm(200.0);
    assert_eq!(
        job_panel::dimension_label(DragKind::Move, &stock),
        "X 73  Y 40"
    );
    assert_eq!(
        job_panel::dimension_label(DragKind::Resize(Handle::East), &stock),
        "L 200"
    );
    assert_eq!(
        job_panel::dimension_label(DragKind::Resize(Handle::North), &stock),
        "W 90"
    );
    assert_eq!(
        job_panel::dimension_label(DragKind::Resize(Handle::NorthEast), &stock),
        "L 200  W 90"
    );
}

// ---- the screenshot steps ---------------------------------------------------------------------------------------

#[test]
fn the_screenshot_job_steps_are_named_on_the_command_line() {
    use machsim_app::screenshot::{JobStep, job_step_named};
    assert_eq!(job_step_named("select"), Some(JobStep::Select));
    assert_eq!(
        job_step_named("move:100,50"),
        Some(JobStep::Move(100.0, 50.0))
    );
    assert_eq!(
        job_step_named("resize:200,100"),
        Some(JobStep::Resize(200.0, 100.0))
    );
    assert_eq!(
        job_step_named("ghost:3,60"),
        Some(JobStep::Ghost(3.0, 60.0))
    );
    assert_eq!(
        job_step_named("type:length=0"),
        Some(JobStep::Type(StockField::Length, "0".to_owned()))
    );
    for wrong in [
        "",
        "move",
        "move:1",
        "move:a,b",
        "type:depth=3",
        "type:length",
        "spin:1,2",
    ] {
        assert_eq!(job_step_named(wrong), None, "{wrong}");
    }
}

// ---- review findings (lead, 2026-12-13) -------------------------------------------------------------------------

fn answer(h: &mut Harness, x: f64) {
    let mut job = job_info(true);
    job.values.stock.as_mut().unwrap().x = Mm(x);
    h.feed(ServerMessage::Job {
        job,
        jobs: vec!["pine-sign".to_owned()],
    });
}

#[test]
fn review_the_answer_to_the_first_edit_does_not_end_the_belief_in_the_second() {
    let mut h = connected(Source::Recorded, false);
    let mut ui = JobUi::default();
    ui.sync(h.sim());
    let first = edited(&ui, h.sim(), |s| s.x = Mm(60.0));
    ui.handle(JobIntent::Commit(first), h.sim());
    let second = edited(&ui, h.sim(), |s| s.x = Mm(70.0));
    ui.handle(JobIntent::Commit(second), h.sim());
    // The server answers the first edit; the second is still on its way.
    answer(&mut h, 60.0);
    ui.sync(h.sim());
    assert_eq!(ui.current(h.sim()).stock.unwrap().x, Mm(70.0));
    // A third edit starts from the second, not from the stale answer.
    let sent = ui.handle(
        JobIntent::Typed(StockField::Width, "70".to_owned()),
        h.sim(),
    );
    assert_eq!(set_job(&sent[0]).stock.unwrap().x, Mm(70.0));
    answer(&mut h, 70.0);
    answer(&mut h, 70.0);
    ui.sync(h.sim());
    assert_eq!(ui.current(h.sim()).stock.unwrap().x, Mm(70.0));
    assert_eq!(h.sim().job.values.stock.unwrap().x, Mm(70.0));
}

#[test]
fn review_three_quick_undos_walk_back_through_the_history_once_each() {
    let mut h = connected(Source::Recorded, false);
    let mut ui = JobUi::default();
    ui.sync(h.sim());
    let v0 = h.sim().job.values.clone();
    for x in [60.0, 70.0] {
        let values = edited(&ui, h.sim(), |s| s.x = Mm(x));
        ui.handle(JobIntent::Commit(values), h.sim());
        answer(&mut h, x);
        ui.sync(h.sim());
    }
    let one = ui.handle(JobIntent::Undo, h.sim());
    let two = ui.handle(JobIntent::Undo, h.sim());
    assert_eq!(set_job(&one[0]).stock.unwrap().x, Mm(60.0));
    assert_eq!(set_job(&two[0]).stock.unwrap().x, Mm(50.0));
    answer(&mut h, 60.0);
    ui.sync(h.sim());
    // The third Ctrl+Z comes before the answer to the second: nothing is left to undo, redo holds each step once.
    assert!(ui.handle(JobIntent::Undo, h.sim()).is_empty());
    assert_eq!(ui.history.redo_len(), 2);
    assert_eq!(set_job(&two[0]).stock, v0.stock);
}

#[test]
fn review_leaving_a_field_untouched_or_showing_the_rounded_value_is_no_edit() {
    let mut values = job_info(false).values;
    values.stock.as_mut().unwrap().x = Mm(73.400_001_5);
    assert_eq!(
        commit_text(&values, StockField::X, "73.4"),
        Typed::Unchanged
    );
    assert!(matches!(
        commit_text(&values, StockField::X, "73.5"),
        Typed::Send(_)
    ));
}

#[test]
fn review_a_click_on_the_selected_off_grid_block_moves_nothing() {
    let mut stock = pine_sign();
    stock.x = Mm(73.4);
    stock.length = Mm(160.5);
    let view = top_view(&stock);
    let mut edit = StockEdit::default();
    edit.selected = true;
    // On the body, and on the handle of the east edge.
    let inside = at(&view, 130.0, 85.0);
    assert_eq!(click(&mut edit, &view, &stock, inside), None);
    assert!(edit.ghost.is_none());
    let east = at(
        &view,
        stock.x.0 + stock.length.0,
        stock.y.0 + stock.width.0 / 2.0,
    );
    assert_eq!(click(&mut edit, &view, &stock, east), None);
    // A real drag still works and carries no f32 noise.
    let target = at(&view, 130.0 + 23.4, 85.0);
    let (_, sent) = drag_screen(&mut edit, &view, &stock, (inside, target), true);
    let x = sent.unwrap().x.0;
    assert_eq!(x, (x * 1000.0).round() / 1000.0, "{x}");
}

#[test]
fn review_the_job_choice_does_nothing_in_a_live_run_or_without_the_server() {
    let live = connected(Source::Live, true);
    let mut ui = JobUi::default();
    assert!(
        ui.handle(JobIntent::Load("my-sign".to_owned()), live.sim())
            .is_empty()
    );
    assert!(ui.handle(JobIntent::New, live.sim()).is_empty());
    assert!(ui.discard.is_none());
    let mut gone = connected(Source::Recorded, true);
    gone.event(NetEvent::Closed);
    assert!(ui.handle(JobIntent::New, gone.sim()).is_empty());
    assert!(ui.handle(JobIntent::Reload, gone.sim()).is_empty());
    assert!(ui.discard.is_none());
}
