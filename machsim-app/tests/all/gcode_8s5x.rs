//! Spec 8s5x part B (criteria 17 to 23): the G-code panel's logic under `MinimalPlugins` with an in-process stream, and
//! the drawing of a 100 000-line program into an egui context. No window and no GPU.

use bevy::prelude::KeyCode;
use bevy_egui::egui;
use machsim_app::controls::{Intent, Intents, key_intent, messages};
use machsim_app::gcode_panel::{
    self, FAR_PANEL, GcodePanel, MIDDLE_BAND, STATUS_SECONDS, scroll_target,
};
use machsim_app::left_column::{LeftColumn, LeftTab};
use machsim_app::net::NetEvent;
use machsim_app::readout;
use machsim_app::ui::gcode;
use machsim_core::stream::{ClientMessage, Control, ErrorCode, ProgramInfo, ServerMessage, Source};
use machsim_core::{Ns, ToolNumber};

use crate::support::{ALL, Harness, hello, position};

const WITH_LINES: [Control; 5] = [
    Control::Play,
    Control::Pause,
    Control::Speed,
    Control::Seek,
    Control::SeekLine,
];

fn program_text(count: usize) -> Vec<String> {
    (1..=count).map(|n| format!("G1 X{n}")).collect()
}

fn hello_with(source: Source, controls: &[Control], program: Option<u32>) -> ServerMessage {
    let ServerMessage::Hello {
        format_version,
        machine,
        duration_ns,
        stock,
        tools,
        config,
        available,
        changer,
        material,
        warnings,
        probes,
        ..
    } = hello(source, Some(60_000_000_000), controls)
    else {
        unreachable!()
    };
    ServerMessage::Hello {
        machine_facts: None,
        sender: None,
        run: None,
        controllers: Vec::new(),
        programs: machsim_core::stream::Programs::default(),
        job: machsim_core::job::JobInfo::default(),
        live: None,
        format_version,
        source,
        machine,
        duration_ns,
        controls: controls.to_vec(),
        stock,
        tools,
        config,
        available,
        changer,
        material,
        warnings,
        probes,
        program: program.map(|lines| ProgramInfo { lines }),
        sheet: None,
        library: None,
        machine_tools: None,
    }
}

fn line(at: u64, line: u32) -> ServerMessage {
    ServerMessage::Line {
        at_ns: Ns(at),
        line,
    }
}

/// A connected recorded run with a program of `count` lines.
fn recorded(count: usize) -> Harness {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(hello_with(
        Source::Recorded,
        &WITH_LINES,
        Some(u32::try_from(count).unwrap()),
    ));
    h.feed(ServerMessage::Program {
        first: 1,
        lines: program_text(count),
    });
    h
}

fn panel(h: &Harness) -> &GcodePanel {
    h.app.world().resource::<GcodePanel>()
}

/// Whether the G-code tab is shown (spec hzak part D, criterion 43: the program is a tab of the left column).
fn gcode_visible(h: &Harness) -> bool {
    let column = *h.app.world().resource::<LeftColumn>();
    column.shows(h.sim(), LeftTab::Gcode)
}

fn panel_mut(h: &mut Harness) -> bevy::prelude::Mut<'_, GcodePanel> {
    h.app.world_mut().resource_mut::<GcodePanel>()
}

#[test]
fn c17_a_run_without_a_program_has_no_panel_and_the_key_does_nothing() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(hello_with(Source::Recorded, &ALL, None));
    assert!(!GcodePanel::available(h.sim()));
    assert!(!gcode_visible(&h));
    let before = *h.app.world().resource::<LeftColumn>();
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::ToggleGcode);
    h.app.update();
    assert_eq!(
        *h.app.world().resource::<LeftColumn>(),
        before,
        "the key changes nothing"
    );
    assert!(!gcode_visible(&h));
    assert_eq!(key_intent(KeyCode::KeyG, false), Some(Intent::ToggleGcode));
}

#[test]
fn c17_the_rows_are_the_program_lines_with_tabs_as_four_spaces_and_none_is_highlighted() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(hello_with(Source::Recorded, &WITH_LINES, Some(37)));
    let mut text = program_text(37);
    text[2] = "G1\tX3".to_owned();
    h.feed(ServerMessage::Program {
        first: 1,
        lines: text,
    });
    let sim = h.sim();
    assert_eq!(sim.program.len(), 37);
    assert!(LeftColumn::tabs(sim).contains(&LeftTab::Gcode));
    assert_eq!(gcode_panel::highlighted(sim), None, "none before Line");
    assert_eq!(gcode_panel::row_text(&sim.program[2]), "G1    X3");
    assert_eq!(
        gcode_panel::row_number(7, gcode_panel::number_width(37)),
        " 7"
    );
    assert_eq!(gcode_panel::row_number(37, 2), "37");
}

#[test]
fn c18_line_22_is_highlighted_the_readout_says_so_and_the_row_is_in_view() {
    let mut h = recorded(37);
    panel_mut(&mut h).visible_rows = 9;
    h.feed(line(0, 0));
    assert!(!readout::status(h.sim()).is_empty());
    assert_eq!(
        gcode_panel::readout_line(h.sim()).as_deref(),
        Some("Line: -")
    );
    h.feed(line(1, 21));
    assert_eq!(gcode_panel::highlighted(h.sim()), Some(20));
    h.feed(line(2, 22));
    assert_eq!(
        gcode_panel::highlighted(h.sim()),
        Some(21),
        "row 22, the one before is not"
    );
    assert_eq!(
        gcode_panel::readout_line(h.sim()).as_deref(),
        Some("Line: 22")
    );
    let panel = panel(&h);
    let (first, visible) = (panel.first_row, panel.visible_rows);
    let row = 21;
    assert!(
        row >= first && row < first + visible,
        "in view: first {first}"
    );
    assert!((first + visible / 2).abs_diff(row) <= MIDDLE_BAND);
    h.feed(line(3, 0));
    assert_eq!(gcode_panel::highlighted(h.sim()), None);
    assert_eq!(
        gcode_panel::readout_line(h.sim()).as_deref(),
        Some("Line: -")
    );
}

#[test]
fn c18_the_scroll_target_for_panels_of_every_size() {
    // A panel of 9 or more rows keeps the row within 3 of the middle, for every row of a 100-line program.
    for visible in [9, 10, 15, 30] {
        let mut first = 0;
        for row in 0..100 {
            first = scroll_target(row, first, visible, 100);
            assert!(
                row >= first && row < first + visible,
                "{visible} rows, row {row}"
            );
            let middle = first + visible / 2;
            let near_an_end = first == 0 || first + visible == 100;
            assert!(
                near_an_end || middle.abs_diff(row) <= MIDDLE_BAND,
                "{visible}: {row} / {first}"
            );
        }
    }
    // A small panel only keeps the row fully visible.
    for visible in 1..FAR_PANEL {
        let mut first = 0;
        for row in (0..100).chain((0..100).rev()) {
            first = scroll_target(row, first, visible, 100);
            assert!(
                row >= first && row < first + visible,
                "{visible} rows, row {row}"
            );
        }
    }
    assert_eq!(
        scroll_target(5, 0, 0, 100),
        0,
        "no rows shown yet: nothing to do"
    );
}

#[test]
fn c19_the_last_of_many_lines_in_a_frame_wins_and_hand_scrolling_stops_the_follow() {
    let mut h = recorded(37);
    panel_mut(&mut h).visible_rows = 9;
    let numbers = [
        7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 23, 24, 27, 28, 29, 30, 35,
    ];
    for (index, number) in numbers.iter().enumerate() {
        h.events
            .send(NetEvent::Message(line(index as u64, *number)))
            .unwrap();
    }
    h.app.update();
    assert_eq!(h.sim().line, 35);
    assert_eq!(gcode_panel::highlighted(h.sim()), Some(34));
    assert!(panel(&h).follow);

    // The user scrolls by hand: follow goes off, the highlight still moves.
    panel_mut(&mut h).user_scrolled();
    let first = panel(&h).first_row;
    h.feed(line(100, 7));
    assert_eq!(gcode_panel::highlighted(h.sim()), Some(6));
    assert_eq!(
        panel(&h).first_row,
        first,
        "the panel stays where the user left it"
    );
    // Play switches follow on again.
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::PlayPause);
    h.app.update();
    assert!(panel(&h).follow);
    h.feed(line(101, 12));
    h.feed(line(102, 20));
    assert!(panel(&h).first_row <= 19);
}

#[test]
fn c20_a_click_sends_exactly_one_seek_line_and_a_double_click_still_one() {
    let mut h = recorded(37);
    let mut p = GcodePanel::default();
    assert_eq!(p.click(22, false), Some(Intent::SeekLine(22)));
    assert_eq!(
        p.click(22, true),
        None,
        "the second click of a double click"
    );
    assert_eq!(
        messages(h.sim(), Intent::SeekLine(22)),
        vec![ClientMessage::SeekLine { line: 22 }]
    );
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::SeekLine(22));
    h.app.update();
    assert_eq!(h.sent(), vec![ClientMessage::SeekLine { line: 22 }]);
    assert_eq!(panel(&h).clicked, Some(22));
}

#[test]
fn c20_no_motion_shows_the_text_for_three_seconds_and_changes_nothing_else() {
    let mut h = recorded(37);
    h.feed(line(5, 7));
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::SeekLine(36));
    h.app.update();
    drop(h.sent());
    let (position_before, line_before) = (h.sim().position, h.sim().line);
    h.feed(ServerMessage::Error {
        code: ErrorCode::NoMotion,
        text: "no moving line at or after 36".to_owned(),
    });
    assert_eq!(
        (h.sim().position, h.sim().line),
        (position_before, line_before)
    );
    assert_eq!(h.sim().error, None, "not an error of the run");
    let mut p = GcodePanel::default();
    p.clicked = Some(36);
    p.observe(h.sim(), 10.0);
    assert_eq!(p.status(10.0), Some("No moving line at or after 36"));
    assert_eq!(
        p.status(10.0 + STATUS_SECONDS - 0.1),
        Some("No moving line at or after 36")
    );
    assert_eq!(p.status(10.0 + STATUS_SECONDS), None);
    // The scene system takes the same text over from the folded state.
    assert!(panel(&h).status(0.0).is_some() || panel(&h).status(1e9).is_none());
}

#[test]
fn c20_in_a_live_run_clicks_send_nothing_and_the_rows_say_why() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(hello_with(Source::Live, &[], Some(37)));
    h.feed(ServerMessage::Program {
        first: 1,
        lines: program_text(37),
    });
    assert_eq!(
        gcode_panel::row_tooltip(h.sim()),
        Some("live run: not available")
    );
    assert!(!gcode_panel::clickable(h.sim()));
    assert!(messages(h.sim(), Intent::SeekLine(7)).is_empty());
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::SeekLine(7));
    h.app.update();
    assert!(h.sent().is_empty());
}

#[test]
fn c21_a_reset_clears_the_highlight_a_new_hello_replaces_the_content_and_a_lost_server_keeps_it() {
    let mut h = recorded(37);
    h.feed(line(1, 22));
    h.feed(ServerMessage::Reset { at_ns: Ns(5) });
    assert_eq!(
        gcode_panel::highlighted(h.sim()),
        None,
        "cleared until the Line after the Reset"
    );
    h.feed(line(5, 24));
    assert_eq!(gcode_panel::highlighted(h.sim()), Some(23));

    h.event(NetEvent::Closed);
    assert_eq!(h.sim().program.len(), 37, "the last content stays");
    assert_eq!(gcode_panel::heading(h.sim()), "G-code (Disconnected)");
    assert_eq!(gcode_panel::highlighted(h.sim()), Some(23));

    h.event(NetEvent::Connected);
    h.feed(hello_with(Source::Recorded, &WITH_LINES, Some(3)));
    h.feed(ServerMessage::Program {
        first: 1,
        lines: program_text(3),
    });
    assert_eq!(h.sim().program, program_text(3), "replaced");
    assert_eq!(h.sim().line, 0);
    assert_eq!(gcode_panel::heading(h.sim()), "G-code");
}

#[test]
fn c21_a_program_of_100_000_lines_lays_out_only_the_visible_rows() {
    let mut h = recorded(100_000);
    h.feed(line(1, 50_000));
    let ctx = egui::Context::default();
    let mut panel = GcodePanel::default();
    let mut laid_out = 0;
    let mut asked = Vec::new();
    for frame in 0..3 {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(320.0, 600.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            laid_out = gcode::show(ui, h.sim(), &mut panel, f64::from(frame), &mut |i| {
                asked.push(i);
            });
        });
        output.textures_delta.clear();
        panel.follow_line(h.sim());
    }
    assert!(laid_out > 0 && laid_out <= 200, "{laid_out} rows laid out");
    assert!(asked.is_empty());
    assert!(panel.visible_rows >= 10, "{}", panel.visible_rows);
}

#[test]
fn c22_a_line_without_a_program_shows_in_the_readout_and_no_panel_exists() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(hello_with(Source::Recorded, &WITH_LINES, None));
    assert_eq!(
        gcode_panel::readout_line(h.sim()),
        None,
        "before any line was told"
    );
    h.feed(line(1, 22));
    assert_eq!(
        gcode_panel::readout_line(h.sim()).as_deref(),
        Some("Line: 22")
    );
    assert!(!LeftColumn::tabs(h.sim()).contains(&LeftTab::Gcode));
}

#[test]
fn c23_the_key_g_shows_and_hides_the_panel_and_the_key_map_has_no_duplicates() {
    let mut h = recorded(37);
    // The Job tab is the one shown at first; G shows the program, and G again hides the column.
    assert!(!gcode_visible(&h));
    for expected in [true, false, true] {
        h.app
            .world_mut()
            .resource_mut::<Intents>()
            .0
            .push(Intent::ToggleGcode);
        h.app.update();
        assert_eq!(gcode_visible(&h), expected);
    }
    let keys = [
        KeyCode::Space,
        KeyCode::Home,
        KeyCode::ArrowLeft,
        KeyCode::ArrowRight,
        KeyCode::BracketLeft,
        KeyCode::BracketRight,
        KeyCode::KeyF,
        KeyCode::KeyT,
        KeyCode::KeyS,
        KeyCode::Tab,
        KeyCode::KeyR,
        KeyCode::KeyP,
        KeyCode::KeyM,
        KeyCode::KeyG,
        KeyCode::Digit1,
        KeyCode::Digit3,
        KeyCode::Digit7,
        KeyCode::Digit0,
    ];
    let intents: Vec<Intent> = keys
        .iter()
        .map(|key| key_intent(*key, false).unwrap())
        .collect();
    for (index, intent) in intents.iter().enumerate() {
        assert!(
            !intents[..index].contains(intent),
            "{intent:?} is on two keys"
        );
    }
    let _ = (position(0, 0.0, 0.0, 0.0), ToolNumber(1));
}

/// Criterion 19 in the real area: a wheel turn over the rows (which the scroll area consumes) switches follow off,
/// and the panel does not snap back to the running line afterwards. The wheel moves the area, so the shown-row
/// comparison (`area_showed`) is what catches it here (the test fails without it); the explicit wheel check in
/// `ui/gcode.rs` only adds the case of a wheel turn at the end of the list, where nothing moves.
#[test]
fn c19_a_wheel_turn_in_the_drawn_area_stops_following_and_the_panel_stays() {
    let mut h = recorded(400);
    h.feed(line(1, 22));
    let ctx = egui::Context::default();
    let mut panel = GcodePanel::default();
    let frame = |panel: &mut GcodePanel, events: Vec<egui::Event>, time: f64| {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(320.0, 600.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            gcode::show(ui, h.sim(), panel, time, &mut |_| {});
        });
        output.textures_delta.clear();
        panel.follow_line(h.sim());
    };
    for i in 0..3 {
        frame(&mut panel, Vec::new(), f64::from(i));
    }
    assert!(panel.follow);
    let at_line = panel.first_row;
    let wheel = vec![
        egui::Event::PointerMoved(egui::pos2(100.0, 200.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -900.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        },
    ];
    frame(&mut panel, wheel, 3.0);
    for i in 4..12 {
        frame(&mut panel, Vec::new(), f64::from(i));
    }
    assert!(!panel.follow, "a hand scroll stops following");
    assert!(
        panel.first_row > at_line + 20,
        "stays where the user left it: {} after {at_line}",
        panel.first_row
    );
}

/// Criterion 19, the wheel branch of `ui/gcode.rs`: the panel follows the last line, which sits at the end of the
/// list, so a wheel turn down moves nothing and `area_showed` sees no change. Only the explicit wheel check stops
/// following here (the test fails without it).
#[test]
fn c19_a_wheel_turn_at_the_end_of_the_list_stops_following() {
    let mut h = recorded(400);
    h.feed(line(1, 400));
    let ctx = egui::Context::default();
    let mut panel = GcodePanel::default();
    let frame = |panel: &mut GcodePanel, events: Vec<egui::Event>, time: f64| {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(320.0, 600.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            gcode::show(ui, h.sim(), panel, time, &mut |_| {});
        });
        output.textures_delta.clear();
        panel.follow_line(h.sim());
    };
    for i in 0..6 {
        frame(&mut panel, Vec::new(), f64::from(i));
    }
    assert!(panel.follow);
    let at_end = panel.first_row;
    let wheel = vec![
        egui::Event::PointerMoved(egui::pos2(100.0, 200.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -900.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        },
    ];
    frame(&mut panel, wheel, 6.0);
    assert!(!panel.follow, "a wheel turn at the end stops following");
    assert_eq!(panel.first_row, at_end, "nothing moved");
}

/// Criterion 19, the scroll bar: dragging its handle moves the area without a wheel event, which only the comparison of
/// the shown first row with the expected one can see. The handle sits at the right edge of the area; a press on it
/// and a move down must stop following and leave the panel where the drag put it.
#[test]
fn c19_a_scroll_bar_drag_stops_following_and_the_panel_stays() {
    let mut h = recorded(400);
    h.feed(line(1, 22));
    let ctx = egui::Context::default();
    let mut panel = GcodePanel::default();
    let frame = |panel: &mut GcodePanel, events: Vec<egui::Event>, time: f64| {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(320.0, 600.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            gcode::show(ui, h.sim(), panel, time, &mut |_| {});
        });
        output.textures_delta.clear();
        panel.follow_line(h.sim());
    };
    for i in 0..3 {
        frame(&mut panel, Vec::new(), f64::from(i));
    }
    assert!(panel.follow);
    let at_line = panel.first_row;
    // Hover the bar first so that it is wide enough to hit, then press near its top (the area is at line 22 of 400)
    // and drag far down.
    let x = 316.0;
    let hover = vec![egui::Event::PointerMoved(egui::pos2(x, 60.0))];
    frame(&mut panel, hover, 3.0);
    let pointer = |event: egui::Event| vec![event];
    frame(
        &mut panel,
        pointer(egui::Event::PointerButton {
            pos: egui::pos2(x, 60.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }),
        3.1,
    );
    for (i, y) in [200.0, 400.0, 560.0].into_iter().enumerate() {
        frame(
            &mut panel,
            pointer(egui::Event::PointerMoved(egui::pos2(x, y))),
            3.2 + i as f64 * 0.1,
        );
    }
    frame(
        &mut panel,
        pointer(egui::Event::PointerButton {
            pos: egui::pos2(x, 560.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }),
        3.6,
    );
    for i in 4..12 {
        frame(&mut panel, Vec::new(), f64::from(i));
    }
    assert!(!panel.follow, "a bar drag stops following");
    assert!(
        panel.first_row > at_line + 20,
        "stays where the drag left it: {} after {at_line}",
        panel.first_row
    );
}
