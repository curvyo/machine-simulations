//! Spec hzak part A, criteria 12, 13, 20 and 21 at the egui layer: `ui::job::show` runs in a headless egui context
//! with scripted pointer and key events. The widgets' places are not part of the interface, so a test that needs one
//! looks for it (it scans the panel's column); every such test has a positive control that finds the widget in the
//! state where it works.

use bevy_egui::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};
use machsim_app::job_edit::{JobIntent, JobUi};
use machsim_app::model::Sim;
use machsim_app::ui::job;
use machsim_core::job::StockField;
use machsim_core::stream::Source;

use crate::job_hzak::connected;

/// One egui context with its own clock, the panel's state and the intents it asked for.
struct Panel {
    ctx: egui::Context,
    job: JobUi,
    asked: Vec<JobIntent>,
    time: f64,
    events: Vec<Event>,
    cursor: egui::CursorIcon,
}

impl Panel {
    fn new() -> Panel {
        Panel {
            ctx: egui::Context::default(),
            job: JobUi::default(),
            asked: Vec::new(),
            time: 0.0,
            events: Vec::new(),
            cursor: egui::CursorIcon::Default,
        }
    }

    /// One frame with the events queued so far.
    fn frame(&mut self, sim: &Sim) {
        self.frame_with(sim, Modifiers::NONE);
    }

    fn frame_with(&mut self, sim: &Sim, modifiers: Modifiers) {
        self.time += 0.1;
        self.events.insert(0, Event::ModifiersChanged(modifiers));
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 600.0))),
            time: Some(self.time),
            events: std::mem::take(&mut self.events),
            ..RawInput::default()
        };
        let mut asked = Vec::new();
        let job = &mut self.job;
        let output = self.ctx.run_ui(input, |ui| {
            job::show(ui, sim, job, &mut |intent| asked.push(intent));
        });
        self.cursor = output.platform_output.cursor_icon;
        output.drop_without_applying_deltas();
        self.asked.extend(asked);
    }

    fn settle(&mut self, sim: &Sim) {
        for _ in 0..3 {
            self.frame(sim);
        }
    }

    fn pointer(&mut self, at: Pos2) {
        self.events.push(Event::PointerMoved(at));
    }

    fn button(&mut self, at: Pos2, pressed: bool) {
        self.events.push(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }

    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.events.push(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        }
    }

    fn focused(&self) -> Option<egui::Id> {
        self.ctx.memory(|memory| memory.focused())
    }

    fn click(&mut self, sim: &Sim, at: Pos2) {
        self.pointer(at);
        self.frame(sim);
        self.button(at, true);
        self.frame(sim);
        self.button(at, false);
        self.frame(sim);
    }
}

fn field_id(field: StockField) -> egui::Id {
    egui::Id::new(("job-field", field.key()))
}

/// Points of a grid over the panel, left column first.
fn grid() -> Vec<Pos2> {
    (0..22)
        .flat_map(|row| {
            [12.0, 70.0, 160.0]
                .into_iter()
                .map(move |x| Pos2::new(x, 8.0 + 10.0 * row as f32))
        })
        .collect()
}

#[test]
fn c13_leaving_a_typed_field_sends_it_and_leaving_it_untouched_sends_nothing() {
    let h = connected(Source::Recorded, false);
    let mut panel = Panel::new();
    panel.settle(h.sim());
    // Untouched: focus in and out.
    panel
        .ctx
        .memory_mut(|memory| memory.request_focus(field_id(StockField::X)));
    panel.settle(h.sim());
    assert_eq!(panel.focused(), Some(field_id(StockField::X)));
    panel
        .ctx
        .memory_mut(|memory| memory.surrender_focus(field_id(StockField::X)));
    panel.settle(h.sim());
    assert_eq!(panel.asked, [], "an untouched field sent something");
    // Typed text, then Enter.
    panel
        .ctx
        .memory_mut(|memory| memory.request_focus(field_id(StockField::X)));
    panel.settle(h.sim());
    panel.events.push(Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    });
    panel.events.push(Event::Text("75".to_owned()));
    panel.frame(h.sim());
    panel.key(Key::Enter);
    panel.frame(h.sim());
    assert_eq!(
        panel.asked,
        [JobIntent::Typed(StockField::X, "75".to_owned())]
    );
}

#[test]
fn c13_esc_in_a_field_asks_for_the_value_back_and_a_wrong_text_with_enter_keeps_the_focus() {
    let h = connected(Source::Recorded, false);
    let mut panel = Panel::new();
    panel.settle(h.sim());
    panel
        .ctx
        .memory_mut(|memory| memory.request_focus(field_id(StockField::Width)));
    panel.settle(h.sim());
    panel.events.push(Event::Text("x".to_owned()));
    panel.frame(h.sim());
    panel.key(Key::Escape);
    panel.frame(h.sim());
    assert_eq!(panel.asked, [JobIntent::Revert(StockField::Width)]);

    // A wrong text and Enter: the intent goes out (the state marks the field) and the field keeps the focus.
    panel.asked.clear();
    panel
        .ctx
        .memory_mut(|memory| memory.request_focus(field_id(StockField::Width)));
    panel.settle(h.sim());
    panel.job.fields[3].text = Some("abc".to_owned());
    panel.key(Key::Enter);
    panel.frame(h.sim());
    panel.settle(h.sim());
    assert!(
        matches!(&panel.asked[..], [JobIntent::Typed(StockField::Width, text)] if text == "abc"),
        "{:?}",
        panel.asked
    );
    assert_eq!(panel.focused(), Some(field_id(StockField::Width)));
}

#[test]
fn c20_the_save_as_field_takes_the_focus_once_and_does_not_take_it_back() {
    let h = connected(Source::Recorded, true);
    let mut panel = Panel::new();
    panel.job.save_as = Some(String::new());
    panel.job.name_focus = true;
    panel.settle(h.sim());
    let name = panel.focused().expect("the name field has no focus");
    assert!(!panel.job.name_focus, "the focus request was not spent");
    // The person goes to another field: it keeps the focus.
    panel
        .ctx
        .memory_mut(|memory| memory.request_focus(field_id(StockField::Y)));
    panel.settle(h.sim());
    assert_eq!(panel.focused(), Some(field_id(StockField::Y)));
    // And leaving every field leaves none focused; the name field does not grab it back.
    panel
        .ctx
        .memory_mut(|memory| memory.surrender_focus(field_id(StockField::Y)));
    panel.settle(h.sim());
    assert_ne!(
        panel.focused(),
        Some(name),
        "the name field took the focus back"
    );
    assert_eq!(panel.focused(), None);
}

#[test]
fn c20_enter_in_the_name_field_saves_and_esc_cancels() {
    let h = connected(Source::Recorded, true);
    let mut panel = Panel::new();
    panel.job.save_as = Some("new-one".to_owned());
    panel.job.name_focus = true;
    panel.settle(h.sim());
    panel.key(Key::Enter);
    panel.frame(h.sim());
    assert_eq!(panel.asked, [JobIntent::SaveNamed("new-one".to_owned())]);

    let mut panel = Panel::new();
    panel.job.save_as = Some("new-one".to_owned());
    panel.job.name_focus = true;
    panel.settle(h.sim());
    panel.key(Key::Escape);
    panel.frame(h.sim());
    assert_eq!(panel.asked, [JobIntent::CancelSave]);
}

/// Presses at `from`, moves by `dx` in steps of 4 px and releases; returns what the panel asked for.
fn drag_sideways(
    h: &Sim,
    from: Pos2,
    dx: f32,
    modifiers: Modifiers,
) -> (Vec<JobIntent>, egui::CursorIcon) {
    let mut panel = Panel::new();
    panel.settle(h);
    panel.pointer(from);
    panel.frame(h);
    let cursor = panel.cursor;
    panel.button(from, true);
    panel.frame_with(h, modifiers);
    let steps = (dx.abs() / 4.0).round() as i32;
    let mut at = from;
    for _ in 0..steps {
        at.x += 4.0 * dx.signum();
        panel.pointer(at);
        panel.frame_with(h, modifiers);
    }
    panel.button(at, false);
    panel.frame_with(h, modifiers);
    panel.frame(h);
    (panel.asked, cursor)
}

#[test]
fn c13_dragging_a_field_name_sideways_changes_the_value_1mm_per_4px_shift_10mm_alt_tenth() {
    let h = connected(Source::Recorded, false);
    let sim = h.sim();
    // Positive control: some point of the panel is the name of X (value 50); the others are not.
    let found: Vec<(Pos2, Vec<JobIntent>, egui::CursorIcon)> = grid()
        .into_iter()
        .filter_map(|at| {
            let (asked, cursor) = drag_sideways(sim, at, 40.0, Modifiers::NONE);
            (!asked.is_empty()).then_some((at, asked, cursor))
        })
        .collect();
    assert!(!found.is_empty(), "no field name could be dragged");
    let (at, asked, cursor) = found
        .iter()
        .find(|(_, asked, _)| matches!(asked[..], [JobIntent::Typed(StockField::X, _)]))
        .unwrap_or_else(|| panic!("no drag changed X: {found:?}"));
    assert_eq!(*cursor, egui::CursorIcon::ResizeHorizontal, "{at:?}");
    let JobIntent::Typed(_, text) = &asked[0] else {
        unreachable!()
    };
    let moved = text.parse::<f64>().unwrap() - 50.0;
    // The press itself starts the drag after egui's small threshold; 40 px is 10 mm minus what the threshold takes.
    assert!((6.0..=10.0).contains(&moved), "plain drag moved {moved}");
    let (shift, _) = drag_sideways(sim, *at, 40.0, Modifiers::SHIFT);
    let JobIntent::Typed(_, text) = &shift[0] else {
        panic!("{shift:?}")
    };
    let shifted = text.parse::<f64>().unwrap() - 50.0;
    assert!(
        (60.0..=100.0).contains(&shifted),
        "shift drag moved {shifted}"
    );
    let (alt, _) = drag_sideways(sim, *at, 40.0, Modifiers::ALT);
    let JobIntent::Typed(_, text) = &alt[0] else {
        panic!("{alt:?}")
    };
    let fine = text.parse::<f64>().unwrap() - 50.0;
    assert!((0.6..=1.0).contains(&fine), "alt drag moved {fine}");
    // A press and release without a move changes nothing.
    let (still, _) = drag_sideways(sim, *at, 0.0, Modifiers::NONE);
    assert_eq!(still, []);
}

#[test]
fn c21_the_field_names_are_not_scrubbable_in_a_live_run_and_the_job_choice_is_disabled() {
    let live = connected(Source::Live, false);
    let (none, cursor) = {
        let mut asked = Vec::new();
        let mut cursor = egui::CursorIcon::Default;
        for at in grid() {
            let (a, c) = drag_sideways(live.sim(), at, 40.0, Modifiers::NONE);
            asked.extend(a);
            if c == egui::CursorIcon::ResizeHorizontal {
                cursor = c;
            }
        }
        (asked, cursor)
    };
    assert_eq!(none, [], "a live run took a scrub");
    assert_eq!(cursor, egui::CursorIcon::Default);

    // The job choice: a click somewhere in the first rows opens its list only where it works.
    let opens = |sim: &Sim| {
        grid().into_iter().any(|at| {
            let mut panel = Panel::new();
            panel.settle(sim);
            panel.click(sim, at);
            egui::Popup::is_any_open(&panel.ctx)
        })
    };
    assert!(
        opens(connected(Source::Recorded, false).sim()),
        "positive control"
    );
    assert!(!opens(live.sim()), "the job choice opened in a live run");
}
