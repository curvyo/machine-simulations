//! Spec hzak part C in the app (criteria 38 and 39): the hold folded into the state, Continue and its keys, the picker's
//! preset and choices, the start tool as one `SetJob`, and the readout's "program" text.

use machsim_app::controls::{Intent, Intents, messages};
use machsim_app::job_edit::{JobIntent, JobUi};
use machsim_app::net::NetEvent;
use machsim_app::readout;
use machsim_app::tool_pick::{FIXED, Mode, ToolPicker, choices, mode, preset};
use machsim_core::job::{JobInfo, JobValues};
use machsim_core::stream::{
    ClientMessage, Control, HoldReason, LiveState, ServerMessage, Source, ToolInfo, ToolShape,
};
use machsim_core::{Mm, Ns, ToolNumber};

use crate::support::{Harness, hello};

fn tool(number: u32, kind: ToolShape, diameter: f64) -> ToolInfo {
    ToolInfo {
        number: ToolNumber(number),
        kind,
        diameter: Mm(diameter),
        angle: None,
        name: Some(format!("Tool {number}")),
        flutes: None,
        length: None,
        gauge_length: Mm(0.0),
    }
}

fn recorded() -> ServerMessage {
    let mut message = hello(
        Source::Recorded,
        Some(60_000_000_000),
        &[
            Control::Play,
            Control::Pause,
            Control::Speed,
            Control::Seek,
            Control::Continue,
        ],
    );
    if let ServerMessage::Hello { tools, job, .. } = &mut message {
        *tools = vec![
            tool(1, ToolShape::Flat, 6.0),
            tool(2, ToolShape::Flat, 3.0),
            tool(3, ToolShape::Ball, 3.0),
        ];
        *job = JobInfo {
            values: JobValues {
                confirm: true,
                ..JobValues::default()
            },
            ..JobInfo::default()
        };
    }
    message
}

fn hold(reason: HoldReason, to: Option<u32>, suggested: Option<u32>) -> ServerMessage {
    ServerMessage::Hold {
        at_ns: Ns(1),
        reason,
        from: Some(ToolNumber(1)),
        to: to.map(ToolNumber),
        suggested: suggested.map(ToolNumber),
        line: Some(41),
    }
}

#[test]
fn c38_a_hold_is_folded_and_goes_away_at_playing_running_ended_and_reset() {
    for over in [
        ServerMessage::State {
            playing: true,
            speed: machsim_core::stream::SpeedFactor::Max,
            at_ns: Ns(1),
        },
        ServerMessage::Reset { at_ns: Ns(0) },
        ServerMessage::Ended { at_ns: Ns(1) },
        ServerMessage::LiveState {
            at_ns: Ns(1),
            state: LiveState::Running,
        },
    ] {
        let mut h = Harness::new();
        h.feed(recorded());
        h.feed(hold(HoldReason::ToolChange, Some(2), Some(3)));
        let shown = h.sim().hold.unwrap();
        assert_eq!(
            (shown.to, shown.suggested, shown.line),
            (Some(2), Some(3), Some(41))
        );
        h.feed(over);
        assert!(h.sim().hold.is_none());
    }
}

#[test]
fn c38_continue_sends_the_tool_and_space_continues_with_the_suggestion() {
    let mut h = Harness::new();
    h.feed(recorded());
    h.feed(hold(HoldReason::ToolChange, Some(2), Some(3)));
    assert_eq!(
        messages(h.sim(), Intent::Continue(Some(1))),
        [ClientMessage::Continue { tool: Some(1) }]
    );
    assert_eq!(
        messages(h.sim(), Intent::PlayPause),
        [ClientMessage::Continue { tool: None }]
    );
    // Without a hold Continue sends nothing.
    let mut h = Harness::new();
    h.feed(recorded());
    assert!(messages(h.sim(), Intent::Continue(None)).is_empty());
}

#[test]
fn c38_the_picker_is_preset_to_the_suggestion_and_up_down_and_digits_choose() {
    let mut h = Harness::new();
    h.feed(recorded());
    h.feed(hold(HoldReason::ToolChange, Some(2), Some(3)));
    let sim = h.sim();
    let mut picker = ToolPicker::default();
    picker.sync(sim);
    assert_eq!(picker.selected(sim), Some(3));
    picker.step(sim, -1);
    assert_eq!(picker.selected(sim), Some(2));
    picker.step(sim, -1);
    picker.step(sim, -1);
    assert_eq!(
        picker.selected(sim),
        Some(1),
        "stays at the top of the list"
    );
    picker.digit(sim, 3);
    assert_eq!(picker.selected(sim), Some(3));
    // A digit the library lacks changes nothing.
    picker.digit(sim, 8);
    assert_eq!(picker.selected(sim), Some(3));
    // A new hold starts over.
    h.feed(hold(HoldReason::ToolChange, Some(1), Some(1)));
    picker.sync(h.sim());
    assert_eq!(picker.selected(h.sim()), Some(1));
}

#[test]
fn c38_a_program_pause_presets_the_tool_in_the_spindle() {
    let mut h = Harness::new();
    h.feed(recorded());
    h.feed(hold(HoldReason::ProgramPause, None, None));
    assert_eq!(preset(&h.sim().hold.unwrap()), Some(1));
    assert_eq!(mode(h.sim()), Mode::Hold);
}

#[test]
fn c38_a_library_less_run_offers_the_numbers_one_to_nine() {
    let mut h = Harness::new();
    h.feed(hello(Source::Recorded, Some(1), &[Control::Play]));
    let list = choices(h.sim());
    assert_eq!(list.len(), 9);
    assert_eq!(list[0].number, 1);
}

#[test]
fn c39_the_picker_sets_the_start_tool_before_the_start_and_is_fixed_otherwise() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(recorded());
    // A recorded run paused at 0.
    assert_eq!(mode(h.sim()), Mode::Start);
    let mut ui = JobUi::default();
    let out = ui.handle(JobIntent::StartTool(3), h.sim());
    match out.as_slice() {
        [ClientMessage::SetJob { job }] => assert_eq!(job.start_tool, Some(3)),
        other => panic!("{other:?}"),
    }
    // Playing, or past 0: disabled with the tooltip.
    h.feed(ServerMessage::State {
        playing: true,
        speed: machsim_core::stream::SpeedFactor::Factor(1.0),
        at_ns: Ns(5),
    });
    assert_eq!(mode(h.sim()), Mode::Fixed(FIXED));
}

#[test]
fn c39_a_live_run_in_setup_can_choose_and_a_running_one_cannot() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    let mut message = hello(Source::Live, None, &[Control::Start, Control::Stop]);
    if let ServerMessage::Hello { live, .. } = &mut message {
        *live = Some(LiveState::Setup);
    }
    h.feed(message);
    assert_eq!(mode(h.sim()), Mode::Start);
    h.feed(ServerMessage::LiveState {
        at_ns: Ns(0),
        state: LiveState::Running,
    });
    assert!(matches!(mode(h.sim()), Mode::Fixed(_)));
}

#[test]
fn c39_a_live_setup_shows_the_start_tool_and_the_readout_the_mounted_tool() {
    let mut h = Harness::new();
    let mut message = hello(Source::Live, None, &[Control::Start, Control::Stop]);
    if let ServerMessage::Hello { live, job, .. } = &mut message {
        *live = Some(LiveState::Setup);
        job.values.start_tool = Some(2);
    }
    h.feed(message);
    assert_eq!(readout::tool(h.sim()), "T2");
    h.feed(ServerMessage::Tool {
        at_ns: Ns(1),
        tool: ToolNumber(3),
        programmed: Some(ToolNumber(2)),
    });
    assert_eq!(readout::tool(h.sim()), "T3 (program T2)");
    h.feed(ServerMessage::Tool {
        at_ns: Ns(2),
        tool: ToolNumber(1),
        programmed: None,
    });
    assert_eq!(readout::tool(h.sim()), "T1");
}

#[test]
fn c38_the_keys_enter_continues_with_the_pickers_tool_and_the_digits_do_not_change_the_view() {
    use bevy::input::keyboard::KeyCode;
    use bevy::prelude::ButtonInput;
    let mut h = Harness::new();
    h.feed(recorded());
    h.feed(hold(HoldReason::ToolChange, Some(2), Some(3)));
    h.app.update();
    h.sent();
    {
        let mut keys = h.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ArrowUp);
    }
    h.app.update();
    {
        let mut keys = h.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::ArrowUp);
        keys.clear();
        keys.press(KeyCode::Enter);
    }
    h.app.update();
    assert_eq!(h.sent(), [ClientMessage::Continue { tool: Some(2) }]);
    let _ = Intents::default();
}

/// A key press and release over two frames.
fn tap(h: &mut Harness, key: bevy::input::keyboard::KeyCode) {
    use bevy::prelude::ButtonInput;
    h.app
        .world_mut()
        .resource_mut::<ButtonInput<bevy::input::keyboard::KeyCode>>()
        .press(key);
    h.app.update();
    let mut keys = h
        .app
        .world_mut()
        .resource_mut::<ButtonInput<bevy::input::keyboard::KeyCode>>();
    keys.release(key);
    keys.clear();
    h.app.update();
}

#[test]
fn c38_up_and_down_at_a_hold_choose_a_tool_and_do_not_nudge_a_selected_block() {
    use bevy::input::keyboard::KeyCode;
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(recorded());
    h.feed(hold(HoldReason::ToolChange, Some(2), Some(2)));
    h.sent();
    h.app
        .world_mut()
        .resource_mut::<machsim_app::stock_edit::StockEdit>()
        .selected = true;
    tap(&mut h, KeyCode::ArrowDown);
    assert_eq!(h.app.world().resource::<ToolPicker>().chosen, Some(3));
    assert!(
        h.app
            .world()
            .resource::<machsim_app::stock_edit::StockEdit>()
            .ghost
            .is_none(),
        "the block was nudged"
    );
    std::thread::sleep(std::time::Duration::from_millis(350));
    h.app.update();
    assert!(h.sent().is_empty(), "a SetJob went out at the hold");
    tap(&mut h, KeyCode::Enter);
    assert_eq!(h.sent(), [ClientMessage::Continue { tool: Some(3) }]);
}

#[test]
fn c39_c_opens_the_start_tool_list_and_the_keys_choose_set_and_close() {
    use bevy::input::keyboard::KeyCode;
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(recorded());
    h.sent();
    // C shows the Tools tab when the column is hidden, and opens the list.
    h.app
        .world_mut()
        .resource_mut::<machsim_app::left_column::LeftColumn>()
        .open = false;
    tap(&mut h, KeyCode::KeyC);
    let column = *h
        .app
        .world()
        .resource::<machsim_app::left_column::LeftColumn>();
    assert!(column.open && column.tab == machsim_app::left_column::LeftTab::Tools);
    assert!(h.app.world().resource::<ToolPicker>().open);
    // Down moves the row, the digit jumps, Esc closes without a change.
    tap(&mut h, KeyCode::ArrowDown);
    assert_eq!(h.app.world().resource::<ToolPicker>().chosen, Some(1));
    tap(&mut h, KeyCode::Digit3);
    assert_eq!(h.app.world().resource::<ToolPicker>().chosen, Some(3));
    tap(&mut h, KeyCode::Escape);
    assert!(!h.app.world().resource::<ToolPicker>().open);
    assert!(h.sent().is_empty());
    // Enter sets the start tool: one SetJob.
    tap(&mut h, KeyCode::KeyC);
    tap(&mut h, KeyCode::Digit2);
    tap(&mut h, KeyCode::Enter);
    let sent = h.sent();
    match sent.as_slice() {
        [ClientMessage::SetJob { job }] => assert_eq!(job.start_tool, Some(2)),
        other => panic!("{other:?}"),
    }
    assert!(!h.app.world().resource::<ToolPicker>().open);
}

#[test]
fn c38_esc_closes_the_open_mount_list_at_a_hold() {
    use bevy::input::keyboard::KeyCode;
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(recorded());
    h.feed(hold(HoldReason::ToolChange, Some(2), Some(2)));
    tap(&mut h, KeyCode::KeyC);
    assert!(h.app.world().resource::<ToolPicker>().open);
    tap(&mut h, KeyCode::Escape);
    assert!(!h.app.world().resource::<ToolPicker>().open);
}

#[test]
fn c39_another_tab_by_key_closes_the_start_tool_list_and_the_digits_change_the_view_again() {
    use bevy::input::keyboard::KeyCode;
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(recorded());
    h.sent();
    tap(&mut h, KeyCode::KeyC);
    assert!(h.app.world().resource::<ToolPicker>().open);
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::ToggleSetup);
    h.app.update();
    h.app.update();
    assert!(!h.app.world().resource::<ToolPicker>().open);
    tap(&mut h, KeyCode::Digit3);
    assert_eq!(h.app.world().resource::<ToolPicker>().chosen, None);
    tap(&mut h, KeyCode::Enter);
    assert!(h.sent().is_empty(), "an invisible list set a start tool");
}

/// Opens the start-tool list, runs `leave`, and checks the list is closed and Enter sets no start tool.
fn list_closed_by(leave: impl FnOnce(&mut Harness)) {
    use bevy::input::keyboard::KeyCode;
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    // The G-code tab exists only for a run with a program (a run without one: G does nothing, by design).
    let mut hello = recorded();
    if let ServerMessage::Hello { program, .. } = &mut hello {
        *program = Some(machsim_core::stream::ProgramInfo { lines: 3 });
    }
    h.feed(hello);
    h.sent();
    tap(&mut h, KeyCode::KeyC);
    assert!(h.app.world().resource::<ToolPicker>().open);
    leave(&mut h);
    h.app.update();
    assert!(!h.app.world().resource::<ToolPicker>().open);
    tap(&mut h, KeyCode::Digit3);
    tap(&mut h, KeyCode::Enter);
    assert!(h.sent().is_empty(), "an invisible list set a start tool");
}

#[test]
fn c39_the_g_key_closes_the_start_tool_list() {
    list_closed_by(|h| tap(h, bevy::input::keyboard::KeyCode::KeyG));
}

/// A real primary-button click on the G-code tab button, drawn by the panels in a headless egui context.
fn click_the_gcode_tab(h: &mut Harness) {
    use bevy_egui::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};
    use machsim_app::gcode_panel::GcodePanel;
    use machsim_app::left_column::{LeftColumn, LeftTab};
    use machsim_app::model::Trail;
    use machsim_app::stock::StockView;
    use machsim_app::ui::{Panels, layout, theme};

    fn find(shape: &Shape, word: &str, found: &mut Option<Pos2>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| find(s, word, found)),
            Shape::Text(text) if text.galley.text() == word => {
                let rect = text.galley.rect.translate(text.pos.to_vec2());
                // The tab strip is the topmost text of that name.
                if found.is_none_or(|f| rect.center().y < f.y) {
                    *found = Some(rect.center());
                }
            }
            _ => {}
        }
    }

    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut column = *h.app.world().resource::<LeftColumn>();
    column.open = true;
    column.show(LeftTab::Tools);
    let mut picker = h.app.world().resource::<ToolPicker>().clone();
    let (mut gcode, mut job) = (GcodePanel::default(), JobUi::default());
    let (trail, stock) = (Trail::default(), StockView::default());
    let mut time = 0.0;
    let mut events = Vec::new();
    let mut frame = |column: &mut LeftColumn, events: Vec<Event>| {
        time += 0.1;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))),
            time: Some(time),
            events,
            ..RawInput::default()
        };
        let output = ctx.run_ui(input, |ui| {
            layout(
                ui.ctx(),
                Panels {
                    sim: h.sim(),
                    trail: &trail,
                    stock: &stock,
                    column,
                    gcode: &mut gcode,
                    now: 0.0,
                    job: &mut job,
                    picker: &mut picker,
                    tools: &mut machsim_app::tools_edit::ToolsUi::default(),
                    readout: true,
                    strip: &mut machsim_app::ui::strip::StripState::default(),
                },
                &mut |_| {},
                &mut |_| {},
            );
        });
        let mut at = None;
        output
            .shapes
            .iter()
            .for_each(|s| find(&s.shape, LeftTab::Gcode.name(), &mut at));
        output.drop_without_applying_deltas();
        at
    };
    frame(&mut column, Vec::new());
    let at = frame(&mut column, Vec::new()).expect("no G-code tab drawn");
    assert_eq!(column.current(h.sim()), LeftTab::Tools);
    frame(&mut column, vec![Event::PointerMoved(at)]);
    for pressed in [true, false] {
        events.push(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        frame(&mut column, std::mem::take(&mut events));
    }
    frame(&mut column, Vec::new());
    assert_eq!(
        column.current(h.sim()),
        LeftTab::Gcode,
        "the click did not switch the tab"
    );
    *h.app.world_mut().resource_mut::<LeftColumn>() = column;
}

#[test]
fn c39_a_click_on_the_gcode_tab_closes_the_start_tool_list() {
    list_closed_by(click_the_gcode_tab);
}
