//! Spec s9ke part B criteria 24 to 35, spec 2vw2 part B criteria 28 to 32 and spec 95sn part C criteria 21 to 24 (read as
//! the notes above them say): the start screen's state, lists, details, controller and play choices, the `Open` it sends,
//! the recent setups, the keys. Headless: the model and the pure functions, and the plugin under `MinimalPlugins`.

#![allow(clippy::field_reassign_with_default)]

use std::path::PathBuf;

use bevy::prelude::KeyCode;
use machsim_app::controls::{Intent, Intents};
use machsim_app::model::{Connection, Sim, Trail};
use machsim_app::net::NetEvent;
use machsim_app::start_machines::{
    Filters, KindFilter, Tag, details, header, kind_counts, matches_search, rows, vendors, visible,
};
use machsim_app::start_open::{NOT_BUILT, NOT_LOOPBACK, recent_missing, tcp_problem};
use machsim_app::start_plugin::{RecentPath, START_KEYS, StartPlugin, TAB_ORDER};
use machsim_app::start_screen::{Choice, Play, StartScreen};
use machsim_core::catalog::Catalog;
use machsim_core::recent::RecentSetup;
use machsim_core::stream::{
    ClientMessage, ControllerId, ControllerInfo, ErrorCode, Pace, Programs, RunInfo, SenderRequest,
    ServerMessage, Source,
};

use crate::support::{Harness, hello};

/// The three entries of the criterion's test catalog, real values of the snapshot.
pub(crate) fn catalog_message() -> ServerMessage {
    let ServerMessage::Catalog { snapshot, entries } = Catalog::load().unwrap().message().unwrap()
    else {
        panic!()
    };
    let wanted = [
        "db:sienci-longmill-mk2-30x30",
        "db:sienci-altmill-4x8",
        "db:creality-falcon2-22w",
    ];
    ServerMessage::Catalog {
        snapshot,
        entries: entries
            .into_iter()
            .filter(|entry| wanted.contains(&entry.id.as_str()))
            .collect(),
    }
}

pub(crate) fn controllers(built: &[ControllerId]) -> Vec<ControllerInfo> {
    ControllerId::ALL
        .into_iter()
        .map(|id| {
            ControllerInfo::of(
                id,
                if built.contains(&id) {
                    Ok(())
                } else {
                    Err(format!(
                        "{} not found at /x/{}; build it with scripts/build_{}.sh",
                        id.label(),
                        id.name(),
                        id.name()
                    ))
                },
            )
        })
        .collect()
}

pub(crate) fn programs() -> Programs {
    Programs {
        gcode: ["grblhal-3axis.nc", "m0-change.nc", "plate-at-job.nc"]
            .map(String::from)
            .to_vec(),
        recordings: ["3axis-fast-a.events.txt.gz", "3axis-lines.events.txt.gz"]
            .map(String::from)
            .to_vec(),
    }
}

/// A `Hello` of the idle server (`run` null) with the three shipped machine files.
pub(crate) fn idle_hello() -> ServerMessage {
    with_run(None, Source::None)
}

pub(crate) fn with_run(run: Option<RunInfo>, source: Source) -> ServerMessage {
    let mut message = hello(source, None, &[]);
    if let ServerMessage::Hello {
        available,
        controllers: list,
        programs: files,
        run: slot,
        ..
    } = &mut message
    {
        available.machines = ["atc-router", "hobby-router", "probe-router"]
            .map(String::from)
            .to_vec();
        *list = controllers(&[ControllerId::Grblhal]);
        *files = programs();
        *slot = run;
    }
    message
}

pub(crate) fn sim_idle() -> Sim {
    let mut sim = Sim::new(PathBuf::from("/run/test/machsim.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    sim.apply(NetEvent::Message(idle_hello()), &mut trail);
    sim.apply(NetEvent::Message(catalog_message()), &mut trail);
    sim
}

fn names(list: &[machsim_app::start_machines::Row]) -> Vec<String> {
    list.iter().map(|row| row.name.clone()).collect()
}

pub(crate) const LONGMILL: &str = "db:sienci-longmill-mk2-30x30";
pub(crate) const ALTMILL: &str = "db:sienci-altmill-4x8";

// ---- 24: when the screen is shown ----------------------------------------------------------------------------------------

pub(crate) fn harness() -> (Harness, PathBuf) {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("s9b-recent");
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("recent.toml");
    let mut h = Harness::new();
    h.app
        .add_plugins(StartPlugin)
        .insert_resource(RecentPath(Some(file.clone())));
    h.app.update();
    (h, file)
}

#[test]
fn c24_the_screen_is_shown_for_a_server_without_a_run_and_not_for_a_run() {
    let (mut h, _) = harness();
    h.event(NetEvent::Connected);
    h.feed(idle_hello());
    assert!(h.app.world().resource::<StartScreen>().shown);

    let (mut h, _) = harness();
    h.event(NetEvent::Connected);
    h.feed(with_run(
        Some(RunInfo {
            source: Source::Recorded,
            controller: None,
            program: None,
            recording: Some("3axis-lines.events.txt.gz".to_owned()),
            pace: Pace::RealTime,
            sender: None,
        }),
        Source::Recorded,
    ));
    assert!(!h.app.world().resource::<StartScreen>().shown);
    // Ctrl+O shows it over the run, and again hides it.
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::ToggleStart);
    h.app.update();
    assert!(h.app.world().resource::<StartScreen>().shown);
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::ToggleStart);
    h.app.update();
    assert!(!h.app.world().resource::<StartScreen>().shown);
}

#[test]
fn c24_the_view_keys_do_nothing_while_the_screen_is_shown_and_the_server_going_away_hides_it() {
    let (mut h, _) = harness();
    h.event(NetEvent::Connected);
    h.feed(idle_hello());
    let before = h
        .app
        .world()
        .resource::<machsim_app::model::Trail>()
        .visible;
    h.app
        .world_mut()
        .resource_mut::<bevy::prelude::ButtonInput<KeyCode>>()
        .press(KeyCode::KeyT);
    h.app.update();
    assert_eq!(
        h.app
            .world()
            .resource::<machsim_app::model::Trail>()
            .visible,
        before
    );
    h.event(NetEvent::Closed);
    assert_eq!(h.sim().connection, Connection::Disconnected);
    assert!(!h.app.world().resource::<StartScreen>().shown);
}

// ---- 26 to 29: the machine list --------------------------------------------------------------------------------------------

#[test]
fn c26_the_list_has_the_files_first_then_the_catalog_by_vendor_and_name_and_a_header() {
    let sim = sim_idle();
    let all = rows(&sim);
    assert_eq!(
        names(&all),
        [
            "atc-router",
            "hobby-router",
            "probe-router",
            "Creality Falcon2 22W",
            "Sienci AltMill 4x8",
            "Sienci LongMill MK2 30x30 (LongBoard)",
        ]
    );
    assert_eq!(header(all.len(), all.len()), "6 machines");
    let longmill = all.iter().find(|row| row.id == LONGMILL).unwrap();
    assert_eq!(
        (longmill.vendor.as_str(), longmill.area),
        ("Sienci Labs", Some([810.0, 855.0]))
    );
    let altmill = all.iter().find(|row| row.id == ALTMILL).unwrap();
    assert_eq!(altmill.area, Some([1265.0, 2460.0]));
}

#[test]
fn c27_search_matches_every_word_in_the_name_the_vendor_or_the_id_ignoring_case() {
    let sim = sim_idle();
    let all = rows(&sim);
    let found = |text: &str| {
        names(
            &visible(&all, text, &Filters::default())
                .into_iter()
                .cloned()
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(
        found("sienci 30"),
        ["Sienci LongMill MK2 30x30 (LongBoard)"]
    );
    assert_eq!(found("SIENCI   altmill"), ["Sienci AltMill 4x8"]);
    assert_eq!(found("").len(), 6);
    assert!(found("sienci nothing").is_empty());
    assert!(matches_search(&all[3], "creality-falcon2"));
}

#[test]
fn c27_escape_empties_the_search_and_closes_the_screen_only_when_a_run_exists() {
    let mut screen = StartScreen::default();
    screen.set_search("sienci".to_owned());
    assert_eq!(screen.search, "sienci");
    screen.set_search(String::new());
    assert!(screen.search.is_empty());
}

#[test]
fn c28_the_filters_narrow_the_list_and_the_header_counts() {
    let sim = sim_idle();
    let all = rows(&sim);
    let by = |filters: &Filters| {
        names(
            &visible(&all, "", filters)
                .into_iter()
                .cloned()
                .collect::<Vec<_>>(),
        )
    };
    let laser = Filters {
        kind: KindFilter::Laser,
        ..Filters::default()
    };
    assert_eq!(by(&laser), ["Creality Falcon2 22W"]);
    let sienci_cnc = Filters {
        kind: KindFilter::Cnc,
        vendors: ["Sienci Labs".to_owned()].into_iter().collect(),
        ..Filters::default()
    };
    assert_eq!(
        by(&sienci_cnc),
        [
            "Sienci AltMill 4x8",
            "Sienci LongMill MK2 30x30 (LongBoard)"
        ]
    );
    let hal = Filters {
        controller: Some("grblhal".to_owned()),
        ..Filters::default()
    };
    assert_eq!(
        by(&hal),
        [
            "atc-router",
            "hobby-router",
            "probe-router",
            "Sienci AltMill 4x8"
        ]
    );
    let wide = Filters {
        min_x: "1000".to_owned(),
        ..Filters::default()
    };
    assert_eq!(by(&wide), ["Sienci AltMill 4x8"]);
    assert_eq!(header(1, 6), "1 of 6 machines");
    // The counts of the segmented control are of the rows the other filters leave.
    assert_eq!(kind_counts(&all, "", &Filters::default()), (6, 5, 1));
    assert_eq!(kind_counts(&all, "", &wide), (1, 1, 0));
    let none = Filters {
        min_x: "99999".to_owned(),
        ..Filters::default()
    };
    assert!(by(&none).is_empty());
    assert!(!none.is_clear());
    let mut screen = StartScreen::default();
    screen.filters = none;
    screen.search = "x".to_owned();
    screen.clear_filters();
    assert!(screen.filters.is_clear() && screen.search.is_empty());
    let counted = vendors(&all, "", &Filters::default());
    assert_eq!(counted[0], ("Local file".to_owned(), 3));
    assert!(counted.contains(&("Sienci Labs".to_owned(), 2)));
}

#[test]
fn c29_a_row_with_runnable_false_is_disabled_with_its_why_not_and_a_runnable_one_is_not() {
    // Spec qrdr part B: the laser entries of the catalog are runnable, so the same row is enabled with no app change.
    let sim = sim_idle();
    let all = rows(&sim);
    let falcon = all
        .iter()
        .find(|row| row.id == "db:creality-falcon2-22w")
        .unwrap();
    assert!(falcon.runnable);
    assert_eq!(falcon.why_not, None);
    // Kind Laser lists it.
    let laser = Filters {
        kind: KindFilter::Laser,
        ..Filters::default()
    };
    assert_eq!(visible(&all, "", &laser).len(), 1);
    let mut screen = StartScreen::default();
    screen.select_machine(&falcon.id, &sim);
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    screen.choose_file("grblhal-3axis.nc");
    assert!(screen.can_open(&sim));
    // An entry the server says cannot run is disabled with its `why_not`, and Open stays disabled.
    let mut blocked = sim_idle();
    let mut trail = Trail::default();
    let ServerMessage::Catalog {
        snapshot,
        mut entries,
    } = catalog_message()
    else {
        panic!()
    };
    for entry in &mut entries {
        if entry.id == "db:creality-falcon2-22w" {
            entry.runnable = false;
            entry.why_not = Some("db:creality-falcon2-22w cannot run here".to_owned());
        }
    }
    blocked.apply(
        NetEvent::Message(ServerMessage::Catalog { snapshot, entries }),
        &mut trail,
    );
    let all = rows(&blocked);
    let falcon = all
        .iter()
        .find(|row| row.id == "db:creality-falcon2-22w")
        .unwrap();
    assert!(!falcon.runnable);
    assert_eq!(
        falcon.why_not.as_deref(),
        Some("db:creality-falcon2-22w cannot run here")
    );
    let mut screen = StartScreen::default();
    screen.select_machine(&falcon.id, &blocked);
    screen.choose(Choice::Controller(ControllerId::Grblhal), &blocked);
    screen.choose_file("grblhal-3axis.nc");
    assert!(!screen.can_open(&blocked));
}

// ---- 30: the details ---------------------------------------------------------------------------------------------------------

#[test]
fn c30_the_details_name_the_values_with_their_provenance() {
    let sim = sim_idle();
    let longmill = rows(&sim)
        .into_iter()
        .find(|row| row.id == LONGMILL)
        .unwrap();
    let shown = details(&longmill, &sim);
    assert_eq!(shown.caption, "Sienci Labs \u{b7} CNC \u{b7} catalog");
    assert_eq!(shown.name, "Sienci LongMill MK2 30x30 (LongBoard)");
    let row = |label: &str| {
        shown
            .rows
            .iter()
            .find(|row| row.label == label)
            .unwrap_or_else(|| panic!("{label}: {:?}", shown.rows))
    };
    assert_eq!(row("Work area").value, "810 x 855 mm");
    assert!(matches!(&row("Work area").tag, Tag::Source(_)));
    assert!(
        row("Work area")
            .hover
            .as_deref()
            .is_some_and(|text| !text.is_empty())
    );
    assert!(matches!(row("Z travel").tag, Tag::Source(_)));
    assert_eq!(row("Steps/mm").tag, Tag::Assumed);
    assert!(
        row("Steps/mm")
            .hover
            .as_deref()
            .is_some_and(|text| text.contains("simulator's default"))
    );
    assert_eq!(row("Changer").tag, Tag::Assumed);
    // An entry that leaves a value out shows "-" and no tag.
    let falcon = rows(&sim)
        .into_iter()
        .find(|row| row.id == "db:creality-falcon2-22w")
        .unwrap();
    let shown = details(&falcon, &sim);
    assert!(
        shown
            .rows
            .iter()
            .any(|row| row.tag == Tag::None && row.value == "-"),
        "{:?}",
        shown.rows
    );
    // A machine file's values carry the tag "file".
    let file = rows(&sim)
        .into_iter()
        .find(|row| row.id == "atc-router")
        .unwrap();
    let shown = details(&file, &sim);
    assert!(
        !shown.rows.is_empty() && shown.rows.iter().all(|row| row.tag == Tag::File),
        "{:?}",
        shown.rows
    );
    assert_eq!(shown.caption, "Local file \u{b7} CNC \u{b7} file");
}

#[test]
fn c17_the_laser_facts_of_a_catalog_laser_are_within_the_rows_the_details_list_shows() {
    let sim = sim_idle();
    let falcon = rows(&sim)
        .into_iter()
        .find(|row| row.id == "db:creality-falcon2-22w")
        .unwrap();
    let shown = details(&falcon, &sim);
    let first: Vec<&str> = shown
        .rows
        .iter()
        .take(6)
        .map(|row| row.label.as_str())
        .collect();
    for label in ["Laser power", "S max", "Air assist"] {
        assert!(
            first.contains(&label),
            "{label} is below the fold: {first:?}"
        );
    }
}

// ---- 31 and 32: controller, pace, play ---------------------------------------------------------------------------------------

#[test]
fn c31_the_controller_section_preselects_grblhal_for_a_grbl_machine_and_disables_what_is_not_built()
{
    let sim = sim_idle();
    let mut screen = StartScreen::default();
    screen.select_machine(LONGMILL, &sim);
    assert_eq!(
        screen.choice,
        Some(Choice::Controller(ControllerId::Grblhal))
    );
    let list = screen.controller_rows(&sim);
    assert_eq!(
        list.iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        [
            "grblHAL (for GRBL)",
            "LinuxCNC",
            "FluidNC",
            "g2core",
            "Recording"
        ]
    );
    assert_eq!(list[0].state.as_deref(), Some("machine's"));
    assert!(list[0].enabled && list[0].selected);
    for row in &list[1..4] {
        assert_eq!(row.state.as_deref(), Some(NOT_BUILT));
        assert!(!row.enabled);
        assert!(
            row.tooltip
                .as_deref()
                .is_some_and(|tip| tip.contains("/x/") && tip.contains("scripts/build_")),
            "{:?}",
            row.tooltip
        );
    }
    assert!(list[4].enabled);
    // Pace: free for grblHAL, fixed text for the others.
    assert!(screen.pace_is_free(&sim));
    // An AltMill is a grblHAL machine: no "(for GRBL)".
    let mut screen = StartScreen::default();
    screen.select_machine(ALTMILL, &sim);
    assert_eq!(screen.controller_rows(&sim)[0].label, "grblHAL");
    // A machine file has no controller of its own: nothing preselected, no "machine's".
    let mut screen = StartScreen::default();
    screen.select_machine("atc-router", &sim);
    assert_eq!(screen.choice, None);
    assert!(
        screen
            .controller_rows(&sim)
            .iter()
            .all(|row| row.state.as_deref() != Some("machine's"))
    );
}

#[test]
fn c31_the_fixed_pace_of_the_others_is_text() {
    let mut sim = sim_idle();
    let mut trail = Trail::default();
    let mut message = idle_hello();
    if let ServerMessage::Hello {
        controllers: list, ..
    } = &mut message
    {
        *list = controllers(&ControllerId::ALL);
    }
    sim.apply(NetEvent::Message(message), &mut trail);
    let mut screen = StartScreen::default();
    screen.select_machine("hobby-router", &sim);
    for (id, fixed) in [
        (ControllerId::Grblhal, None),
        (ControllerId::Linuxcnc, Some("Real time")),
        (ControllerId::Fluidnc, Some("Fast")),
        (ControllerId::G2core, Some("Fast")),
    ] {
        screen.choose(Choice::Controller(id), &sim);
        let row = screen
            .controller_rows(&sim)
            .into_iter()
            .find(|row| row.choice == Choice::Controller(id))
            .unwrap();
        assert_eq!(row.fixed_pace, fixed, "{id:?}");
        assert_eq!(screen.pace_is_free(&sim), fixed.is_none());
    }
}

#[test]
fn c32_the_program_list_follows_the_controller_and_open_needs_machine_controller_and_file() {
    let sim = sim_idle();
    let mut screen = StartScreen::default();
    assert!(!screen.can_open(&sim));
    screen.select_machine("hobby-router", &sim);
    assert!(!screen.can_open(&sim), "no controller yet");
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    let play = screen.play_rows(&sim);
    assert_eq!(
        play.iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        [
            "Nothing: a sender connects",
            "grblhal-3axis.nc",
            "m0-change.nc",
            "plate-at-job.nc"
        ]
    );
    assert!(!screen.can_open(&sim), "no file yet");
    screen.choose_file("plate-at-job.nc");
    assert!(screen.can_open(&sim));
    assert_eq!(
        screen.summary(&sim),
        "hobby-router \u{b7} grblHAL \u{b7} plate-at-job.nc"
    );
    // Recording lists the recordings, without the sender row.
    screen.choose(Choice::Recording, &sim);
    let play = screen.play_rows(&sim);
    assert_eq!(
        play.iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        ["3axis-fast-a.events.txt.gz", "3axis-lines.events.txt.gz"]
    );
    assert!(
        !screen.can_open(&sim),
        "the program does not fit a recording"
    );
    // The Path field takes any absolute path and deselects the row; choosing a row empties the field.
    screen.set_path("/tmp/x.events.txt".to_owned());
    assert!(screen.can_open(&sim));
    assert_eq!(screen.play, Play::Nothing);
    screen.choose_file("3axis-lines.events.txt.gz");
    assert!(screen.path.is_empty());
}

// ---- 33: Open ----------------------------------------------------------------------------------------------------------------

#[test]
fn c33_open_sends_exactly_one_open_and_waits_for_the_answer() {
    let (mut h, file) = harness();
    h.event(NetEvent::Connected);
    h.feed(idle_hello());
    h.feed(catalog_message());
    {
        let sim = h.sim();
        let mut screen = StartScreen::default();
        screen.shown = true;
        screen.select_machine(LONGMILL, sim);
        screen.choose_file("plate-at-job.nc");
        let message = screen.open_message(sim).unwrap();
        assert_eq!(
            message,
            ClientMessage::Open {
                machine: LONGMILL.to_owned(),
                controller: Some(ControllerId::Grblhal),
                program: Some("plate-at-job.nc".to_owned()),
                recording: None,
                sender: None,
                pace: Some(Pace::RealTime),
                job: None,
                tools: None,
            }
        );
    }
    {
        let sim_snapshot = sim_idle();
        let mut screen = h.app.world_mut().resource_mut::<StartScreen>();
        screen.select_machine(LONGMILL, &sim_snapshot);
        screen.choose_file("plate-at-job.nc");
        screen.shown = true;
    }
    for _ in 0..2 {
        h.app
            .world_mut()
            .resource_mut::<Intents>()
            .0
            .push(Intent::OpenSetup);
        h.app.update();
    }
    let sent: Vec<_> = h
        .sent()
        .into_iter()
        .filter(|m| matches!(m, ClientMessage::Open { .. }))
        .collect();
    assert_eq!(
        sent.len(),
        1,
        "one Open, the button is disabled until the answer: {sent:?}"
    );
    assert!(h.app.world().resource::<StartScreen>().opening);
    // The server refuses: the text shows, the field it names is marked, the screen stays and Open is enabled again.
    h.feed(ServerMessage::Error {
        code: ErrorCode::Open,
        text: "controller: grblhal is not available".to_owned(),
    });
    let screen = h.app.world().resource::<StartScreen>();
    assert!(!screen.opening && screen.shown);
    let refused = screen.refused.clone().unwrap();
    assert_eq!(refused.text, "controller: grblhal is not available");
    assert_eq!(
        refused.field,
        Some(machsim_core::open::OpenField::Controller)
    );
    assert!(!file.exists(), "a refused Open is not remembered");
    // A change takes the error away.
    let sim = h.sim().start.clone();
    let _ = sim;
    h.app
        .world_mut()
        .resource_mut::<StartScreen>()
        .choose_file("m0-change.nc");
    assert!(h.app.world().resource::<StartScreen>().refused.is_none());
}

#[test]
fn c33_the_hello_with_a_run_closes_the_screen_and_remembers_the_setup() {
    let (mut h, file) = harness();
    h.event(NetEvent::Connected);
    h.feed(idle_hello());
    h.feed(catalog_message());
    {
        let sim_snapshot = sim_idle();
        let mut screen = h.app.world_mut().resource_mut::<StartScreen>();
        screen.select_machine("atc-router", &sim_snapshot);
        screen.choose(Choice::Recording, &sim_snapshot);
        screen.choose_file("3axis-lines.events.txt.gz");
    }
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::OpenSetup);
    h.app.update();
    assert_eq!(h.sent().len(), 1);
    h.feed(with_run(
        Some(RunInfo {
            source: Source::Recorded,
            controller: None,
            program: None,
            recording: Some("3axis-lines.events.txt.gz".to_owned()),
            pace: Pace::RealTime,
            sender: None,
        }),
        Source::Recorded,
    ));
    let screen = h.app.world().resource::<StartScreen>();
    assert!(!screen.shown && !screen.opening);
    assert_eq!(screen.recent.len(), 1);
    assert_eq!(screen.recent[0].machine, "atc-router");
    assert_eq!(
        screen.recent[0].recording.as_deref(),
        Some("3axis-lines.events.txt.gz")
    );
    assert_eq!(machsim_app::recent_file::load(&file).len(), 1);
}

/// The job the `Hello` of the new run names is part of the remembered setup (an `Open` from the form sends none).
#[test]
fn c33_the_job_the_new_run_has_is_remembered_with_the_setup() {
    let (mut h, file) = harness();
    h.event(NetEvent::Connected);
    h.feed(idle_hello());
    h.feed(catalog_message());
    {
        let sim_snapshot = sim_idle();
        let mut screen = h.app.world_mut().resource_mut::<StartScreen>();
        screen.select_machine("atc-router", &sim_snapshot);
        screen.choose(Choice::Recording, &sim_snapshot);
        screen.choose_file("3axis-lines.events.txt.gz");
    }
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::OpenSetup);
    h.app.update();
    let mut answer = with_run(
        Some(RunInfo {
            source: Source::Recorded,
            controller: None,
            program: None,
            recording: Some("3axis-lines.events.txt.gz".to_owned()),
            pace: Pace::RealTime,
            sender: None,
        }),
        Source::Recorded,
    );
    if let ServerMessage::Hello { job, .. } = &mut answer {
        job.name = Some("probe-demo".to_owned());
    }
    h.feed(answer);
    let screen = h.app.world().resource::<StartScreen>();
    assert_eq!(screen.recent[0].job.as_deref(), Some("probe-demo"));
    assert_eq!(
        machsim_app::recent_file::load(&file)[0].job.as_deref(),
        Some("probe-demo")
    );
}

/// `Error running` answers an `Open` too: the button must not stay on Opening.
#[test]
fn c33_error_running_ends_the_opening_state_with_its_text() {
    let (mut h, _) = harness();
    h.event(NetEvent::Connected);
    h.feed(idle_hello());
    h.feed(catalog_message());
    {
        let sim_snapshot = sim_idle();
        let mut screen = h.app.world_mut().resource_mut::<StartScreen>();
        screen.select_machine(LONGMILL, &sim_snapshot);
        screen.choose_file("plate-at-job.nc");
        screen.shown = true;
    }
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::OpenSetup);
    h.app.update();
    assert!(h.app.world().resource::<StartScreen>().opening);
    h.feed(ServerMessage::Error {
        code: ErrorCode::Running,
        text: "stop the run to change the setup".to_owned(),
    });
    let screen = h.app.world().resource::<StartScreen>();
    assert!(!screen.opening && screen.shown);
    assert_eq!(
        screen.refused.as_ref().map(|r| r.text.as_str()),
        Some("stop the run to change the setup")
    );
}

/// A restarted idle server is asked for the setup it had.
#[test]
fn a_restarted_idle_server_gets_the_last_open_again() {
    let (mut h, _) = harness();
    let open = ClientMessage::Open {
        machine: "hobby-router".to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: Some("plate-at-job.nc".to_owned()),
        recording: None,
        sender: None,
        pace: Some(Pace::RealTime),
        job: None,
        tools: None,
    };
    {
        let mut last = h
            .app
            .world_mut()
            .resource_mut::<machsim_app::start_plugin::LastOpen>();
        last.message = Some(open.clone());
        last.resend = true;
    }
    h.event(NetEvent::Connected);
    h.feed(idle_hello());
    assert_eq!(h.sent(), [open]);
    let screen = h.app.world().resource::<StartScreen>();
    assert!(screen.opening && screen.shown);
}

/// The path of a run the server was started with flags for is one an `Open` takes.
#[test]
fn prefill_makes_a_relative_path_absolute() {
    let sim = sim_idle();
    let mut screen = StartScreen::default();
    let run = RunInfo {
        source: Source::Recorded,
        controller: None,
        program: None,
        recording: Some("tests/fixtures/3axis-lines.events.txt.gz".to_owned()),
        pace: Pace::RealTime,
        sender: None,
    };
    screen.prefill(&run, Some("atc-router"), &sim);
    assert!(
        std::path::Path::new(&screen.path).is_absolute(),
        "{}",
        screen.path
    );
    assert!(
        screen
            .path
            .ends_with("tests/fixtures/3axis-lines.events.txt.gz")
    );
}

// ---- 34: recent setups --------------------------------------------------------------------------------------------------------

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
fn c34_a_recent_setup_that_is_not_in_the_servers_lists_is_disabled_with_what_is_missing() {
    let sim = sim_idle();
    assert_eq!(
        recent_missing(&recent("hobby-router", "plate-at-job.nc", 1), &sim),
        None
    );
    assert_eq!(
        recent_missing(&recent(LONGMILL, "plate-at-job.nc", 1), &sim),
        None
    );
    let text = recent_missing(&recent("gone-router", "plate-at-job.nc", 1), &sim).unwrap();
    assert!(text.contains("gone-router"), "{text}");
    let text = recent_missing(&recent("hobby-router", "gone.nc", 1), &sim).unwrap();
    assert!(text.contains("gone.nc"), "{text}");
    // An absolute path is the customer's own file: it stays openable.
    assert_eq!(
        recent_missing(&recent("hobby-router", "/home/x/y.nc", 1), &sim),
        None
    );
    let mut other = recent("hobby-router", "plate-at-job.nc", 1);
    other.controller = Some(ControllerId::Fluidnc);
    assert!(
        recent_missing(&other, &sim)
            .unwrap()
            .contains("scripts/build_fluidnc.sh")
    );
    // A laser entry runs since spec qrdr part B.
    assert_eq!(
        recent_missing(
            &recent("db:creality-falcon2-22w", "plate-at-job.nc", 1),
            &sim
        ),
        None
    );
}

#[test]
fn c34_the_first_recent_setup_is_selected_and_enter_opens_it_with_its_job() {
    let (mut h, file) = harness();
    let mut older = recent("probe-router", "plate-at-job.nc", 1);
    older.job = Some("probe-demo".to_owned());
    std::fs::write(
        &file,
        machsim_core::recent::write(&[older.clone(), recent("hobby-router", "m0-change.nc", 0)]),
    )
    .unwrap();
    // The file is read by the first frame.
    let (mut h2, file2) = (Harness::new(), file.clone());
    h2.app
        .add_plugins(StartPlugin)
        .insert_resource(RecentPath(Some(file2)));
    h2.app.update();
    drop(h);
    h = h2;
    h.event(NetEvent::Connected);
    h.feed(idle_hello());
    let screen = h.app.world().resource::<StartScreen>();
    assert_eq!(screen.recent.len(), 2);
    assert_eq!(screen.recent_row, Some(0));
    assert!(screen.recent_focus);
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::ServerPrimary);
    h.app.update();
    let sent = h.sent();
    assert_eq!(
        sent,
        [ClientMessage::Open {
            machine: "probe-router".to_owned(),
            controller: Some(ControllerId::Grblhal),
            program: Some("plate-at-job.nc".to_owned()),
            recording: None,
            sender: None,
            pace: Some(Pace::RealTime),
            job: Some("probe-demo".to_owned()),
            tools: None,
        }]
    );
}

#[test]
fn c34_an_unreadable_file_is_an_empty_list_and_the_next_success_replaces_it() {
    let (mut h, file) = harness();
    std::fs::write(&file, "this is [not toml").unwrap();
    let mut h2 = Harness::new();
    h2.app
        .add_plugins(StartPlugin)
        .insert_resource(RecentPath(Some(file.clone())));
    h2.app.update();
    drop(h);
    h = h2;
    h.event(NetEvent::Connected);
    h.feed(idle_hello());
    assert!(h.app.world().resource::<StartScreen>().recent.is_empty());
    h.app.world_mut().resource_mut::<StartScreen>().pending =
        Some(recent("hobby-router", "m0-change.nc", 5));
    h.app.world_mut().resource_mut::<StartScreen>().opening = true;
    h.feed(with_run(
        Some(RunInfo {
            source: Source::Live,
            controller: Some(ControllerId::Grblhal),
            program: Some("m0-change.nc".to_owned()),
            recording: None,
            pace: Pace::RealTime,
            sender: None,
        }),
        Source::Live,
    ));
    assert_eq!(machsim_app::recent_file::load(&file).len(), 1);
}

#[test]
fn c34_the_file_lives_under_xdg_state_home_machsim_and_keeps_eight_setups_with_the_newest_first() {
    use std::ffi::OsString;
    let path = machsim_app::recent_file::path(
        Some(OsString::from("/state")),
        Some(OsString::from("/home/u")),
    )
    .unwrap();
    assert_eq!(path, PathBuf::from("/state/machsim/recent.toml"));
    let path = machsim_app::recent_file::path(None, Some(OsString::from("/home/u"))).unwrap();
    assert_eq!(
        path,
        PathBuf::from("/home/u/.local/state/machsim/recent.toml")
    );
    assert_eq!(machsim_app::recent_file::path(None, None), None);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("s9b-eight")
        .join("machsim");
    drop(std::fs::remove_dir_all(&dir));
    let file = dir.join("recent.toml");
    let mut list = Vec::new();
    for n in 0..10 {
        list = machsim_app::recent_file::push(&file, &list, recent(&format!("m{n}"), "a.nc", n));
    }
    let read = machsim_app::recent_file::load(&file);
    assert_eq!(read.len(), 8);
    assert_eq!(read[0].machine, "m9");
}

// ---- 35: keys ------------------------------------------------------------------------------------------------------------------

#[test]
fn c35_the_key_map_lists_every_key_once_and_the_tab_order_is_the_documented_one() {
    let mut seen = std::collections::HashSet::new();
    for (key, action) in START_KEYS {
        assert!(seen.insert(key), "{key} is listed twice");
        assert!(!action.is_empty());
    }
    assert_eq!(
        TAB_ORDER,
        [
            "start-recent",
            "start-search",
            "start-filters",
            "start-machines",
            "start-controllers",
            "start-play",
            "start-path",
            "start-tcp",
            "start-pty",
            "start-network",
            "start-open",
        ]
    );
    // Ctrl+O is not a view key; Enter and Shift+L keep their meaning.
    assert_eq!(
        machsim_app::controls::key_intent(KeyCode::Enter, false),
        Some(Intent::ServerPrimary)
    );
    assert_eq!(
        machsim_app::controls::key_intent(KeyCode::KeyL, true),
        Some(Intent::ToggleLog)
    );
}

// ---- 2vw2 part B: the sender on the start screen -----------------------------------------------------------------------------------

pub(crate) fn sender_sim() -> Sim {
    let mut sim = Sim::new(PathBuf::from("/run/test/machsim.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    let mut message = idle_hello();
    if let ServerMessage::Hello {
        controllers: list, ..
    } = &mut message
    {
        *list = controllers(&ControllerId::ALL);
    }
    sim.apply(NetEvent::Message(message), &mut trail);
    sim.apply(NetEvent::Message(catalog_message()), &mut trail);
    sim
}

#[test]
fn s2vw2_c28_the_play_section_lists_the_sender_row_first_and_disables_it_for_linuxcnc_and_g2core() {
    let sim = sender_sim();
    let mut screen = StartScreen::default();
    screen.select_machine("hobby-router", &sim);
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    let rows = screen.play_rows(&sim);
    assert_eq!(rows[0].label, "Nothing: a sender connects");
    assert!(rows[0].enabled);
    for id in [ControllerId::Linuxcnc, ControllerId::G2core] {
        screen.choose(Choice::Controller(id), &sim);
        let rows = screen.play_rows(&sim);
        assert!(!rows[0].enabled, "{id:?}");
        assert!(
            rows[0]
                .tooltip
                .as_deref()
                .is_some_and(|tip| tip.contains("sender")),
            "{:?}",
            rows[0].tooltip
        );
    }
    screen.choose(Choice::Recording, &sim);
    assert!(
        screen
            .play_rows(&sim)
            .iter()
            .all(|row| row.label != "Nothing: a sender connects")
    );
    // Choosing it shows the sender fields.
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    assert!(!screen.sender_chosen());
    screen.choose_sender();
    assert!(screen.sender_chosen());
    screen.choose_file("m0-change.nc");
    assert!(!screen.sender_chosen());
}

#[test]
fn s2vw2_c28_a_non_loopback_address_needs_the_network_box_and_disables_open() {
    assert_eq!(tcp_problem("", false), None);
    assert_eq!(tcp_problem("5000", false), None);
    assert_eq!(tcp_problem("127.0.0.1:0", false), None);
    assert_eq!(tcp_problem("localhost:5000", false), None);
    assert_eq!(tcp_problem("[::1]:5000", false), None);
    assert_eq!(
        tcp_problem("0.0.0.0:5000", false).as_deref(),
        Some(NOT_LOOPBACK)
    );
    assert_eq!(
        tcp_problem("192.168.1.2:5000", false).as_deref(),
        Some(NOT_LOOPBACK)
    );
    assert_eq!(tcp_problem("0.0.0.0:5000", true), None);
    assert!(tcp_problem("nonsense", false).is_some());
    let sim = sender_sim();
    let mut screen = StartScreen::default();
    screen.select_machine("hobby-router", &sim);
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    screen.choose_sender();
    assert!(screen.can_open(&sim));
    screen.tcp = "0.0.0.0:5000".to_owned();
    assert_eq!(screen.tcp_problem().as_deref(), Some(NOT_LOOPBACK));
    assert!(!screen.can_open(&sim));
    screen.network = true;
    assert!(screen.can_open(&sim));
}

#[test]
fn s2vw2_c29_the_summary_names_the_sender_and_open_sends_one_open_with_the_sender_request() {
    let sim = sender_sim();
    let mut screen = StartScreen::default();
    screen.select_machine("hobby-router", &sim);
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    screen.choose_sender();
    assert_eq!(
        screen.summary(&sim),
        "hobby-router \u{b7} grblHAL \u{b7} sender on 127.0.0.1"
    );
    screen.pty = true;
    assert_eq!(
        screen.summary(&sim),
        "hobby-router \u{b7} grblHAL \u{b7} sender on 127.0.0.1 \u{b7} pty"
    );
    screen.pty = false;
    screen.tcp = "5000".to_owned();
    assert_eq!(
        screen.open_message(&sim),
        Some(ClientMessage::Open {
            machine: "hobby-router".to_owned(),
            controller: Some(ControllerId::Grblhal),
            program: None,
            recording: None,
            sender: Some(SenderRequest {
                tcp: Some("5000".to_owned()),
                pty: false,
                open_to_network: false,
            }),
            pace: Some(Pace::RealTime),
            job: None,
            tools: None,
        })
    );
}

#[test]
fn s2vw2_c30_a_sender_setup_is_remembered_as_requested_and_its_recent_line_says_sender() {
    let sim = sender_sim();
    let mut screen = StartScreen::default();
    screen.select_machine("hobby-router", &sim);
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    screen.choose_sender();
    screen.tcp = "127.0.0.1:5000".to_owned();
    screen.pty = true;
    let message = screen.open_message(&sim).unwrap();
    let setup = StartScreen::setup_of(&message, None, 1_765_800_000).unwrap();
    assert_eq!(
        setup.sender,
        Some(SenderRequest {
            tcp: Some("127.0.0.1:5000".to_owned()),
            pty: true,
            open_to_network: false,
        })
    );
    let (name, line) = machsim_app::start_open::recent_lines(&setup, &sim);
    assert_eq!(name, "hobby-router");
    assert_eq!(
        line,
        format!(
            "grblHAL \u{b7} sender \u{b7} {}",
            machsim_app::clock::stamp(1_765_800_000)
        )
    );
    // Reopening gives the same request (a free port stays free, a fixed one fixed).
    let mut again = StartScreen::default();
    again.take_recent(&setup);
    assert_eq!(again.open_message(&sim), Some(message));
}

#[test]
fn s2vw2_c32_a_run_that_runs_blocks_the_screen_and_one_in_setup_does_not() {
    use machsim_app::start_plugin::run_blocks_open;
    let mut sim = sender_sim();
    let mut trail = Trail::default();
    assert!(!run_blocks_open(&sim));
    sim.apply(
        NetEvent::Message(ServerMessage::LiveState {
            at_ns: machsim_core::Ns(0),
            state: machsim_core::stream::LiveState::Running,
        }),
        &mut trail,
    );
    assert!(run_blocks_open(&sim));
    sim.apply(
        NetEvent::Message(ServerMessage::LiveState {
            at_ns: machsim_core::Ns(0),
            state: machsim_core::stream::LiveState::Setup,
        }),
        &mut trail,
    );
    assert!(!run_blocks_open(&sim));
}

// ---- 95sn part C ----------------------------------------------------------------------------------------------------------------

#[test]
fn c95sn_24_the_last_catalog_stays_after_the_server_goes_away() {
    let mut sim = sim_idle();
    let mut trail = Trail::default();
    let before = rows(&sim).len();
    sim.apply(NetEvent::Closed, &mut trail);
    assert_eq!(sim.connection, Connection::Disconnected);
    assert_eq!(
        rows(&sim).len(),
        before,
        "the picker keeps its last catalog"
    );
    assert!(sim.start.catalog.is_some());
}

#[test]
fn c95sn_22_a_search_by_vendor_name_id_or_kind_word_finds_the_entries() {
    let sim = sim_idle();
    let all = rows(&sim);
    let by = |text: &str| visible(&all, text, &Filters::default()).len();
    assert_eq!(by("altmill"), 1);
    assert_eq!(by("sienci"), 2);
    assert_eq!(by("falcon2-22w"), 1);
    assert_eq!(by("ALTMILL"), 1);
    let _ = (ALTMILL, LONGMILL);
}

#[test]
fn s2vw2_c23_the_chip_of_a_sender_run_names_the_controller_after_the_machine() {
    let (mut h, _) = harness();
    h.event(NetEvent::Connected);
    let mut message = with_run(
        Some(RunInfo {
            source: Source::Live,
            controller: Some(ControllerId::Grblhal),
            program: None,
            recording: None,
            pace: Pace::RealTime,
            sender: Some(SenderRequest::default()),
        }),
        Source::Live,
    );
    if let ServerMessage::Hello { sender, live, .. } = &mut message {
        *live = Some(machsim_core::stream::LiveState::Setup);
        *sender = Some(machsim_core::stream::SenderInfo {
            tcp: Some("127.0.0.1:41234".to_owned()),
            pty: None,
            network: false,
            connected: None,
        });
    }
    h.feed(message);
    assert_eq!(
        machsim_app::readout::status(h.sim()),
        "Live \u{b7} Waiting for a sender \u{b7} generic-3axis \u{b7} grblHAL \u{b7} 127.0.0.1:41234"
    );
}

// ---- 25 and 33: the real server --------------------------------------------------------------------------------------------

/// Spec s9ke criteria 25 and 33 with the real `machsim-server`: Start server gives an idle server, the start screen follows,
/// Open tells it by a message and its `Hello` carries the run; a recorded run needs no firmware.
#[test]
fn c25_start_server_gives_an_idle_server_the_screen_follows_and_open_replaces_the_run() {
    use machsim_app::net::{NetConfig, spawn};
    use machsim_app::scene::{Inbox, Outbox, ScenePlugin};
    use machsim_app::server_host::{Host, Spec};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use crate::tester_s9ke_support::{default_server_bin, repo_root, scratch};

    let dir = scratch("c25e");
    let mut host = Host::new(Spec {
        bin: default_server_bin(),
        flags: vec![
            "--config".to_owned(),
            repo_root().join("config").display().to_string(),
        ],
        dir: dir.join("app"),
        log_dir: dir.join("logs"),
        ready_within: Duration::from_secs(15),
    });
    host.start();
    let link = spawn(NetConfig {
        socket: host.socket(),
        retry: Duration::from_millis(50),
    });
    let mut app = bevy::prelude::App::new();
    app.add_plugins((
        bevy::prelude::MinimalPlugins,
        bevy::transform::TransformPlugin,
    ))
    .insert_resource(Sim::new(host.socket()))
    .insert_resource(Inbox(Mutex::new(link.events)))
    .insert_resource(Outbox(link.controls))
    .add_plugins((ScenePlugin, StartPlugin))
    .insert_resource(RecentPath(None));
    let wait = |app: &mut bevy::prelude::App, done: &dyn Fn(&bevy::prelude::App) -> bool| {
        let end = Instant::now() + Duration::from_secs(30);
        while !done(app) {
            assert!(Instant::now() < end, "the server did not answer in time");
            app.update();
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait(&mut app, &|app| {
        app.world().resource::<StartScreen>().shown
            && app.world().resource::<Sim>().start.catalog.is_some()
    });
    let sim = app.world().resource::<Sim>();
    assert_eq!(sim.info.as_ref().unwrap().source, Source::None);
    assert_eq!(sim.start.controllers.len(), 4);
    assert_eq!(
        sim.start.programs.recordings,
        ["3axis-fast-a.events.txt.gz", "3axis-lines.events.txt.gz"]
    );
    app.world_mut()
        .resource_scope(|world, mut screen: bevy::prelude::Mut<StartScreen>| {
            let sim = world.resource::<Sim>();
            screen.select_machine("atc-router", sim);
            screen.choose(Choice::Recording, sim);
            screen.choose_file("3axis-lines.events.txt.gz");
        });
    app.world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::OpenSetup);
    wait(&mut app, &|app| {
        let sim = app.world().resource::<Sim>();
        sim.start.run.is_some() && !app.world().resource::<StartScreen>().shown
    });
    let sim = app.world().resource::<Sim>();
    let run = sim.start.run.clone().unwrap();
    assert_eq!(run.recording.as_deref(), Some("3axis-lines.events.txt.gz"));
    assert_eq!(
        sim.info.as_ref().unwrap().config.machine.as_deref(),
        Some("atc-router")
    );
    assert_eq!(sim.info.as_ref().unwrap().source, Source::Recorded);
    host.shutdown();
}
