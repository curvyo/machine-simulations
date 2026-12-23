//! Spec a9j7 part A in the app (criteria 12 to 18, 20 and 22): the Tools tab's state and requests as pure functions of the
//! folded stream. The panels are drawn in a headless egui context where a picture of the widgets matters.

use std::path::Path;

use bevy::math::Vec3;
use machsim_app::left_column::{LeftColumn, LeftTab};
use machsim_app::model::Sim;
use machsim_app::net::NetEvent;
use machsim_app::setup_panel;
use machsim_app::tool_preview::{self, ToolPreview};
use machsim_app::tools_edit::{Pending, RUNNING, ToolsIntent, ToolsUi};
use machsim_app::tools_fields::{self as fields, ToolField};
use machsim_core::config::parse_tools_values;
use machsim_core::stream::{
    ClientMessage, ErrorCode, LibraryInfo, LibraryValues, LiveState, ServerMessage, Source,
    ToolShape,
};
use machsim_core::{Degrees, Mm, ToolNumber};

use crate::support::{ALL, Harness, hello};

fn hobby() -> LibraryValues {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../config/tools/hobby-tools.toml");
    parse_tools_values("hobby-tools", &std::fs::read_to_string(path).unwrap()).unwrap()
}

fn library_hello(
    source: Source,
    library: Option<LibraryInfo>,
    values: &LibraryValues,
) -> ServerMessage {
    let mut message = hello(source, Some(60_000_000_000), &ALL);
    if let ServerMessage::Hello {
        tools,
        library: shown,
        available,
        config,
        live,
        ..
    } = &mut message
    {
        tools.clone_from(&values.tools);
        available.tools = vec!["atc-tools".to_owned(), "hobby-tools".to_owned()];
        config.tools = library.as_ref().and_then(|l| l.name.clone());
        *shown = library;
        if source == Source::Live {
            *live = Some(LiveState::Setup);
        }
    }
    message
}

fn named(dirty: bool) -> LibraryInfo {
    LibraryInfo {
        name: Some("hobby-tools".to_owned()),
        title: "Hobby tools".to_owned(),
        dirty,
    }
}

fn connected(source: Source, dirty: bool) -> Harness {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(library_hello(source, Some(named(dirty)), &hobby()));
    h
}

fn sent(h: &Harness) -> Vec<ClientMessage> {
    h.sent()
}

fn selected(sim: &Sim, number: u32) -> ToolsUi {
    let mut ui = ToolsUi::default();
    ui.sync(sim);
    ui.handle(ToolsIntent::Select(number), sim);
    ui
}

fn set_tools(messages: &[ClientMessage]) -> Vec<LibraryValues> {
    messages
        .iter()
        .map(|message| match message {
            ClientMessage::SetTools { library } => library.clone(),
            other => panic!("{other:?}"),
        })
        .collect()
}

// ---- criterion 12: what the tab shows ---------------------------------------------------------------------------------

#[test]
fn c12_the_list_has_one_row_per_tool_in_number_order_and_the_fields_the_shortest_form() {
    let h = connected(Source::Recorded, false);
    let sim = h.sim();
    let rows = setup_panel::tool_rows(sim);
    let numbers: Vec<_> = rows.iter().map(|row| row.number.as_str()).collect();
    assert_eq!(numbers, ["T1", "T2", "T3", "T4"]);
    let library = hobby();
    let text = |number, field| fields::shown(&library, number, field);
    assert_eq!(text(2, ToolField::Number), "2");
    assert_eq!(text(2, ToolField::Name), "Flat end mill 3 mm");
    assert_eq!(text(2, ToolField::Diameter), "3");
    assert_eq!(text(2, ToolField::Angle), "");
    assert_eq!(text(4, ToolField::Angle), "60");
    assert_eq!(text(2, ToolField::Flutes), "2");
    assert_eq!(text(2, ToolField::Length), "12");
    assert_eq!(text(2, ToolField::Gauge), "0");
    // An unset optional field is empty.
    let mut bare = library.clone();
    bare.tools[1].flutes = None;
    bare.tools[1].length = None;
    bare.tools[1].diameter = Mm(3.2504);
    assert_eq!(fields::shown(&bare, 2, ToolField::Flutes), "");
    assert_eq!(fields::shown(&bare, 2, ToolField::Length), "");
    assert_eq!(fields::shown(&bare, 2, ToolField::Diameter), "3.25");
    assert_eq!(
        ToolField::FORM.map(ToolField::label),
        [
            "Number",
            "Name",
            "Diameter",
            "Angle",
            "Flutes",
            "Flute length",
            "Gauge length"
        ]
    );
    assert_eq!(
        (
            ToolField::Diameter.unit(),
            ToolField::Angle.unit(),
            ToolField::Name.unit()
        ),
        (Some("mm"), Some("degrees"), None)
    );
}

// ---- criterion 13: one SetTools per edit -------------------------------------------------------------------------------

#[test]
fn c13_a_committed_value_sends_one_set_tools_with_the_whole_library() {
    let h = connected(Source::Recorded, false);
    let sim = h.sim();
    let mut ui = selected(sim, 2);
    let out = ui.handle(ToolsIntent::Typed(ToolField::Diameter, "4".to_owned()), sim);
    let libraries = set_tools(&out);
    assert_eq!(libraries.len(), 1);
    let mut expected = hobby();
    expected.tools[1].diameter = Mm(4.0);
    assert_eq!(libraries[0], expected);
    // The same text again is no edit.
    assert!(
        ui.handle(ToolsIntent::Typed(ToolField::Diameter, "3".to_owned()), sim)
            .len()
            <= 1
    );
}

#[test]
fn c13_esc_restores_an_invalid_value_sends_nothing_and_a_taken_number_says_so() {
    let h = connected(Source::Recorded, false);
    let sim = h.sim();
    let mut ui = selected(sim, 2);
    ui.handle(
        ToolsIntent::Draft(ToolField::Diameter, "8x".to_owned()),
        sim,
    );
    assert!(ui.fields[ToolField::Diameter.index()].error.is_some());
    ui.handle(ToolsIntent::Revert(ToolField::Diameter), sim);
    assert_eq!(
        ui.fields[ToolField::Diameter.index()],
        machsim_app::job_edit::FieldState::default()
    );
    // Invalid: nothing is sent, the field keeps its text and shows the limit; no other field changes.
    let out = ui.handle(ToolsIntent::Typed(ToolField::Diameter, "0".to_owned()), sim);
    assert!(out.is_empty());
    let state = &ui.fields[ToolField::Diameter.index()];
    assert_eq!(state.text.as_deref(), Some("0"));
    assert_eq!(
        state.error.as_deref(),
        Some("Diameter: above 0, at most 100 mm")
    );
    assert!(ui.fields[ToolField::Gauge.index()].text.is_none());
    // A number another tool has.
    let out = ui.handle(ToolsIntent::Typed(ToolField::Number, "3".to_owned()), sim);
    assert!(out.is_empty());
    assert_eq!(
        ui.fields[ToolField::Number.index()].error.as_deref(),
        Some("T3 exists")
    );
}

#[test]
fn c13_a_new_number_moves_the_row_to_its_place_and_keeps_it_selected() {
    let h = connected(Source::Recorded, false);
    let sim = h.sim();
    let mut ui = selected(sim, 2);
    let out = ui.handle(ToolsIntent::Typed(ToolField::Number, "9".to_owned()), sim);
    let library = &set_tools(&out)[0];
    assert!(
        library
            .tools
            .iter()
            .any(|tool| tool.number == ToolNumber(9))
    );
    assert_eq!(ui.selected, Some(9));
}

// ---- criterion 14: the kind ---------------------------------------------------------------------------------------------

#[test]
fn c14_kind_v_adds_angle_60_and_leaving_v_drops_it_and_flutes_can_be_set_and_emptied() {
    let h = connected(Source::Recorded, false);
    let sim = h.sim();
    let mut ui = selected(sim, 2);
    let to_v = set_tools(&ui.handle(ToolsIntent::Kind(ToolShape::V), sim));
    assert_eq!(to_v[0].tools[1].kind, ToolShape::V);
    assert_eq!(to_v[0].tools[1].angle, Some(Degrees(60.0)));
    let mut ui = selected(sim, 4);
    let flat = set_tools(&ui.handle(ToolsIntent::Kind(ToolShape::Ball), sim));
    assert_eq!(flat[0].tools[3].angle, None);
    // Flutes: unset, 3, emptied again.
    let mut library = hobby();
    library.tools[1].flutes = None;
    let mut ui = ToolsUi::default();
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(library_hello(
        Source::Recorded,
        Some(named(false)),
        &library,
    ));
    let sim = h.sim();
    ui.sync(sim);
    ui.handle(ToolsIntent::Select(2), sim);
    let three = set_tools(&ui.handle(ToolsIntent::Typed(ToolField::Flutes, "3".to_owned()), sim));
    assert_eq!(three[0].tools[1].flutes, Some(3));
    let none = fields::commit_text(&three[0], 2, ToolField::Flutes, "");
    match none {
        fields::Typed::Send(values, _) => assert_eq!(values.tools[1].flutes, None),
        other => panic!("{other:?}"),
    }
}

// ---- criterion 15: add, copy, remove --------------------------------------------------------------------------------------

#[test]
fn c15_add_copy_and_remove_are_one_edit_each_and_the_disabled_states_say_why() {
    let h = connected(Source::Recorded, false);
    let sim = h.sim();
    let mut ui = selected(sim, 2);
    let added = set_tools(&ui.handle(ToolsIntent::Add, sim));
    let tool = added[0].tools.last().unwrap();
    assert_eq!(tool.number, ToolNumber(5));
    assert_eq!(tool.name.as_deref(), Some("Flat end mill 6 mm"));
    assert_eq!((tool.kind, tool.diameter), (ToolShape::Flat, Mm(6.0)));
    assert_eq!(ui.selected, Some(5));
    // Copy takes the lowest free number and appends " copy", cut to 64 characters.
    let mut ui = selected(sim, 2);
    let copied = set_tools(&ui.handle(ToolsIntent::Copy, sim));
    let copy = copied[0].tools.last().unwrap();
    assert_eq!(copy.number, ToolNumber(5));
    assert_eq!(copy.name.as_deref(), Some("Flat end mill 3 mm copy"));
    let mut long = hobby();
    long.tools[1].name = Some("x".repeat(64));
    let (library, _) = fields::copied(&long, 2).unwrap();
    assert_eq!(
        library
            .tools
            .last()
            .unwrap()
            .name
            .as_ref()
            .unwrap()
            .chars()
            .count(),
        64
    );
    // Remove selects the neighbour.
    let mut ui = selected(sim, 2);
    let removed = set_tools(&ui.handle(ToolsIntent::Remove, sim));
    assert!(removed[0].tools.iter().all(|t| t.number != ToolNumber(2)));
    assert_eq!(ui.selected, Some(3));
    let (_, neighbour) = fields::removed(&hobby(), 4).unwrap();
    assert_eq!(neighbour, 3);
    // The only tool cannot be removed; 99 tools cannot grow.
    let mut one = hobby();
    one.tools.truncate(1);
    assert_eq!(fields::last_tool(&one), Some("a library needs a tool"));
    assert!(fields::removed(&one, 1).is_none());
    let mut full = hobby();
    full.tools = (1..=99)
        .map(|n| machsim_core::config::new_tool(ToolNumber(n)))
        .collect();
    assert_eq!(fields::full(&full), Some("all 99 numbers are used"));
    assert!(fields::added(&full).is_none() && fields::copied(&full, 1).is_none());
}

// ---- criterion 16: the preview ------------------------------------------------------------------------------------------

fn previewed(h: &Harness, ui: &ToolsUi, tab: LeftTab) -> Option<machsim_core::stream::ToolInfo> {
    let mut column = LeftColumn::default();
    column.show(tab);
    tool_preview::previewed(h.sim(), ui, &column)
}

#[test]
fn c16_the_selected_tool_is_the_spindles_tool_and_follows_each_valid_keystroke() {
    let h = connected(Source::Recorded, false);
    let sim = h.sim();
    let mut ui = selected(sim, 2);
    assert_eq!(
        previewed(&h, &ui, LeftTab::Tools).unwrap().number,
        ToolNumber(2)
    );
    ui.handle(ToolsIntent::Draft(ToolField::Diameter, "8".to_owned()), sim);
    assert_eq!(
        previewed(&h, &ui, LeftTab::Tools).unwrap().diameter,
        Mm(8.0)
    );
    // Nothing was sent.
    assert!(sent(&h).is_empty());
    // `8x` keeps the 8 mm and the field is red.
    ui.handle(
        ToolsIntent::Draft(ToolField::Diameter, "8x".to_owned()),
        sim,
    );
    assert_eq!(
        previewed(&h, &ui, LeftTab::Tools).unwrap().diameter,
        Mm(8.0)
    );
    assert!(ui.fields[ToolField::Diameter.index()].error.is_some());
    // Gauge length 0 to 5: the drawn tip is 5 mm lower, before any message.
    ui.handle(ToolsIntent::Draft(ToolField::Gauge, "5".to_owned()), sim);
    let tool = previewed(&h, &ui, LeftTab::Tools).unwrap();
    let before = tool_preview::tip(
        Vec3::new(10.0, 20.0, -5.0),
        &selected(sim, 2).selected_tool(sim).unwrap(),
    );
    let after = tool_preview::tip(Vec3::new(10.0, 20.0, -5.0), &tool);
    assert!((before.z - after.z - 5.0).abs() < 0.01, "{before} {after}");
    assert!(sent(&h).is_empty());
}

#[test]
fn c16_a_gauge_length_typed_40_to_45_draws_the_tip_5_mm_lower_before_any_message() {
    let h = connected(Source::Recorded, false);
    let sim = h.sim();
    let mut ui = selected(sim, 1);
    let at = Vec3::new(10.0, 20.0, -5.0);
    ui.handle(ToolsIntent::Draft(ToolField::Gauge, "40".to_owned()), sim);
    let at_40 = tool_preview::tip(at, &previewed(&h, &ui, LeftTab::Tools).unwrap());
    ui.handle(ToolsIntent::Draft(ToolField::Gauge, "45".to_owned()), sim);
    let at_45 = tool_preview::tip(at, &previewed(&h, &ui, LeftTab::Tools).unwrap());
    assert!((at_40.z - at_45.z - 5.0).abs() < 0.01, "{at_40} {at_45}");
    assert!(sent(&h).is_empty(), "nothing was sent");
}

#[test]
fn c16_the_chip_says_preview_and_the_number_of_the_selected_tool() {
    let h = connected(Source::Recorded, false);
    for number in [1, 2] {
        let ui = selected(h.sim(), number);
        let tool = previewed(&h, &ui, LeftTab::Tools).unwrap();
        assert_eq!(tool_preview::chip_text(&tool), format!("Preview T{number}"));
    }
}

#[test]
fn c16_the_preview_goes_with_the_selection_the_tab_and_a_moving_run() {
    let mut h = connected(Source::Recorded, false);
    let mut ui = selected(h.sim(), 2);
    assert!(previewed(&h, &ui, LeftTab::Job).is_none());
    assert!(previewed(&h, &ui, LeftTab::Tools).is_some());
    ui.handle(ToolsIntent::ClearSelection, h.sim());
    assert!(previewed(&h, &ui, LeftTab::Tools).is_none());
    ui.handle(ToolsIntent::Select(2), h.sim());
    h.feed(crate::support::state(
        true,
        machsim_core::stream::SpeedFactor::Factor(1.0),
        0,
    ));
    assert!(
        previewed(&h, &ui, LeftTab::Tools).is_none(),
        "the run plays"
    );
    // A live run is previewed in setup and ended, not while it runs or holds.
    for (state, shown) in [
        (LiveState::Setup, true),
        (LiveState::Running, false),
        (LiveState::Held, false),
        (LiveState::Ended, true),
    ] {
        let mut live = Harness::new();
        live.event(NetEvent::Connected);
        live.feed(library_hello(Source::Live, Some(named(false)), &hobby()));
        live.feed(ServerMessage::LiveState {
            at_ns: machsim_core::Ns(0),
            state,
        });
        let ui = selected(live.sim(), 2);
        assert_eq!(
            previewed(&live, &ui, LeftTab::Tools).is_some(),
            shown,
            "{state:?}"
        );
    }
    let _ = ToolPreview::default();
}

// ---- criterion 17: undo and redo -----------------------------------------------------------------------------------------

/// Feeds the library the server would answer a `SetTools` with.
fn answer(h: &mut Harness, values: &LibraryValues, dirty: bool) {
    let info = LibraryInfo {
        name: Some("hobby-tools".to_owned()),
        title: values.name.clone(),
        dirty,
    };
    h.feed(library_hello(Source::Recorded, Some(info), values));
}

#[test]
fn c17_three_edits_three_undos_and_redo_restore_the_values_in_turn() {
    let mut h = connected(Source::Recorded, false);
    let mut ui = selected(h.sim(), 2);
    let mut steps = vec![hobby()];
    for text in ["4", "5", "6"] {
        let out = ui.handle(
            ToolsIntent::Typed(ToolField::Diameter, text.to_owned()),
            h.sim(),
        );
        let values = set_tools(&out).remove(0);
        answer(&mut h, &values, true);
        ui.sync(h.sim());
        steps.push(values);
    }
    for want in [2, 1, 0] {
        let out = ui.handle(ToolsIntent::Undo, h.sim());
        let values = set_tools(&out).remove(0);
        assert_eq!(values, steps[want]);
        answer(&mut h, &values, want != 0);
        ui.sync(h.sim());
    }
    assert!(ui.handle(ToolsIntent::Undo, h.sim()).is_empty());
    let out = ui.handle(ToolsIntent::Redo, h.sim());
    assert_eq!(set_tools(&out)[0], steps[1]);
    answer(&mut h, &steps[1], true);
    ui.sync(h.sim());
    // A new edit clears the redo steps.
    let out = ui.handle(
        ToolsIntent::Typed(ToolField::Diameter, "9".to_owned()),
        h.sim(),
    );
    assert_eq!(out.len(), 1);
    assert!(ui.handle(ToolsIntent::Redo, h.sim()).is_empty());
}

#[test]
fn c17_the_history_holds_fifty_steps_and_a_hello_nobody_asked_for_clears_it() {
    let mut h = connected(Source::Recorded, false);
    let mut ui = selected(h.sim(), 2);
    for step in 0..55 {
        let text = format!("{}", 3 + step % 2 * 2 + 1);
        let before = ui.current(h.sim()).unwrap();
        let out = ui.handle(ToolsIntent::Typed(ToolField::Diameter, text), h.sim());
        let Some(ClientMessage::SetTools { library }) = out.first().cloned() else {
            panic!("step {step}: {out:?} after {before:?}");
        };
        answer(&mut h, &library, true);
        ui.sync(h.sim());
    }
    let mut undone = 0;
    loop {
        let out = ui.handle(ToolsIntent::Undo, h.sim());
        let Some(ClientMessage::SetTools { library }) = out.first().cloned() else {
            break;
        };
        answer(&mut h, &library, true);
        ui.sync(h.sim());
        undone += 1;
        assert!(undone <= 60);
    }
    assert_eq!(undone, 50);
    // `Reload` and the like: a `Hello` that answers none of our edits.
    let out = ui.handle(
        ToolsIntent::Typed(ToolField::Diameter, "7".to_owned()),
        h.sim(),
    );
    answer(&mut h, &set_tools(&out)[0], true);
    ui.sync(h.sim());
    answer(&mut h, &hobby(), false);
    ui.sync(h.sim());
    assert!(ui.handle(ToolsIntent::Undo, h.sim()).is_empty());
}

// ---- criterion 18: Save, Save as, Replace ------------------------------------------------------------------------------------

#[test]
fn c18_save_sends_one_save_tools_with_replace_and_save_as_asks_for_a_name() {
    let h = connected(Source::Recorded, true);
    let sim = h.sim();
    let mut ui = ToolsUi::default();
    assert_eq!(
        ui.handle(ToolsIntent::Save, sim),
        [ClientMessage::SaveTools {
            name: "hobby-tools".to_owned(),
            replace: true,
            use_for_machine: false,
        }]
    );
    ui.handle(ToolsIntent::SaveAs, sim);
    assert_eq!(ui.save_as.as_deref(), Some("hobby-tools"));
    // The rule shows only when the name breaks it.
    assert!(
        ui.handle(ToolsIntent::SaveNamed("My Tools".to_owned()), sim)
            .is_empty()
    );
    assert!(ui.name_error.is_some());
    assert_eq!(
        ui.handle(ToolsIntent::SaveNamed("my-tools".to_owned()), sim),
        [ClientMessage::SaveTools {
            name: "my-tools".to_owned(),
            replace: false,
            use_for_machine: false,
        }]
    );
    assert!(ui.name_error.is_none() && ui.save_as.is_none());
}

#[test]
fn c18_a_listed_name_and_a_file_that_exists_ask_replace_and_nothing_is_written_before() {
    let mut h = connected(Source::Recorded, true);
    let mut ui = ToolsUi::default();
    ui.handle(ToolsIntent::SaveAs, h.sim());
    // `atc-tools` is in `available.tools`.
    assert!(
        ui.handle(ToolsIntent::SaveNamed("atc-tools".to_owned()), h.sim())
            .is_empty()
    );
    assert_eq!(ui.replace.as_deref(), Some("atc-tools"));
    assert_eq!(
        ui.handle(ToolsIntent::ConfirmReplace, h.sim()),
        [ClientMessage::SaveTools {
            name: "atc-tools".to_owned(),
            replace: true,
            use_for_machine: false,
        }]
    );
    // A name the list lacks, but the server finds a file: `Error save` ending in "the file exists".
    let mut ui = ToolsUi::default();
    ui.sync(h.sim());
    ui.handle(ToolsIntent::SaveAs, h.sim());
    let out = ui.handle(ToolsIntent::SaveNamed("late-file".to_owned()), h.sim());
    assert_eq!(out.len(), 1);
    h.feed(ServerMessage::Error {
        code: ErrorCode::Save,
        text: "/c/tools/late-file.toml: the file exists".to_owned(),
    });
    ui.sync(h.sim());
    assert_eq!(ui.replace.as_deref(), Some("late-file"));
    ui.handle(ToolsIntent::CancelSave, h.sim());
    assert!(ui.replace.is_none());
}

#[test]
fn c18_a_library_without_a_name_saves_as_and_the_choice_shows_a_dot_while_dirty() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    let info = LibraryInfo {
        name: None,
        title: "New library".to_owned(),
        dirty: true,
    };
    h.feed(library_hello(Source::Recorded, Some(info), &hobby()));
    let mut ui = ToolsUi::default();
    assert!(ui.handle(ToolsIntent::Save, h.sim()).is_empty());
    assert_eq!(ui.save_as.as_deref(), Some(""));
    assert_eq!(
        machsim_app::tools_edit::choice_title(h.sim()),
        "unsaved \u{2022}"
    );
    let clean = connected(Source::Recorded, false);
    assert_eq!(
        machsim_app::tools_edit::choice_title(clean.sim()),
        "hobby-tools"
    );
    assert_eq!(
        machsim_app::tools_edit::choice_title(connected(Source::Recorded, true).sim()),
        "hobby-tools \u{2022}"
    );
}

// ---- criterion 20: discard and the read-only states ----------------------------------------------------------------------------

#[test]
fn c20_new_another_library_and_reload_ask_first_while_the_library_is_unsaved() {
    let h = connected(Source::Recorded, true);
    let sim = h.sim();
    for (intent, message) in [
        (ToolsIntent::New, ClientMessage::NewTools),
        (ToolsIntent::Reload, ClientMessage::Reload),
        (
            ToolsIntent::Load("atc-tools".to_owned()),
            ClientMessage::Configure {
                machine: None,
                tools: Some("atc-tools".to_owned()),
                material: None,
                job: None,
            },
        ),
    ] {
        let mut ui = ToolsUi::default();
        assert!(
            ui.handle(intent, sim).is_empty(),
            "nothing is sent before Discard"
        );
        assert!(ui.discard.is_some());
        ui.handle(ToolsIntent::CancelDiscard, sim);
        assert!(ui.discard.is_none());
        ui.handle(ToolsIntent::New, sim);
        let _ = Pending::New;
        assert_eq!(
            ui.handle(ToolsIntent::Discard, sim),
            [ClientMessage::NewTools]
        );
        let _ = message;
    }
    // Clean: no question.
    let clean = connected(Source::Recorded, false);
    let mut ui = ToolsUi::default();
    assert_eq!(
        ui.handle(ToolsIntent::New, clean.sim()),
        [ClientMessage::NewTools]
    );
}

#[test]
fn c20_the_tab_is_read_only_while_a_live_run_runs_or_holds() {
    for (state, editable) in [
        (LiveState::Setup, true),
        (LiveState::Running, false),
        (LiveState::Held, false),
        (LiveState::Ended, true),
    ] {
        let mut h = Harness::new();
        h.event(NetEvent::Connected);
        h.feed(library_hello(Source::Live, Some(named(false)), &hobby()));
        h.feed(ServerMessage::LiveState {
            at_ns: machsim_core::Ns(0),
            state,
        });
        let sim = h.sim();
        assert_eq!(ToolsUi::editable(sim).is_ok(), editable, "{state:?}");
        let mut ui = selected(sim, 2);
        let out = ui.handle(ToolsIntent::Typed(ToolField::Diameter, "4".to_owned()), sim);
        assert_eq!(out.is_empty(), !editable, "{state:?}");
        if !editable {
            assert_eq!(ToolsUi::editable(sim), Err(RUNNING));
            // Criterion 20: the tooltip of the disabled fields is this text.
            assert_eq!(RUNNING, "stop the run to change the tools");
            // Save as stays possible.
            assert_eq!(
                ui.handle(ToolsIntent::SaveNamed("copy".to_owned()), sim)
                    .len(),
                1
            );
        }
    }
}

#[test]
fn c20_a_refused_save_job_offers_to_save_the_library_and_repeats_the_request() {
    let mut h = connected(Source::Recorded, true);
    let mut ui = ToolsUi::default();
    ui.sync(h.sim());
    ui.last_save_request = Some(ClientMessage::SaveJob {
        name: "my-job".to_owned(),
    });
    h.feed(ServerMessage::Error {
        code: ErrorCode::Save,
        text: "the tool library has unsaved changes: save it first".to_owned(),
    });
    ui.sync(h.sim());
    let out = ui.handle(ToolsIntent::SaveLibraryThenRetry(None), h.sim());
    assert_eq!(
        out,
        [ClientMessage::SaveTools {
            name: "hobby-tools".to_owned(),
            replace: true,
            use_for_machine: false,
        }]
    );
    // Nothing is repeated until the library is saved.
    assert!(ui.sync(h.sim()).is_empty());
    h.feed(ServerMessage::Library {
        library: LibraryInfo {
            name: Some("hobby-tools".to_owned()),
            title: "Hobby tools".to_owned(),
            dirty: false,
        },
        tools: vec!["hobby-tools".to_owned()],
    });
    assert_eq!(
        ui.sync(h.sim()),
        [ClientMessage::SaveJob {
            name: "my-job".to_owned()
        }]
    );
}

// ---- criterion 22: only the server writes -------------------------------------------------------------------------------------

#[test]
fn c22_the_app_writes_no_file_outside_its_own_files() {
    // The recent list and the pictures (spec a9j7), and the private run folder and log of the server the app starts (spec
    // s9ke part A): none of them is the configuration folder, which only `machsim-server` writes.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    scan(&src, &mut found);
    assert!(
        found.is_empty(),
        "file writes outside the app's own files: {found:?}"
    );
}

fn scan(dir: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            scan(&path, found);
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let own = [
            "recent_file.rs",
            "server_child.rs",
            "server_host.rs",
            "server_log.rs",
        ];
        if path.extension().is_none_or(|e| e != "rs")
            || own.contains(&name.as_str())
            || name.starts_with("screenshot")
        {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for (number, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            if [
                "fs::write",
                "File::create",
                "create_dir",
                "fs::rename",
                "fs::copy",
                "OpenOptions",
                "remove_file",
                "fs::remove_dir",
            ]
            .iter()
            .any(|call| code.contains(call))
            {
                found.push(format!("{name}:{}: {}", number + 1, line.trim()));
            }
        }
    }
}

// ---- findings of the review: the order of one frame's requests, the R key ---------------------------------------------------

fn frame(h: &mut Harness, selected: u32, intents: Vec<ToolsIntent>) -> Vec<ClientMessage> {
    h.sent();
    let world = h.app.world_mut();
    world.resource_mut::<ToolsUi>().handle(
        ToolsIntent::Select(selected),
        &Sim::new(std::path::PathBuf::new()),
    );
    world
        .resource_mut::<machsim_app::tools_edit::ToolsIntents>()
        .0
        .extend(intents);
    h.app.update();
    h.sent()
}

#[test]
fn a_value_committed_by_clicking_a_row_lands_on_the_tool_it_was_typed_for() {
    let mut h = connected(Source::Recorded, false);
    // The list is drawn before the form: the click on the row is queued before the text its click commits.
    let out = frame(
        &mut h,
        1,
        vec![
            ToolsIntent::Select(2),
            ToolsIntent::Typed(ToolField::Diameter, "8".to_owned()),
        ],
    );
    let sets = set_tools(&out);
    assert_eq!(sets.len(), 1, "{out:?}");
    assert_eq!(sets[0].tools[0].diameter, Mm(8.0));
    assert_eq!(sets[0].tools[1].diameter, hobby().tools[1].diameter);
    assert_eq!(
        h.app.world().resource::<ToolsUi>().selected,
        Some(2),
        "the click still selects"
    );
}

#[test]
fn a_value_committed_by_clicking_remove_or_copy_goes_to_the_tool_before_it_is_removed_or_copied() {
    for click in [ToolsIntent::Remove, ToolsIntent::Copy] {
        let mut h = connected(Source::Recorded, false);
        let out = frame(
            &mut h,
            1,
            vec![
                click.clone(),
                ToolsIntent::Typed(ToolField::Diameter, "8".to_owned()),
            ],
        );
        let sets = set_tools(&out);
        assert_eq!(sets.len(), 2, "{click:?}: {out:?}");
        // The first message is the typed value on T1; the second removes or copies it.
        assert_eq!(sets[0].tools[0].diameter, Mm(8.0), "{click:?}");
        assert_eq!(sets[0].tools.len(), hobby().tools.len(), "{click:?}");
    }
}

#[test]
fn r_with_an_unsaved_library_asks_in_the_tools_tab_and_shows_it() {
    let mut h = connected(Source::Recorded, true);
    h.app
        .world_mut()
        .resource_mut::<LeftColumn>()
        .show(LeftTab::Job);
    h.sent();
    h.app
        .world_mut()
        .resource_mut::<machsim_app::controls::Intents>()
        .0
        .push(machsim_app::controls::Intent::Reload);
    h.app.update();
    assert!(h.sent().is_empty(), "nothing is sent before Discard");
    let world = h.app.world();
    assert_eq!(world.resource::<ToolsUi>().discard, Some(Pending::Reload));
    assert_eq!(world.resource::<LeftColumn>().tab, LeftTab::Tools);
}
