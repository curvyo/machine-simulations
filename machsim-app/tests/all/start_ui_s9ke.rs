//! Spec s9ke part B criteria 33, 35 and 36, the UI half: the start screen in a headless egui window at 1280 x 800 (nothing
//! clipped, nothing overlapping, the footer's error line, the Tab order, the keys of the lists).

#![allow(clippy::field_reassign_with_default)]

use std::path::PathBuf;

use bevy_egui::egui::{self, Event, Key, Modifiers, Pos2, RawInput, Rect, Shape, vec2};
use machsim_app::controls::Intent;
use machsim_app::model::{Sim, Trail};
use machsim_app::net::NetEvent;
use machsim_app::start_screen::{Choice, StartScreen};
use machsim_app::ui::{start, theme};
use machsim_core::recent::RecentSetup;
use machsim_core::stream::{ControllerId, ControllerInfo, Pace, Programs, ServerMessage, Source};

use crate::support::hello;

pub(crate) struct Text {
    pub(crate) words: String,
    pub(crate) rect: Rect,
    pub(crate) clip: Rect,
    pub(crate) elided: bool,
}

fn texts(output: &egui::FullOutput) -> Vec<Text> {
    fn walk(shape: &Shape, clip: Rect, out: &mut Vec<Text>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, clip, out)),
            Shape::Text(text) => out.push(Text {
                words: text.galley.text().to_owned(),
                rect: text.galley.rect.translate(text.pos.to_vec2()),
                clip,
                elided: text.galley.elided,
            }),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &output.shapes {
        walk(&clipped.shape, clipped.clip_rect, &mut out);
    }
    out
}

pub(crate) fn sim_with(controllers_built: &[ControllerId]) -> Sim {
    sim_with_catalog(controllers_built, true)
}

/// [`sim_with`] with only the three entries of the criterion's tests when `three`, else the whole catalog of the snapshot.
fn sim_with_catalog(controllers_built: &[ControllerId], three: bool) -> Sim {
    let mut message = hello(Source::None, None, &[]);
    if let ServerMessage::Hello {
        available,
        controllers,
        programs,
        ..
    } = &mut message
    {
        available.machines = ["atc-router", "hobby-router", "probe-router"]
            .map(String::from)
            .to_vec();
        *controllers = ControllerId::ALL
            .into_iter()
            .map(|id| {
                ControllerInfo::of(
                    id,
                    if controllers_built.contains(&id) {
                        Ok(())
                    } else {
                        Err(format!(
                            "{} not found at /x/{0}; build it with scripts/build_{0}.sh",
                            id.name()
                        ))
                    },
                )
            })
            .collect();
        *programs = Programs {
            gcode: ["grblhal-3axis.nc", "m0-change.nc", "plate-at-job.nc"]
                .map(String::from)
                .to_vec(),
            recordings: ["3axis-fast-a.events.txt.gz", "3axis-lines.events.txt.gz"]
                .map(String::from)
                .to_vec(),
        };
    }
    let mut sim = Sim::new(PathBuf::from("/run/test/machsim.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    sim.apply(NetEvent::Message(message), &mut trail);
    let ServerMessage::Catalog { snapshot, entries } = machsim_core::catalog::Catalog::load()
        .unwrap()
        .message()
        .unwrap()
    else {
        panic!()
    };
    let wanted = [
        "db:sienci-longmill-mk2-30x30",
        "db:sienci-altmill-4x8",
        "db:creality-falcon2-22w",
    ];
    sim.apply(
        NetEvent::Message(ServerMessage::Catalog {
            snapshot,
            entries: entries
                .into_iter()
                .filter(|e| !three || wanted.contains(&e.id.as_str()))
                .collect(),
        }),
        &mut trail,
    );
    sim
}

/// Runs `frames` frames of the screen; `events` is given to the first of them. Returns the texts of the last, what was
/// asked and the sheet's rectangle.
#[allow(clippy::needless_pass_by_value)]
pub(crate) fn run(
    ctx: &egui::Context,
    sim: &Sim,
    screen: &mut StartScreen,
    events: Vec<Event>,
    size: (f32, f32),
    frames: u32,
) -> (Vec<Text>, Vec<Intent>, Option<Rect>) {
    let mut result = (Vec::new(), Vec::new(), None);
    for frame in 0..frames {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(size.0, size.1))),
            ..RawInput::default()
        };
        // The clock goes on across calls: two clicks in two calls are close in time.
        input.time = Some(ctx.input(|input| input.time) + 0.05 + f64::from(frame) * 0.05);
        if frame == 0 {
            input.events.clone_from(&events);
        }
        let mut asked = Vec::new();
        let mut sheet = None;
        let output = ctx.run_ui(input, |ui| {
            sheet = start::show(ui.ctx(), sim, screen, &mut |intent| asked.push(intent));
        });
        result = (texts(&output), asked, sheet);
        output.drop_without_applying_deltas();
    }
    result
}

pub(crate) fn start_id(name: &str) -> egui::Id {
    start::id(name)
}

pub(crate) fn context() -> egui::Context {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    ctx
}

pub(crate) fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        },
        Event::Key {
            key,
            physical_key: Some(key),
            pressed: false,
            repeat: false,
            modifiers,
        },
    ]
}

pub(crate) fn words(texts: &[Text]) -> Vec<&str> {
    texts.iter().map(|t| t.words.as_str()).collect()
}

/// Nothing is cut by its clip, outside the window or on another text, except a machine name shortened with an ellipsis.
pub(crate) fn assert_fits(name: &str, texts: &[Text], size: (f32, f32)) {
    let window = Rect::from_min_size(Pos2::ZERO, vec2(size.0, size.1));
    let shown: Vec<&Text> = texts
        .iter()
        .filter(|t| !t.words.trim().is_empty())
        .collect();
    for text in &shown {
        let visible = text.clip.intersect(text.rect).is_positive();
        if text.elided {
            assert!(
                text.words.contains("LongBoard")
                    || text.words.contains("Sienci")
                    || text.words.contains("Falcon"),
                "{name}: elided {:?}",
                text.words
            );
        }
        assert!(
            !visible || text.clip.expand(0.6).contains_rect(text.rect) || text.elided,
            "{name}: cut {:?} {:?} in {:?}",
            text.words,
            text.rect,
            text.clip
        );
        assert!(
            window.expand(0.6).contains_rect(text.rect) || !visible,
            "{name}: outside {:?}",
            text.words
        );
    }
    let seen = |text: &Text| text.rect.intersect(text.clip).shrink(1.0);
    for (index, a) in shown.iter().enumerate() {
        for b in &shown[index + 1..] {
            assert!(
                !seen(a).intersect(seen(b)).is_positive(),
                "{name}: {:?} {:?} overlaps {:?} {:?}",
                a.words,
                seen(a),
                b.words,
                seen(b)
            );
        }
    }
}

fn recent(machine: &str, program: &str, at: i64) -> RecentSetup {
    RecentSetup {
        machine: machine.to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: Some(program.to_owned()),
        recording: None,
        sender: None,
        job: None,
        pace: Pace::RealTime,
        at,
    }
}

#[test]
fn c36_the_screen_at_1280_by_800_has_the_three_columns_and_nothing_is_clipped() {
    let sim = sim_with(&[ControllerId::Grblhal]);
    let mut screen = StartScreen::default();
    screen.shown = true;
    screen.recent = vec![recent("hobby-router", "plate-at-job.nc", 1_765_800_000)];
    screen.filters.kind = machsim_app::start_machines::KindFilter::Cnc;
    screen.select_machine("db:sienci-longmill-mk2-30x30", &sim);
    screen.choose_file("plate-at-job.nc");
    let (shown, _, sheet) = run(
        &context(),
        &sim,
        &mut screen,
        Vec::new(),
        (1280.0, 800.0),
        4,
    );
    let sheet = sheet.unwrap();
    assert_eq!(sheet.size(), vec2(1200.0, 680.0));
    assert!(
        (sheet.center().x - 640.0).abs() < 1.0 && sheet.min.y >= 56.0,
        "{sheet:?}"
    );
    let all = words(&shown);
    for needed in [
        "OPEN A SETUP",
        "RECENT",
        "MACHINE",
        "5 of 6 machines",
        "Search",
        "Open",
        "Enter",
        "CONTROLLER",
        "PLAY",
        "grblHAL (for GRBL)",
        "machine's",
        "Nothing: a sender connects",
        "plate-at-job.nc",
        "Recording",
        "Sienci LongMill MK2 30x30 (LongBoard) \u{b7} grblHAL \u{b7} plate-at-job.nc",
    ] {
        assert!(
            all.iter()
                .any(|w| w.eq_ignore_ascii_case(needed) || *w == needed),
            "{needed}: {all:?}"
        );
    }
    assert_fits("start screen", &shown, (1280.0, 800.0));
    // The catalog's laser is not in the CNC list; the AltMill and the three files are.
    assert!(all.iter().any(|w| w.contains("AltMill")), "{all:?}");
    assert!(!all.iter().any(|w| w.contains("Falcon")), "{all:?}");
}

#[test]
fn c36_the_sender_fields_and_the_network_warning_fit() {
    let sim = sim_with(&ControllerId::ALL);
    let mut screen = StartScreen::default();
    screen.shown = true;
    screen.select_machine("hobby-router", &sim);
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    screen.choose_sender();
    screen.tcp = "0.0.0.0:5000".to_owned();
    screen.network = true;
    let (shown, _, _) = run(
        &context(),
        &sim,
        &mut screen,
        Vec::new(),
        (1280.0, 800.0),
        4,
    );
    let all = words(&shown);
    for needed in [
        "SENDER PORT",
        "TCP",
        "Serial device (pty)",
        "Reachable from the network",
    ] {
        assert!(
            all.iter().any(|w| w.eq_ignore_ascii_case(needed)),
            "{needed}: {all:?}"
        );
    }
    assert!(
        all.iter()
            .any(|w| w.starts_with("The sender port 0.0.0.0:5000 is open to the network")),
        "{all:?}"
    );
    assert_fits("sender fields", &shown, (1280.0, 800.0));
    // Without the box the field says why Open is disabled.
    screen.network = false;
    let (shown, _, _) = run(
        &context(),
        &sim,
        &mut screen,
        Vec::new(),
        (1280.0, 800.0),
        4,
    );
    assert!(words(&shown).contains(&"not a loopback address: tick Reachable from the network"));
    assert!(!screen.can_open(&sim));
}

#[test]
fn c33_the_error_of_a_refused_open_shows_above_the_button() {
    let sim = sim_with(&[ControllerId::Grblhal]);
    let mut screen = StartScreen::default();
    screen.shown = true;
    screen.select_machine("hobby-router", &sim);
    screen.choose_file("m0-change.nc");
    screen.refuse("program: there is no file /x/m0-change.nc");
    let (shown, _, _) = run(
        &context(),
        &sim,
        &mut screen,
        Vec::new(),
        (1280.0, 800.0),
        4,
    );
    assert!(
        words(&shown).contains(&"program: there is no file /x/m0-change.nc"),
        "{:?}",
        words(&shown)
    );
    assert_fits("refused", &shown, (1280.0, 800.0));
    screen.opening = true;
    let (shown, _, _) = run(
        &context(),
        &sim,
        &mut screen,
        Vec::new(),
        (1280.0, 800.0),
        4,
    );
    assert!(words(&shown).contains(&"Opening"), "{:?}", words(&shown));
}

#[test]
fn c35_tab_visits_recent_search_the_machine_list_controller_play_path_and_open_in_order() {
    let sim = sim_with(&ControllerId::ALL);
    let mut screen = StartScreen::default();
    screen.shown = true;
    screen.recent = vec![recent("hobby-router", "plate-at-job.nc", 1)];
    screen.select_machine("hobby-router", &sim);
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    screen.choose_sender();
    let ctx = context();
    run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 3);
    let mut visited: Vec<&str> = Vec::new();
    for _ in 0..60 {
        run(
            &ctx,
            &sim,
            &mut screen,
            key(Key::Tab, Modifiers::NONE),
            (1280.0, 800.0),
            1,
        );
        let focused = ctx.memory(egui::Memory::focused);
        if let Some(name) = machsim_app::start_plugin::TAB_ORDER
            .iter()
            .find(|name| Some(start::id(name)) == focused)
            && visited.last() != Some(name)
        {
            visited.push(name);
        }
    }
    let wanted: Vec<&str> = machsim_app::start_plugin::TAB_ORDER
        .iter()
        .copied()
        .filter(|name| *name != "start-filters")
        .collect();
    // The order of a first round is the documented one (the filters between Search and the list are widgets of egui).
    assert!(visited.len() >= wanted.len(), "{visited:?}");
    assert_eq!(&visited[..wanted.len()], &wanted[..], "{visited:?}");
}

#[test]
fn c35_up_and_down_move_in_the_focused_list_and_slash_focuses_the_search() {
    let sim = sim_with(&[ControllerId::Grblhal]);
    let mut screen = StartScreen::default();
    screen.shown = true;
    screen.select_machine("atc-router", &sim);
    let ctx = context();
    run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 3);
    ctx.memory_mut(|memory| memory.request_focus(start::id("start-machines")));
    run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 2);
    run(
        &ctx,
        &sim,
        &mut screen,
        key(Key::ArrowDown, Modifiers::NONE),
        (1280.0, 800.0),
        1,
    );
    assert_eq!(screen.machine.as_deref(), Some("hobby-router"));
    run(
        &ctx,
        &sim,
        &mut screen,
        key(Key::ArrowUp, Modifiers::NONE),
        (1280.0, 800.0),
        1,
    );
    assert_eq!(screen.machine.as_deref(), Some("atc-router"));
    // Down past the files skips the laser row that cannot run.
    for _ in 0..4 {
        run(
            &ctx,
            &sim,
            &mut screen,
            key(Key::ArrowDown, Modifiers::NONE),
            (1280.0, 800.0),
            1,
        );
    }
    assert!(screen.selected_row(&sim).is_some_and(|row| row.runnable));
    // A letter typed in the list goes to the search.
    run(
        &ctx,
        &sim,
        &mut screen,
        vec![Event::Text("l".to_owned())],
        (1280.0, 800.0),
        2,
    );
    assert_eq!(screen.search, "l");
    assert_eq!(
        ctx.memory(egui::Memory::focused),
        Some(start::id("start-search"))
    );
    // `/` from the list focuses the search without typing a slash.
    ctx.memory_mut(|memory| memory.request_focus(start::id("start-machines")));
    run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 2);
    run(
        &ctx,
        &sim,
        &mut screen,
        vec![Event::Text("/".to_owned())],
        (1280.0, 800.0),
        2,
    );
    assert_eq!(screen.search, "l");
    assert_eq!(
        ctx.memory(egui::Memory::focused),
        Some(start::id("start-search"))
    );
}

#[test]
fn c35_escape_empties_the_search_and_enter_asks_to_open() {
    let sim = sim_with(&[ControllerId::Grblhal]);
    let mut screen = StartScreen::default();
    screen.shown = true;
    screen.set_search("sienci".to_owned());
    screen.select_machine("hobby-router", &sim);
    screen.choose_file("m0-change.nc");
    let ctx = context();
    run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 3);
    run(
        &ctx,
        &sim,
        &mut screen,
        key(Key::Escape, Modifiers::NONE),
        (1280.0, 800.0),
        1,
    );
    assert!(
        screen.search.is_empty() && screen.shown,
        "no run: Esc only empties the search"
    );
    run(
        &ctx,
        &sim,
        &mut screen,
        key(Key::Escape, Modifiers::NONE),
        (1280.0, 800.0),
        1,
    );
    assert!(screen.shown, "no run to go back to");
    let (_, asked, _) = run(
        &ctx,
        &sim,
        &mut screen,
        key(Key::Enter, Modifiers::NONE),
        (1280.0, 800.0),
        1,
    );
    assert_eq!(asked, [Intent::OpenSetup]);
    // A recent setup that has the focus is the one Enter opens.
    screen.recent = vec![recent("hobby-router", "plate-at-job.nc", 1)];
    screen.select_recent(0);
    run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 3);
    ctx.memory_mut(|memory| memory.request_focus(start::id("start-recent")));
    run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 2);
    let (_, asked, _) = run(
        &ctx,
        &sim,
        &mut screen,
        key(Key::Enter, Modifiers::NONE),
        (1280.0, 800.0),
        1,
    );
    assert_eq!(asked, [Intent::OpenRecent(0)]);
}

// ---- review findings on the start screen ---------------------------------------------------------------------------

/// A screen that was just prepared for an idle server: the first recent setup is selected and Enter reopens it with
/// its job, with no click and no focus request of the test.
#[test]
fn enter_on_a_fresh_screen_opens_the_first_recent_setup() {
    let sim = sim_with(&[ControllerId::Grblhal]);
    let mut screen = StartScreen::default();
    screen.shown = true;
    screen.recent = vec![recent("hobby-router", "plate-at-job.nc", 1)];
    screen.prepare();
    let ctx = context();
    run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 3);
    let (_, asked, _) = run(
        &ctx,
        &sim,
        &mut screen,
        key(Key::Enter, Modifiers::NONE),
        (1280.0, 800.0),
        1,
    );
    assert_eq!(asked, [Intent::OpenRecent(0)]);
}

pub(crate) fn click_at(at: Pos2) -> Vec<Event> {
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    vec![Event::PointerMoved(at), button(true), button(false)]
}

/// The centre of the text `words` on the screen.
fn centre_of(texts: &[Text], words: &str) -> Pos2 {
    texts
        .iter()
        .find(|text| text.words == words)
        .unwrap_or_else(|| panic!("no text {words:?}"))
        .rect
        .center()
}

/// A click on the words of a row is a click on the row (the labels do not take it), and a double click opens it.
#[test]
fn a_click_on_the_words_of_a_row_selects_it_and_a_double_click_on_a_recent_setup_opens_it() {
    let sim = sim_with(&[ControllerId::Grblhal]);
    let mut screen = StartScreen::default();
    screen.shown = true;
    screen.recent = vec![recent("hobby-router", "plate-at-job.nc", 1)];
    let ctx = context();
    let (shown, ..) = run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 3);
    let machine = words(&shown)
        .into_iter()
        .find(|text| text.contains("LongMill"))
        .expect("the LongMill row")
        .to_owned();
    run(
        &ctx,
        &sim,
        &mut screen,
        click_at(centre_of(&shown, &machine)),
        (1280.0, 800.0),
        2,
    );
    assert_eq!(
        screen.machine.as_deref(),
        Some("db:sienci-longmill-mk2-30x30")
    );
    // Time passes, so that the earlier click is neither a double nor a triple click with the next ones.
    run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 20);
    let name = centre_of(&shown, "hobby-router");
    run(&ctx, &sim, &mut screen, click_at(name), (1280.0, 800.0), 2);
    assert_eq!(screen.recent_row, Some(0), "one click selects");
    let (_, asked, _) = run(&ctx, &sim, &mut screen, click_at(name), (1280.0, 800.0), 1);
    assert_eq!(asked, [Intent::OpenRecent(0)], "the second click opens");
}

/// A list is one stop of the Tab order, whatever the number of its rows.
#[test]
fn the_rows_of_the_lists_are_no_stops_of_the_tab_order() {
    // The whole catalog (23 entries), not the three of the other tests: a stop per row would show here.
    let sim = sim_with_catalog(&ControllerId::ALL, false);
    let mut screen = StartScreen::default();
    screen.shown = true;
    screen.recent = vec![
        recent("hobby-router", "plate-at-job.nc", 1),
        recent("probe-router", "plate-at-job.nc", 0),
    ];
    screen.select_machine("hobby-router", &sim);
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    screen.choose_file("m0-change.nc");
    let ctx = context();
    run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 3);
    let mut presses = std::collections::HashMap::new();
    for press in 0..40 {
        run(
            &ctx,
            &sim,
            &mut screen,
            key(Key::Tab, Modifiers::NONE),
            (1280.0, 800.0),
            1,
        );
        let focused = ctx.memory(egui::Memory::focused);
        for name in machsim_app::start_plugin::TAB_ORDER {
            if Some(start::id(name)) == focused {
                presses.entry(name).or_insert(press);
            }
        }
    }
    // Between the controller list and the play list is the Pace control; a stop per row would be five or more.
    for (pair, most) in [
        (("start-machines", "start-controllers"), 2),
        (("start-controllers", "start-play"), 4),
    ] {
        let (a, b) = (presses[pair.0], presses[pair.1]);
        assert!(b - a <= most, "{pair:?}: {} presses in between", b - a);
    }
    assert!(
        presses["start-play"] < presses["start-open"]
            && presses["start-open"] - presses["start-play"] <= 12,
        "{presses:?}"
    );
}

/// Esc in a field leaves the field, not the screen.
#[test]
fn escape_in_a_text_field_does_not_close_the_screen() {
    let mut sim = sim_with(&[ControllerId::Grblhal]);
    sim.info.as_mut().unwrap().source = Source::Recorded;
    let mut screen = StartScreen::default();
    screen.shown = true;
    screen.select_machine("hobby-router", &sim);
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    let ctx = context();
    run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 3);
    ctx.memory_mut(|memory| memory.request_focus(start::id("start-path")));
    run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 2);
    run(
        &ctx,
        &sim,
        &mut screen,
        key(Key::Escape, Modifiers::NONE),
        (1280.0, 800.0),
        1,
    );
    assert!(screen.shown, "the field took the Esc");
}

/// A disabled Open says what is missing.
#[test]
fn a_disabled_open_names_what_is_missing() {
    let sim = sim_with(&[ControllerId::Grblhal]);
    let mut screen = StartScreen::default();
    screen.shown = true;
    assert_eq!(
        screen.open_blocker(&sim).as_deref(),
        Some("choose a machine")
    );
    screen.select_machine("hobby-router", &sim);
    let text = screen.open_blocker(&sim).unwrap();
    assert!(text.contains("controller"), "{text}");
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    assert_eq!(
        screen.open_blocker(&sim).as_deref(),
        Some("choose a program")
    );
    screen.choose_file("m0-change.nc");
    assert_eq!(screen.open_blocker(&sim), None);
}

#[test]
fn the_whole_catalog_at_1280_by_800_cuts_no_cell_but_names_and_no_stand_in_line() {
    let sim = sim_with_catalog(&[ControllerId::Grblhal], false);
    let mut screen = StartScreen::default();
    screen.shown = true;
    let (shown, _, _) = run(
        &context(),
        &sim,
        &mut screen,
        Vec::new(),
        (1280.0, 800.0),
        4,
    );
    let cells: Vec<String> = machsim_app::start_machines::rows(&sim)
        .iter()
        .flat_map(|row| [row.vendor.clone(), row.controller_text(), row.area_text()])
        .collect();
    for text in shown.iter().filter(|t| t.elided) {
        assert!(
            !cells.contains(&text.words),
            "a vendor, controller or area cell is cut: {:?}",
            text.words
        );
    }
    // The list shows only the rows that fit: the widest area cell and the longest controller are looked at on their own.
    for search in ["woodworker", "nomad", "genmitsu"] {
        screen.set_search(search.to_owned());
        let (rows, _, _) = run(
            &context(),
            &sim,
            &mut screen,
            Vec::new(),
            (1280.0, 800.0),
            4,
        );
        for text in rows.iter().filter(|t| t.elided) {
            assert!(
                !cells.contains(&text.words),
                "{search}: a vendor, controller or area cell is cut: {:?}",
                text.words
            );
        }
        assert!(
            rows.iter().any(|t| cells.contains(&t.words)),
            "{search}: no row is shown"
        );
    }
    screen.set_search(String::new());
    // The vendor has its own column: no name repeats it, so Shapeoko 5 Pro 4x4 / 4x2 / 2x2 differ at their start.
    assert!(
        !shown
            .iter()
            .any(|t| t.words.starts_with("Carbide 3D Shapeoko")),
        "{:?}",
        words(&shown)
    );
    // Nomad 3: the line that says why it runs on grblHAL is whole.
    screen.set_search("nomad".to_owned());
    screen.select_machine("db:carbide3d-nomad-3", &sim);
    let (shown, _, _) = run(
        &context(),
        &sim,
        &mut screen,
        Vec::new(),
        (1280.0, 800.0),
        4,
    );
    let line = shown
        .iter()
        .find(|t| t.words.contains("simulated with grblHAL"))
        .unwrap_or_else(|| panic!("{:?}", words(&shown)));
    assert!(!line.elided, "{:?}", line.words);
    assert!(
        line.words.ends_with("(no simulator for carbide-motion)"),
        "{:?}",
        line.words
    );
    assert_fits("nomad details", &shown, (1280.0, 800.0));
}
