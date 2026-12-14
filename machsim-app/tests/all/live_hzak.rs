//! Spec hzak part B in the app (criteria 28 to 30): the live states, Start and Stop, the pads' picking, dragging,
//! snapping and fields, and the work-zero picker. The geometry runs as pure functions; the keys and the mouse also run
//! through the scene app without a window; the picker runs in a headless egui context.

use bevy::math::{Vec2, Vec3};
use bevy_egui::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};
use machsim_app::camera::{OrbitCamera, PITCH_LIMIT};
use machsim_app::controls::{Intent, messages};
use machsim_app::job_edit::{JobIntent, JobUi, PadField, Typed, commit_pad_text};
use machsim_app::model::{LIVE_JOB_FIXED, Sim};
use machsim_app::net::NetEvent;
use machsim_app::pad_edit::PadEdit;
use machsim_app::pad_pick::{
    PadKind, PadShape, drag_pad, follow_stock, hit_pad, pad_of, pads_of, with_pad,
};
use machsim_app::readout;
use machsim_app::stock_edit::PointerInput;
use machsim_app::stock_pick::{Limits, View};
use machsim_app::ui::job;
use machsim_core::job::{Anchor, JobInfo, JobValues, OriginPoint, Point, StockValues};
use machsim_core::probe::{Probes, ToolSetter, TouchPlate};
use machsim_core::stream::{ClientMessage, Control, LiveState, ServerMessage, Source};
use machsim_core::{Mm, Ns};

use crate::support::{Harness, hello};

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

fn probes() -> Probes {
    Probes {
        setter: Some(ToolSetter {
            x: Mm(250.0),
            y: Mm(150.0),
            diameter: Mm(10.0),
            top_z: Mm(-70.0),
        }),
        plate: Some(TouchPlate {
            x: Mm(80.0),
            y: Mm(60.0),
            width: Mm(30.0),
            depth: Mm(30.0),
            thickness: Mm(10.0),
            top_z: Mm(8.0),
        }),
    }
}

fn job_info(anchor: Anchor) -> JobInfo {
    JobInfo {
        name: Some("pine-sign".to_owned()),
        dirty: false,
        values: JobValues {
            machine: Some("probe-router".to_owned()),
            stock: Some(pine_sign()),
            anchor,
            plate: Some(Point {
                x: Mm(80.0),
                y: Mm(60.0),
            }),
            setter: Some(Point {
                x: Mm(250.0),
                y: Mm(150.0),
            }),
            start_tool: Some(1),
            ..JobValues::default()
        },
        cell: Some(Mm(0.15)),
        origin_point: (anchor != Anchor::Machine).then_some(OriginPoint {
            x: Mm(50.0),
            y: Mm(40.0),
            z: Mm(-2.0),
        }),
    }
}

fn live_hello(state: LiveState) -> ServerMessage {
    let mut message = hello(Source::Live, None, &[Control::Start, Control::Stop]);
    if let ServerMessage::Hello {
        job,
        live,
        probes: p,
        ..
    } = &mut message
    {
        *job = job_info(Anchor::FrontLeft);
        *live = Some(state);
        *p = probes();
    }
    message
}

fn connected_live(state: LiveState) -> Harness {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(live_hello(state));
    h
}

fn live_state(state: LiveState) -> ServerMessage {
    ServerMessage::LiveState {
        at_ns: Ns(0),
        state,
    }
}

// ---- criterion 29: Start, Stop, the chip, the disabled job ---------------------------------------------------------

#[test]
fn c29_start_is_offered_in_setup_and_ended_stop_while_running() {
    let mut h = connected_live(LiveState::Setup);
    assert_eq!(readout::start_stop(h.sim()), Some(("Start", true)));
    assert_eq!(
        messages(h.sim(), Intent::Start),
        [ClientMessage::Start],
        "the Start button"
    );
    assert_eq!(
        messages(h.sim(), Intent::PlayPause),
        [ClientMessage::Start],
        "Space starts a run in Setup"
    );
    assert_eq!(messages(h.sim(), Intent::Stop), []);

    h.feed(live_state(LiveState::Running));
    assert_eq!(readout::start_stop(h.sim()), Some(("Stop", true)));
    assert_eq!(messages(h.sim(), Intent::Stop), [ClientMessage::Stop]);
    assert_eq!(messages(h.sim(), Intent::Start), []);
    assert_eq!(
        messages(h.sim(), Intent::PlayPause),
        [],
        "Space does nothing while it runs"
    );

    h.feed(live_state(LiveState::Ended));
    assert_eq!(readout::start_stop(h.sim()), Some(("Start", true)));
    assert_eq!(messages(h.sim(), Intent::PlayPause), [ClientMessage::Start]);
}

#[test]
fn c29_a_recorded_run_has_no_start_and_stop() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(crate::support::recorded_hello());
    assert_eq!(readout::start_stop(h.sim()), None);
    assert_eq!(messages(h.sim(), Intent::Start), []);
}

#[test]
fn c29_the_chip_says_the_state() {
    let mut h = connected_live(LiveState::Setup);
    for (state, text) in [
        (LiveState::Setup, "Live \u{b7} Setup"),
        (LiveState::Running, "Live \u{b7} Running"),
        (LiveState::Held, "Live \u{b7} Held"),
        (LiveState::Ended, "Live \u{b7} Ended"),
    ] {
        h.feed(live_state(state));
        assert!(
            readout::status(h.sim()).starts_with(text),
            "{}",
            readout::status(h.sim())
        );
    }
    assert_eq!(
        readout::status(h.sim()),
        "Live \u{b7} Ended \u{b7} pine-sign"
    );
}

#[test]
fn c29_the_job_is_editable_in_setup_and_ended_and_fixed_while_it_runs() {
    let mut h = connected_live(LiveState::Setup);
    assert_eq!(h.sim().job_editable(), Ok(()));
    h.feed(live_state(LiveState::Running));
    assert_eq!(h.sim().job_editable(), Err(LIVE_JOB_FIXED));
    assert_eq!(
        LIVE_JOB_FIXED,
        "live run running: stop it to change the job"
    );
    h.feed(live_state(LiveState::Held));
    assert_eq!(h.sim().job_editable(), Err(LIVE_JOB_FIXED));
    h.feed(live_state(LiveState::Ended));
    assert_eq!(h.sim().job_editable(), Ok(()));
    // The files can change then too (Reload, the choices).
    assert!(h.sim().configurable());
    h.feed(live_state(LiveState::Running));
    assert!(!h.sim().configurable());
}

#[test]
fn c29_while_running_a_job_edit_sends_nothing_and_in_setup_it_sends_set_job() {
    let mut h = connected_live(LiveState::Running);
    let mut ui = JobUi::default();
    let values = with_pad(&ui.current(h.sim()), PadKind::Plate, (90.0, 60.0));
    assert_eq!(ui.handle(JobIntent::Commit(values.clone()), h.sim()), []);
    h.feed(live_state(LiveState::Setup));
    let sent = ui.handle(JobIntent::Commit(values.clone()), h.sim());
    assert_eq!(sent, [ClientMessage::SetJob { job: values }]);
}

// ---- criterion 28: the pads ------------------------------------------------------------------------------------------

fn top_view() -> View {
    View {
        camera: OrbitCamera {
            target: Vec3::new(130.0, 85.0, 0.0),
            yaw: 0.0,
            pitch: PITCH_LIMIT,
            distance: 500.0,
        },
        origin: Vec2::new(300.0, 0.0),
        size: Vec2::new(700.0, 700.0),
    }
}

fn plate_shape() -> PadShape {
    pad_of(&pads_of(&probes()), PadKind::Plate).unwrap()
}

fn setter_shape() -> PadShape {
    pad_of(&pads_of(&probes()), PadKind::Setter).unwrap()
}

fn on_pad(view: &View, pad: &PadShape, dx: f64, dy: f64) -> Vec2 {
    view.project(Vec3::new(
        (pad.centre.0 + dx) as f32,
        (pad.centre.1 + dy) as f32,
        pad.top_z as f32,
    ))
    .unwrap()
}

fn limits(snap: bool) -> Limits {
    Limits {
        x: TRAVEL.0,
        y: TRAVEL.1,
        threshold: 4.7,
        snap,
    }
}

#[test]
fn c28_the_pads_come_from_hello_and_a_press_hits_the_one_under_the_cursor() {
    let pads = pads_of(&probes());
    assert_eq!(pads.len(), 2);
    assert_eq!(pads[0].kind, PadKind::Plate);
    assert_eq!(pads[0].centre, (80.0, 60.0));
    assert_eq!(pads[0].size, (30.0, 30.0));
    assert_eq!(pads[1].kind, PadKind::Setter);
    assert_eq!(pads[1].size, (10.0, 10.0));
    let view = top_view();
    let plate = plate_shape();
    let setter = setter_shape();
    assert_eq!(
        hit_pad(&view, &pads, on_pad(&view, &plate, 0.0, 0.0)),
        Some(PadKind::Plate)
    );
    assert_eq!(
        hit_pad(&view, &pads, on_pad(&view, &plate, 14.0, -14.0)),
        Some(PadKind::Plate)
    );
    assert_eq!(
        hit_pad(&view, &pads, on_pad(&view, &plate, 16.0, 0.0)),
        None
    );
    assert_eq!(
        hit_pad(&view, &pads, on_pad(&view, &setter, 0.0, 0.0)),
        Some(PadKind::Setter)
    );
    // The setter is round: the corner of its square is not on it.
    assert_eq!(
        hit_pad(&view, &pads, on_pad(&view, &setter, 4.5, 4.5)),
        None
    );
}

#[test]
fn c28_the_plate_is_dragged_on_the_stock_and_stays_wholly_on_it() {
    let stock = pine_sign();
    let plate = plate_shape();
    // 1 mm grid away from every line.
    let (moved, guides) = drag_pad(&plate, (23.4, 2.2), Some(&stock), &limits(true));
    assert_eq!(moved.centre, (103.0, 62.0));
    assert!(guides.is_empty());
    // Far outside: the plate keeps its 30 x 30 mm on the block (X 65..195, Y 55..115 for the centre).
    let (moved, _) = drag_pad(&plate, (500.0, 500.0), Some(&stock), &limits(false));
    assert_eq!(moved.centre, (195.0, 115.0));
    let (moved, _) = drag_pad(&plate, (-500.0, -500.0), Some(&stock), &limits(false));
    assert_eq!(moved.centre, (65.0, 55.0));
}

#[test]
fn c28_the_plate_snaps_to_the_edges_the_corners_and_the_centre_lines_of_the_stock() {
    let stock = pine_sign();
    let plate = plate_shape();
    // Its left edge (centre 80 - 15 = 65 now) 2.5 mm from the block's left edge X 50 -> flush: centre X 65.
    let (moved, guides) = drag_pad(&plate, (-13.0, 0.0), Some(&stock), &limits(true));
    assert_eq!(moved.centre.0, 65.0);
    assert!(guides[0].on_x);
    assert_eq!(guides[0].at, 50.0);
    // The centre line X 130 (the block's middle): centre 80 + 48 = 128 is within 4.7 mm of it.
    let (moved, guides) = drag_pad(&plate, (48.0, 0.0), Some(&stock), &limits(true));
    assert_eq!(moved.centre.0, 130.0);
    assert_eq!((guides[0].on_x, guides[0].at), (true, 130.0));
    // A corner: both axes snap to the block's front left corner.
    let (moved, guides) = drag_pad(&plate, (-14.0, -4.5), Some(&stock), &limits(true));
    assert_eq!(moved.centre, (65.0, 55.0));
    assert_eq!(guides.len(), 2);
    // Alt: no snapping, not even to the millimetre.
    let (moved, guides) = drag_pad(&plate, (-13.0, 0.4), Some(&stock), &limits(false));
    assert_eq!(moved.centre, (67.0, 60.4));
    assert!(guides.is_empty());
}

#[test]
fn c28_the_setter_is_dragged_on_the_table_inside_the_travel() {
    let setter = setter_shape();
    let (moved, _) = drag_pad(&setter, (500.0, 500.0), None, &limits(false));
    assert_eq!(
        moved.centre,
        (295.0, 195.0),
        "the 5 mm radius stays inside 300 x 200"
    );
    let (moved, _) = drag_pad(&setter, (-500.0, -500.0), None, &limits(false));
    assert_eq!(moved.centre, (5.0, 5.0));
    // The right edge snaps to the travel's limit X 300.
    let (moved, guides) = drag_pad(&setter, (42.0, 0.0), None, &limits(true));
    assert_eq!(moved.centre.0, 295.0);
    assert_eq!((guides[0].on_x, guides[0].at), (true, 300.0));
}

fn press(cursor: Vec2, edge: u8) -> PointerInput {
    PointerInput {
        cursor: Some(cursor),
        pressed: edge == 0,
        held: edge <= 1,
        released: edge == 2,
        alt: false,
        over_ui: false,
    }
}

#[test]
fn c28_click_selects_a_pad_drag_moves_it_and_one_edit_is_sent_at_the_release() {
    let view = top_view();
    let pads = pads_of(&probes());
    let stock = pine_sign();
    let plate = plate_shape();
    let mut edit = PadEdit::default();
    let at = on_pad(&view, &plate, 0.0, 0.0);
    // An unselected pad: a press does not grab it, a click selects it, and the pad has the pointer.
    let down = edit.pointer(&view, &pads, Some(&stock), TRAVEL, &press(at, 0));
    assert!(down.claimed && edit.drag.is_none());
    let up = edit.pointer(&view, &pads, Some(&stock), TRAVEL, &press(at, 2));
    assert!(up.claimed && up.moved.is_none());
    assert_eq!(edit.selected, Some(PadKind::Plate));
    // Selected: press, move by +23.4 mm in X, release.
    edit.pointer(&view, &pads, Some(&stock), TRAVEL, &press(at, 0));
    assert!(edit.drag.is_some());
    let to = on_pad(&view, &plate, 23.4, 0.0);
    let held = edit.pointer(&view, &pads, Some(&stock), TRAVEL, &press(to, 1));
    assert!(
        held.claimed && held.moved.is_none(),
        "nothing is sent during the drag"
    );
    assert_eq!(edit.ghost.unwrap().centre, (103.0, 60.0));
    let release = edit.pointer(&view, &pads, Some(&stock), TRAVEL, &press(to, 2));
    assert_eq!(release.moved, Some((PadKind::Plate, (103.0, 60.0))));
    assert!(edit.drag.is_none() && edit.ghost.is_none());
    // A click on empty table clears the selection and the pad does not claim it.
    let empty = view.project(Vec3::new(20.0, 150.0, 8.0)).unwrap();
    let down = edit.pointer(&view, &pads, Some(&stock), TRAVEL, &press(empty, 0));
    assert!(!down.claimed);
    edit.pointer(&view, &pads, Some(&stock), TRAVEL, &press(empty, 2));
    assert_eq!(edit.selected, None);
}

#[test]
fn c28_a_press_that_does_not_move_is_a_click_and_moves_nothing() {
    let view = top_view();
    let pads = pads_of(&probes());
    let plate = plate_shape();
    let mut edit = PadEdit::default();
    edit.selected = Some(PadKind::Plate);
    let at = on_pad(&view, &plate, 0.0, 0.0);
    edit.pointer(&view, &pads, Some(&pine_sign()), TRAVEL, &press(at, 0));
    edit.pointer(
        &view,
        &pads,
        Some(&pine_sign()),
        TRAVEL,
        &press(at + Vec2::new(1.0, 1.0), 1),
    );
    let up = edit.pointer(&view, &pads, Some(&pine_sign()), TRAVEL, &press(at, 2));
    assert_eq!(up.moved, None);
}

#[test]
fn c28_esc_cancels_a_drag_and_then_clears_the_selection() {
    let view = top_view();
    let pads = pads_of(&probes());
    let plate = plate_shape();
    let mut edit = PadEdit::default();
    edit.selected = Some(PadKind::Plate);
    let at = on_pad(&view, &plate, 0.0, 0.0);
    edit.pointer(&view, &pads, Some(&pine_sign()), TRAVEL, &press(at, 0));
    edit.pointer(
        &view,
        &pads,
        Some(&pine_sign()),
        TRAVEL,
        &press(on_pad(&view, &plate, 20.0, 0.0), 1),
    );
    assert!(edit.ghost.is_some());
    edit.escape();
    assert!(edit.drag.is_none() && edit.ghost.is_none() && edit.selected.is_some());
    edit.escape();
    assert_eq!(edit.selected, None);
}

#[test]
fn c28_the_plate_and_setter_fields_set_one_value_like_the_stock_fields() {
    let h = connected_live(LiveState::Setup);
    let mut ui = JobUi::default();
    // Plate X 85: one SetJob with the plate's x and everything else unchanged.
    let sent = ui.handle(
        JobIntent::TypedPad(PadField::PlateX, "85".to_owned()),
        h.sim(),
    );
    let mut expected = h.sim().job.values.clone();
    expected.plate = Some(Point {
        x: Mm(85.0),
        y: Mm(60.0),
    });
    assert_eq!(sent, [ClientMessage::SetJob { job: expected }]);
    // Setter Y; the text may end in mm.
    let mut ui = JobUi::default();
    let sent = ui.handle(
        JobIntent::TypedPad(PadField::SetterY, "140 mm".to_owned()),
        h.sim(),
    );
    let ClientMessage::SetJob { job } = &sent[0] else {
        panic!("{sent:?}")
    };
    assert_eq!(job.setter.unwrap().y, Mm(140.0));
    assert_eq!(job.setter.unwrap().x, Mm(250.0));
    // The text it shows is no edit; a wrong one is marked and sends nothing.
    let mut ui = JobUi::default();
    assert_eq!(
        ui.handle(
            JobIntent::TypedPad(PadField::PlateY, "60".to_owned()),
            h.sim()
        ),
        []
    );
    for wrong in ["abc", "-100001", "100001", ""] {
        let mut ui = JobUi::default();
        assert_eq!(
            ui.handle(
                JobIntent::TypedPad(PadField::PlateY, wrong.to_owned()),
                h.sim()
            ),
            []
        );
        assert_eq!(
            ui.pad_fields[1].error.as_deref(),
            Some("-100000 to 100000 mm"),
            "{wrong}"
        );
    }
    assert!(matches!(
        commit_pad_text(&h.sim().job.values, PadField::SetterX, "300"),
        Typed::Send(_)
    ));
    // Esc restores.
    let mut ui = JobUi::default();
    ui.pad_fields[0].text = Some("1".to_owned());
    ui.handle(JobIntent::RevertPad(PadField::PlateX), h.sim());
    assert_eq!(ui.pad_fields[0].text, None);
}

#[test]
fn c28_moving_the_stock_moves_a_plate_that_lies_on_it_in_the_same_set_job() {
    let h = connected_live(LiveState::Setup);
    let mut ui = JobUi::default();
    let mut values = ui.current(h.sim());
    values.stock.as_mut().unwrap().x = Mm(73.0);
    let sent = ui.handle(JobIntent::Commit(values), h.sim());
    let ClientMessage::SetJob { job } = &sent[0] else {
        panic!("{sent:?}")
    };
    assert_eq!(job.stock.unwrap().x, Mm(73.0));
    assert_eq!(job.plate.unwrap().x, Mm(103.0), "23 mm with the stock");
    assert_eq!(job.plate.unwrap().y, Mm(60.0));
    assert_eq!(
        job.setter,
        h.sim().job.values.setter,
        "the setter stands on the table"
    );
}

#[test]
fn c28_follow_stock_leaves_alone_a_plate_that_does_not_lie_on_it_and_a_resize() {
    let old = job_info(Anchor::FrontLeft).values;
    let size = Some((30.0, 30.0));
    // Resize: no plate movement.
    let mut resized = old.clone();
    resized.stock.as_mut().unwrap().length = Mm(200.0);
    assert_eq!(follow_stock(&old, resized.clone(), size), resized);
    // A plate off the block does not follow.
    let mut away = old.clone();
    away.plate = Some(Point {
        x: Mm(20.0),
        y: Mm(20.0),
    });
    let mut moved = away.clone();
    moved.stock.as_mut().unwrap().x = Mm(60.0);
    assert_eq!(follow_stock(&away, moved.clone(), size), moved);
    // An edit that moves the plate itself keeps the plate it says.
    let mut both = old.clone();
    both.stock.as_mut().unwrap().x = Mm(60.0);
    both.plate = Some(Point {
        x: Mm(99.0),
        y: Mm(60.0),
    });
    assert_eq!(follow_stock(&old, both.clone(), size), both);
}

// ---- criterion 30: the work-zero picker ---------------------------------------------------------------------------------

struct Panel {
    ctx: egui::Context,
    job: JobUi,
    asked: Vec<JobIntent>,
    time: f64,
    events: Vec<Event>,
}

impl Panel {
    fn new() -> Panel {
        Panel {
            ctx: egui::Context::default(),
            job: JobUi::default(),
            asked: Vec::new(),
            time: 0.0,
            events: Vec::new(),
        }
    }

    fn frame(&mut self, sim: &Sim) {
        self.time += 0.1;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 700.0))),
            time: Some(self.time),
            events: std::mem::take(&mut self.events),
            ..RawInput::default()
        };
        let mut asked = Vec::new();
        let job = &mut self.job;
        let output = self.ctx.run_ui(input, |ui| {
            job::show(ui, sim, job, &mut |intent| asked.push(intent));
        });
        output.drop_without_applying_deltas();
        self.asked.extend(asked);
    }

    fn click(&mut self, sim: &Sim, at: Pos2) {
        self.events.push(Event::PointerMoved(at));
        self.frame(sim);
        for pressed in [true, false] {
            self.events.push(Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            self.frame(sim);
        }
        self.frame(sim);
    }
}

/// The anchors a click at each point of a grid over the panel asks for.
fn anchors_found(sim: &Sim) -> Vec<Anchor> {
    let mut found = Vec::new();
    for row in 0..40 {
        // A click on a section header folds it and moves everything below up: every row starts from a fresh panel.
        let mut panel = Panel::new();
        panel.frame(sim);
        panel.frame(sim);
        for column in 0..30 {
            panel.click(
                sim,
                Pos2::new(6.0 + 10.0 * column as f32, 6.0 + 10.0 * row as f32),
            );
            for intent in panel.asked.drain(..) {
                if let JobIntent::Anchor(anchor) = intent
                    && !found.contains(&anchor)
                {
                    found.push(anchor);
                }
            }
        }
    }
    found
}

#[test]
fn c30_the_work_zero_section_has_a_five_point_picker_and_the_machine_choice() {
    let h = connected_live(LiveState::Setup);
    let found = anchors_found(h.sim());
    for anchor in [
        Anchor::BackLeft,
        Anchor::BackRight,
        Anchor::FrontLeft,
        Anchor::FrontRight,
        Anchor::Centre,
    ] {
        // The current point (front-left) is already the anchor: clicking it asks for nothing new but is a point.
        if anchor != Anchor::FrontLeft {
            assert!(found.contains(&anchor), "{anchor:?} not found in {found:?}");
        }
    }
    assert!(found.contains(&Anchor::Machine), "{found:?}");
}

#[test]
fn c30_a_point_of_the_picker_is_one_set_job_with_the_anchor() {
    let h = connected_live(LiveState::Setup);
    let mut ui = JobUi::default();
    let sent = ui.handle(JobIntent::Anchor(Anchor::Centre), h.sim());
    let ClientMessage::SetJob { job } = &sent[0] else {
        panic!("{sent:?}")
    };
    assert_eq!(job.anchor, Anchor::Centre);
    assert_eq!(job.stock, h.sim().job.values.stock);
    // The anchor already in force sends nothing.
    let mut ui = JobUi::default();
    assert_eq!(ui.handle(JobIntent::Anchor(Anchor::FrontLeft), h.sim()), []);
}
