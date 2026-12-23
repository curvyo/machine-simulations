//! Spec a9j7 parts B and C in the app: the start screen's Tools row and drop-down (criterion 32), the Tools tab's machine line and
//! the Save as check box (33), the slot drop-downs and their undo (37), and "Discard changes?" for an unsaved assignment (38).
//! Headless: the model, the pure state and the Tools tab's requests.

use std::path::{Path, PathBuf};

use machsim_app::model::{Sim, Trail};
use machsim_app::net::NetEvent;
use machsim_app::start_machines::{Tag, details_of, rows};
use machsim_app::start_screen::{Choice, StartScreen};
use machsim_app::tools_edit::{Pending, ToolsIntent, ToolsUi};
use machsim_app::tools_fields::ToolField;
use machsim_core::ToolNumber;
use machsim_core::catalog::Catalog;
use machsim_core::changer::{Changer, Slot};
use machsim_core::config::{ToolsFrom, parse_machine, parse_tools_values};
use machsim_core::stream::{
    ChangerInfo, ClientMessage, ControllerId, ControllerInfo, LibraryInfo, LibraryValues,
    MachineToolsInfo, MachineToolsName, ServerMessage, Source,
};

use crate::support::{ALL, Harness, hello};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap()
}

fn library() -> LibraryValues {
    parse_tools_values("atc-tools", &read("config/tools/atc-tools.toml")).unwrap()
}

fn atc_changer() -> Changer {
    parse_machine("atc-router", &read("config/machines/atc-router.toml"))
        .unwrap()
        .changer
}

fn slot(slot: u32, tool: u32) -> Slot {
    Slot {
        slot,
        tool: ToolNumber(tool),
    }
}

fn remembered(tools: Option<&str>, slots: &[Slot], dirty: bool) -> MachineToolsInfo {
    MachineToolsInfo {
        key: "atc-router".to_owned(),
        tools: tools.map(str::to_owned),
        slots: slots.to_vec(),
        slots_dirty: dirty,
        tools_from: None,
    }
}

/// A recorded run on the ATC router with the library `atc-tools` in use.
fn atc_hello(info: Option<MachineToolsInfo>, dirty: bool, slots: &[Slot]) -> ServerMessage {
    let mut message = hello(Source::Recorded, Some(60_000_000_000), &ALL);
    if let ServerMessage::Hello {
        tools,
        library: shown,
        available,
        config,
        changer,
        machine,
        machine_tools,
        ..
    } = &mut message
    {
        tools.clone_from(&library().tools);
        available.tools = vec!["atc-tools".to_owned(), "hobby-tools".to_owned()];
        config.tools = Some("atc-tools".to_owned());
        config.machine = Some("atc-router".to_owned());
        "ATC router".clone_into(&mut machine.name);
        let mut shape = ChangerInfo::from(&atc_changer());
        shape.slots = slots.to_vec();
        *changer = shape;
        *shown = Some(LibraryInfo {
            name: Some("atc-tools".to_owned()),
            title: "ATC tools".to_owned(),
            dirty,
        });
        *machine_tools = info;
    }
    message
}

fn connected(info: Option<MachineToolsInfo>, dirty: bool, slots: &[Slot]) -> Harness {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(atc_hello(info, dirty, slots));
    h
}

fn file_slots() -> Vec<Slot> {
    atc_changer().slots().to_vec()
}

// ---- criterion 33: the machine line and the buttons -------------------------------------------------------------------------

#[test]
fn c33_the_machine_remembered_library_is_folded_from_hello_and_from_the_message() {
    let mut h = connected(
        Some(remembered(None, &file_slots(), false)),
        false,
        &file_slots(),
    );
    assert_eq!(h.sim().machine_tools.as_ref().unwrap().tools, None);
    h.feed(ServerMessage::MachineTools {
        machine_tools: remembered(Some("atc-tools"), &file_slots(), false),
        available: vec![MachineToolsName {
            machine: "atc-router".to_owned(),
            tools: "atc-tools".to_owned(),
        }],
    });
    let sim = h.sim();
    assert_eq!(
        sim.machine_tools.as_ref().unwrap().tools.as_deref(),
        Some("atc-tools")
    );
    assert_eq!(sim.info.as_ref().unwrap().available.machine_tools.len(), 1);
    // A laser's `Hello` has none.
    let mut laser = Harness::new();
    laser.event(NetEvent::Connected);
    laser.feed(hello(Source::Recorded, Some(1_000_000_000), &ALL));
    assert!(laser.sim().machine_tools.is_none());
}

#[test]
fn c33_use_and_forget_are_one_message_each() {
    let h = connected(
        Some(remembered(Some("atc-tools"), &file_slots(), false)),
        false,
        &file_slots(),
    );
    let mut ui = ToolsUi::default();
    assert_eq!(
        ui.handle(ToolsIntent::UseForMachine, h.sim()),
        [ClientMessage::UseTools]
    );
    assert_eq!(
        ui.handle(ToolsIntent::ForgetForMachine, h.sim()),
        [ClientMessage::ForgetTools]
    );
}

#[test]
fn c33_save_as_has_the_check_box_ticked_and_sends_what_it_says() {
    let h = connected(
        Some(remembered(None, &file_slots(), false)),
        true,
        &file_slots(),
    );
    let mut ui = ToolsUi::default();
    assert!(ui.ticked.0, "ticked by default (Frage 9mjm, answer A)");
    ui.handle(ToolsIntent::SaveAs, h.sim());
    let out = ui.handle(ToolsIntent::SaveNamed("my-tools".to_owned()), h.sim());
    assert_eq!(
        out,
        [ClientMessage::SaveTools {
            name: "my-tools".to_owned(),
            replace: false,
            use_for_machine: true,
        }]
    );
    // Unticked: the library alone.
    let mut ui = ToolsUi::default();
    ui.handle(ToolsIntent::SaveAs, h.sim());
    ui.handle(ToolsIntent::Tick(false), h.sim());
    let out = ui.handle(ToolsIntent::SaveNamed("my-tools".to_owned()), h.sim());
    assert!(matches!(
        out.as_slice(),
        [ClientMessage::SaveTools {
            use_for_machine: false,
            ..
        }]
    ));
}

#[test]
fn c33_a_machine_that_cannot_remember_saves_the_library_alone() {
    let h = connected(None, true, &file_slots());
    let mut ui = ToolsUi::default();
    ui.handle(ToolsIntent::SaveAs, h.sim());
    let out = ui.handle(ToolsIntent::SaveNamed("my-tools".to_owned()), h.sim());
    assert!(matches!(
        out.as_slice(),
        [ClientMessage::SaveTools {
            use_for_machine: false,
            ..
        }]
    ));
}

#[test]
fn c33_replace_keeps_the_choice_made_in_the_save_as_row() {
    let h = connected(
        Some(remembered(None, &file_slots(), false)),
        true,
        &file_slots(),
    );
    let mut ui = ToolsUi::default();
    // `hobby-tools` is listed: the name asks "Replace?" first.
    ui.handle(ToolsIntent::SaveAs, h.sim());
    assert!(
        ui.handle(ToolsIntent::SaveNamed("hobby-tools".to_owned()), h.sim())
            .is_empty()
    );
    assert_eq!(ui.replace.as_deref(), Some("hobby-tools"));
    assert_eq!(
        ui.handle(ToolsIntent::ConfirmReplace, h.sim()),
        [ClientMessage::SaveTools {
            name: "hobby-tools".to_owned(),
            replace: true,
            use_for_machine: true,
        }]
    );
}

// ---- criterion 37: the slot drop-downs ----------------------------------------------------------------------------------

#[test]
fn c37_choosing_a_tool_for_a_slot_sends_one_set_slots_with_the_whole_assignment() {
    let h = connected(
        Some(remembered(None, &file_slots(), false)),
        false,
        &file_slots(),
    );
    let mut ui = ToolsUi::default();
    let out = ui.handle(ToolsIntent::Slot(3, 5), h.sim());
    let mut expected = file_slots();
    expected[2] = slot(3, 5);
    assert_eq!(out, [ClientMessage::SetSlots { slots: expected }]);
    // The tool the slot has already changes nothing.
    let mut again = ToolsUi::default();
    assert!(again.handle(ToolsIntent::Slot(3, 3), h.sim()).is_empty());
}

#[test]
fn c37_undo_and_redo_walk_through_slot_and_library_edits_in_the_order_they_were_made() {
    let mut h = connected(
        Some(remembered(None, &file_slots(), false)),
        false,
        &file_slots(),
    );
    let mut ui = ToolsUi::default();
    ui.sync(h.sim());
    ui.handle(ToolsIntent::Select(2), h.sim());
    let wide = ui.handle(
        ToolsIntent::Typed(ToolField::Diameter, "4".to_owned()),
        h.sim(),
    );
    assert!(matches!(wide.as_slice(), [ClientMessage::SetTools { .. }]));
    let moved = ui.handle(ToolsIntent::Slot(3, 5), h.sim());
    assert!(matches!(moved.as_slice(), [ClientMessage::SetSlots { .. }]));
    // Undo takes the slot back first, then the diameter.
    let first = ui.handle(ToolsIntent::Undo, h.sim());
    assert_eq!(
        first,
        [ClientMessage::SetSlots {
            slots: file_slots()
        }]
    );
    let second = ui.handle(ToolsIntent::Undo, h.sim());
    assert!(
        matches!(second.as_slice(), [ClientMessage::SetTools { library }] if library.tools[1].diameter.0 == 3.0),
        "{second:?}"
    );
    // Redo goes forward again, the diameter first.
    let redo = ui.handle(ToolsIntent::Redo, h.sim());
    assert!(matches!(redo.as_slice(), [ClientMessage::SetTools { .. }]));
    let redo = ui.handle(ToolsIntent::Redo, h.sim());
    let mut expected = file_slots();
    expected[2] = slot(3, 5);
    assert_eq!(redo, [ClientMessage::SetSlots { slots: expected }]);
    // A refused `SetSlots` is taken back from the history.
    h.feed(ServerMessage::Error {
        code: machsim_core::stream::ErrorCode::Tools,
        text: "slot 9: the magazine has 6 slots".to_owned(),
    });
    ui.sync(h.sim());
}

#[test]
fn c37_a_slot_edit_is_refused_while_a_live_run_runs() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    let mut message = atc_hello(
        Some(remembered(None, &file_slots(), false)),
        false,
        &file_slots(),
    );
    if let ServerMessage::Hello { source, live, .. } = &mut message {
        *source = Source::Live;
        *live = Some(machsim_core::stream::LiveState::Running);
    }
    h.feed(message);
    let mut ui = ToolsUi::default();
    assert!(ui.handle(ToolsIntent::Slot(3, 5), h.sim()).is_empty());
}

// ---- criterion 38: an unsaved assignment asks "Discard changes?" ---------------------------------------------------------

#[test]
fn c38_an_unsaved_assignment_asks_before_the_files_are_read_again() {
    let mut changed = file_slots();
    changed[2] = slot(3, 5);
    let h = connected(Some(remembered(None, &file_slots(), true)), false, &changed);
    assert!(h.sim().slots_dirty() && h.sim().tools_dirty() && !h.sim().library_dirty());
    let mut ui = ToolsUi::default();
    assert!(ui.handle(ToolsIntent::Reload, h.sim()).is_empty());
    assert_eq!(ui.discard, Some(Pending::Reload));
    // A clean assignment asks nothing.
    let clean = connected(
        Some(remembered(None, &file_slots(), false)),
        false,
        &file_slots(),
    );
    let mut ui = ToolsUi::default();
    assert_eq!(
        ui.handle(ToolsIntent::Reload, clean.sim()),
        [ClientMessage::Reload]
    );
}

// ---- criterion 32: the start screen ---------------------------------------------------------------------------------------

const LONGMILL: &str = "db:sienci-longmill-mk2-30x30";
const FALCON: &str = "db:creality-falcon2-22w";

fn start_sim() -> Sim {
    start_sim_with(vec![
        MachineToolsName {
            machine: LONGMILL.to_owned(),
            tools: "my-tools".to_owned(),
        },
        MachineToolsName {
            machine: FALCON.to_owned(),
            tools: "my-tools".to_owned(),
        },
        MachineToolsName {
            machine: "hobby-router".to_owned(),
            tools: "hobby-tools".to_owned(),
        },
    ])
}

fn start_sim_with(listed: Vec<MachineToolsName>) -> Sim {
    start_sim_in_use(listed, None)
}

/// The start screen's model while a run uses `in_use` (a library and where it comes from; none for the built-in tools).
fn start_sim_in_use(listed: Vec<MachineToolsName>, in_use: Option<(&str, ToolsFrom)>) -> Sim {
    let ServerMessage::Catalog { snapshot, entries } = Catalog::load().unwrap().message().unwrap()
    else {
        panic!()
    };
    let wanted = [LONGMILL, FALCON, "db:sienci-altmill-4x8"];
    let catalog = ServerMessage::Catalog {
        snapshot,
        entries: entries
            .into_iter()
            .filter(|entry| wanted.contains(&entry.id.as_str()))
            .collect(),
    };
    let mut message = hello(Source::None, None, &[]);
    if let ServerMessage::Hello {
        available,
        controllers,
        config,
        machine_tools,
        ..
    } = &mut message
    {
        if let Some((name, from)) = in_use {
            config.tools = Some(name.to_owned());
            *machine_tools = Some(MachineToolsInfo {
                key: "generic-3axis".to_owned(),
                tools: None,
                slots: Vec::new(),
                slots_dirty: false,
                tools_from: Some(from),
            });
        }
        available.machines = ["atc-router", "hobby-router"].map(String::from).to_vec();
        available.tools = ["atc-tools", "hobby-tools", "my-tools"]
            .map(String::from)
            .to_vec();
        available.machine_tools = listed;
        *controllers = ControllerId::ALL
            .into_iter()
            .map(|id| ControllerInfo::of(id, Ok(())))
            .collect();
    }
    let mut sim = Sim::new(PathBuf::from("/run/test/machsim.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    sim.apply(NetEvent::Message(message), &mut trail);
    sim.apply(NetEvent::Message(catalog), &mut trail);
    sim
}

fn tools_row(sim: &Sim, id: &str, machine: Option<&str>) -> Option<(String, Tag)> {
    let row = rows(sim).into_iter().find(|row| row.id == id)?;
    details_of(&row, machine, sim)
        .rows
        .into_iter()
        .find(|detail| detail.label == "Tools")
        .map(|detail| (detail.value, detail.tag))
}

#[test]
fn c32_the_details_show_the_library_the_machine_remembers_with_the_tag_saved() {
    let sim = start_sim();
    assert_eq!(
        tools_row(&sim, "hobby-router", Some("hobby-router")),
        Some(("hobby-tools".to_owned(), Tag::Saved))
    );
    assert_eq!(
        tools_row(&sim, LONGMILL, Some(LONGMILL)),
        Some(("my-tools".to_owned(), Tag::Saved))
    );
    // No memory, no row; a laser shows none even when the server lists one.
    assert_eq!(tools_row(&sim, "atc-router", Some("atc-router")), None);
    assert_eq!(tools_row(&sim, FALCON, Some(FALCON)), None);
}

#[test]
fn c32_a_combination_shares_the_memory_of_its_entry() {
    use machsim_app::start_tools::memory_name;
    // The snapshot's only entry with variants is a laser, which remembers nothing: the rule is the key of the machine's file.
    assert_eq!(memory_name("db:some-mill--short--long"), "db:some-mill");
    assert_eq!(memory_name("db:some-mill"), "db:some-mill");
    assert_eq!(memory_name("hobby-router"), "hobby-router");
}

fn open_of(screen: &mut StartScreen, sim: &Sim) -> ClientMessage {
    screen.choose(Choice::Recording, sim);
    screen.choose_file("3axis-lines.events.txt.gz");
    screen.open_message(sim).unwrap()
}

#[test]
fn c32_open_carries_a_library_only_when_one_was_picked_and_the_pick_goes_with_the_machine() {
    let sim = start_sim();
    let mut screen = StartScreen::default();
    screen.select_machine("hobby-router", &sim);
    let ClientMessage::Open { tools, .. } = open_of(&mut screen, &sim) else {
        panic!()
    };
    assert_eq!(tools, None);
    screen.tools_pick = Some("my-tools".to_owned());
    let ClientMessage::Open { tools, .. } = open_of(&mut screen, &sim) else {
        panic!()
    };
    assert_eq!(tools.as_deref(), Some("my-tools"));
    // Choosing another machine returns the drop-down to the machine's own.
    screen.select_machine("atc-router", &sim);
    assert_eq!(screen.tools_pick, None);
}

fn shown_for(sim: &Sim, id: &str, pick: Option<&str>) -> String {
    let row = rows(sim).into_iter().find(|row| row.id == id).unwrap();
    machsim_app::start_tools::shown(&row, Some(id), sim, pick)
}

#[test]
fn c32_a_flag_or_job_library_stays_in_the_drop_down_over_the_memory_of_the_machine() {
    // The server keeps a library a flag, a scenario or the job named whatever machine is opened (criterion 26).
    for from in [ToolsFrom::Flag, ToolsFrom::Job] {
        let sim = start_sim_in_use(listed(), Some(("atc-tools", from)));
        assert_eq!(
            shown_for(&sim, "hobby-router", None),
            "atc-tools",
            "{from:?}"
        );
        // The details still say what the machine remembers, as `saved`.
        assert_eq!(
            tools_row(&sim, "hobby-router", Some("hobby-router")),
            Some(("hobby-tools".to_owned(), Tag::Saved))
        );
        assert_eq!(
            shown_for(&sim, "hobby-router", Some("my-tools")),
            "my-tools"
        );
    }
    // A library that was chosen or came from a memory gives way to the memory of the machine opened.
    for from in [ToolsFrom::Chosen, ToolsFrom::Memory] {
        let sim = start_sim_in_use(listed(), Some(("atc-tools", from)));
        assert_eq!(
            shown_for(&sim, "hobby-router", None),
            "hobby-tools",
            "{from:?}"
        );
    }
}

#[test]
fn c32_a_remembered_library_that_is_not_in_tools_is_not_offered() {
    let sim = start_sim_with(vec![MachineToolsName {
        machine: "hobby-router".to_owned(),
        tools: "gone".to_owned(),
    }]);
    assert_eq!(tools_row(&sim, "hobby-router", Some("hobby-router")), None);
    assert_eq!(shown_for(&sim, "hobby-router", None), "none (built-in)");
}

fn listed() -> Vec<MachineToolsName> {
    vec![MachineToolsName {
        machine: "hobby-router".to_owned(),
        tools: "hobby-tools".to_owned(),
    }]
}
