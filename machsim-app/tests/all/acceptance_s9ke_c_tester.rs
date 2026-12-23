//! Acceptance tests of spec s9ke part C: criteria 37 to 42 (the chip, the switch of the machine, the switch of the
//! controller, pace or file, the Files machine button, a run that runs or holds) and the half of 95sn criterion 21 that
//! part C carries (one `Configure` on a machine switch). Written from the specification and its dated notes before the
//! implementation was read. Headless: the start plugin under `MinimalPlugins`, and the start screen through egui without
//! a window (the helpers of `start_ui_s9ke`).

use std::fs;
use std::path::{Path, PathBuf};

use bevy::prelude::{ButtonInput, KeyCode};
use bevy_egui::egui::{Key, Modifiers};
use machsim_app::controls::{Intent, Intents};
use machsim_app::model::{Sim, Trail};
use machsim_app::net::NetEvent;
use machsim_app::readout;
use machsim_app::start_plugin::{RecentPath, StartPlugin};
use machsim_app::start_screen::{Choice, Play, StartScreen};
use machsim_core::catalog::Catalog;
use machsim_core::recent::{RecentSetup, write as write_recent};
use machsim_core::stream::{
    ClientMessage, ControllerId, LibraryInfo, LiveState, Pace, RunInfo, ServerMessage, Source,
};

use crate::start_s9ke::{LONGMILL, controllers, with_run};
use crate::start_ui_s9ke::{context, key, run};
use crate::support::Harness;

const BUILT: &[ControllerId] = &[ControllerId::Grblhal];
const BUILT_TWO: &[ControllerId] = &[ControllerId::Grblhal, ControllerId::Linuxcnc];
const ATC: &str = "atc-router";
const HOBBY: &str = "hobby-router";
const ORTUR: &str = "db:ortur-laser-master-3";
const ORTUR_LU2_Y850: &str = "db:ortur-laser-master-3--lu2-10a--y-850";
const SIZE: (f32, f32) = (1280.0, 800.0);

fn recorded_run() -> RunInfo {
    RunInfo {
        source: Source::Recorded,
        controller: None,
        program: None,
        recording: Some("3axis-lines.events.txt.gz".to_owned()),
        pace: Pace::RealTime,
        sender: None,
    }
}

fn live_run(program: &str, controller: ControllerId) -> RunInfo {
    RunInfo {
        source: Source::Live,
        controller: Some(controller),
        program: Some(program.to_owned()),
        recording: None,
        pace: Pace::RealTime,
        sender: None,
    }
}

/// The `Hello` of a run on `machine` (a file stem or `db:<id>`): the state, whether the job is dirty, the controllers built.
fn run_hello(
    run: RunInfo,
    machine: &str,
    live: Option<LiveState>,
    dirty_job: bool,
    built: &[ControllerId],
) -> ServerMessage {
    let source = run.source;
    let mut message = with_run(Some(run), source);
    if let ServerMessage::Hello {
        machine: info,
        config,
        controllers: list,
        live: state,
        job,
        ..
    } = &mut message
    {
        machine.clone_into(&mut info.name);
        config.machine = Some(machine.to_owned());
        *list = controllers(built);
        *state = live;
        job.name = dirty_job.then(|| "pine-sign".to_owned());
        job.dirty = dirty_job;
    }
    message
}

/// The same `Hello` with a tool library that is not saved.
fn unsaved_library(mut message: ServerMessage) -> ServerMessage {
    if let ServerMessage::Hello { library, .. } = &mut message {
        *library = Some(LibraryInfo {
            name: Some("hobby-tools".to_owned()),
            title: "hobby-tools".to_owned(),
            dirty: true,
        });
    }
    message
}

fn full_catalog() -> ServerMessage {
    Catalog::load().unwrap().message().unwrap()
}

/// An independent sim with the messages applied, for the lookups of the start screen.
fn sim_of(messages: Vec<ServerMessage>) -> Sim {
    let mut sim = Sim::new(PathBuf::from("/run/test/machsim.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    for message in messages {
        sim.apply(NetEvent::Message(message), &mut trail);
    }
    sim
}

/// A harness with the start plugin and the recent setups file `recent.toml` (written first when `recent` is given).
fn harness(name: &str, recent: Option<&[RecentSetup]>) -> Harness {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("s9c-acc-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("recent.toml");
    if let Some(list) = recent {
        fs::write(&file, write_recent(list)).unwrap();
    }
    let mut h = Harness::new();
    h.app
        .add_plugins(StartPlugin)
        .insert_resource(RecentPath(Some(file)));
    h.app.update();
    h
}

fn connect(h: &mut Harness, message: ServerMessage) {
    h.event(NetEvent::Connected);
    h.feed(message);
}

fn intent(h: &mut Harness, wanted: Intent) {
    h.app.world_mut().resource_mut::<Intents>().0.push(wanted);
    h.app.update();
}

/// Presses keys in one frame and lets them go in the next (the keys of the scene, such as Ctrl+O).
fn tap(h: &mut Harness, keys: &[KeyCode]) {
    {
        let mut input = h.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        for pressed in keys {
            input.press(*pressed);
        }
    }
    h.app.update();
    {
        let mut input = h.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        for pressed in keys {
            input.release(*pressed);
        }
        input.clear();
    }
    h.app.update();
}

fn screen(h: &Harness) -> &StartScreen {
    h.app.world().resource::<StartScreen>()
}

/// A change the customer makes on the screen; `sim` is the snapshot the lookups read.
fn edit(h: &mut Harness, sim: &Sim, change: impl FnOnce(&mut StartScreen, &Sim)) {
    let mut screen = h.app.world_mut().resource_mut::<StartScreen>();
    change(&mut screen, sim);
}

fn sent_one(h: &mut Harness) -> ClientMessage {
    let sent = h.sent();
    assert_eq!(sent.len(), 1, "exactly one message: {sent:?}");
    sent.into_iter().next().unwrap()
}

// ---- 37: the chip, Ctrl+O and Esc ------------------------------------------------------------------------------------------

#[test]
fn c37_the_chip_of_a_recording_names_machine_and_file() {
    let mut h = harness("c37a", None);
    connect(&mut h, run_hello(recorded_run(), ATC, None, false, BUILT));
    assert_eq!(
        readout::status(h.sim()),
        "Recorded \u{b7} atc-router \u{b7} 3axis-lines.events.txt.gz"
    );
}

#[test]
fn c37_the_chip_of_a_live_setup_names_machine_controller_file_and_a_dirty_job() {
    let mut h = harness("c37b", None);
    connect(
        &mut h,
        run_hello(
            live_run("plate-at-job.nc", ControllerId::Grblhal),
            HOBBY,
            Some(LiveState::Setup),
            true,
            BUILT,
        ),
    );
    let text = readout::status(h.sim());
    assert!(text.starts_with("Live \u{b7} Setup \u{b7} "), "{text}");
    assert!(text.to_lowercase().contains("hobby"), "the machine: {text}");
    assert!(
        text.contains("grblHAL \u{b7} plate-at-job.nc \u{b7} "),
        "controller and file: {text}"
    );
    assert!(
        text.ends_with("pine-sign \u{2022}"),
        "the dirty job is marked after its name: {text}"
    );
}

#[test]
fn c37_ctrl_o_opens_the_screen_with_the_current_setup_chosen() {
    let mut h = harness("c37c", None);
    connect(&mut h, run_hello(recorded_run(), ATC, None, false, BUILT));
    assert!(!screen(&h).shown, "a run shows no screen until asked");
    tap(&mut h, &[KeyCode::ControlLeft, KeyCode::KeyO]);
    let shown = screen(&h);
    assert!(shown.shown, "Ctrl+O opens the start screen");
    assert_eq!(shown.machine.as_deref(), Some(ATC));
    assert!(matches!(shown.choice, Some(Choice::Recording)));
    assert!(matches!(
        &shown.play,
        Play::File(name) if name == "3axis-lines.events.txt.gz"
    ));
    assert_eq!(shown.pace, Pace::RealTime);
    assert!(h.sent().is_empty(), "opening the screen sends nothing");
}

#[test]
fn c37_esc_closes_the_screen_over_a_run_and_sends_nothing() {
    let sim = sim_of(vec![run_hello(recorded_run(), ATC, None, false, BUILT)]);
    let ctx = context();
    let mut screen_state = StartScreen {
        shown: true,
        machine: Some(ATC.to_owned()),
        choice: Some(Choice::Recording),
        play: Play::File("3axis-lines.events.txt.gz".to_owned()),
        ..StartScreen::default()
    };
    run(&ctx, &sim, &mut screen_state, Vec::new(), SIZE, 3);
    let (_, asked, _) = run(
        &ctx,
        &sim,
        &mut screen_state,
        key(Key::Escape, Modifiers::NONE),
        SIZE,
        2,
    );
    assert!(asked.is_empty(), "Esc asks for nothing: {asked:?}");
    assert!(!screen_state.shown, "Esc closes the screen");
    assert!(sim.info.is_some(), "the run is still there");
}

// ---- 38 and 95sn 21: one Configure on a machine-only switch ----------------------------------------------------------------

#[test]
fn c38_a_machine_only_switch_sends_one_configure_and_no_open() {
    let mut h = harness("c38a", None);
    connect(&mut h, run_hello(recorded_run(), ATC, None, false, BUILT));
    let snapshot = sim_of(vec![run_hello(recorded_run(), ATC, None, false, BUILT)]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, sim| {
        s.select_machine(HOBBY, sim);
    });
    let summary = screen(&h).summary(&snapshot);
    assert!(
        summary.contains("machine: atc-router -> hobby-router"),
        "the summary names the switch: {summary}"
    );
    intent(&mut h, Intent::OpenSetup);
    assert_eq!(
        sent_one(&mut h),
        ClientMessage::Configure {
            machine: Some(HOBBY.to_owned()),
            tools: None,
            material: None,
            job: None,
        }
    );
}

#[test]
fn c38_a_catalog_machine_sends_its_db_id_in_one_configure() {
    let mut h = harness("c38b", None);
    connect(&mut h, run_hello(recorded_run(), ATC, None, false, BUILT));
    h.feed(full_catalog());
    let snapshot = sim_of(vec![
        run_hello(recorded_run(), ATC, None, false, BUILT),
        full_catalog(),
    ]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, sim| {
        s.select_machine(LONGMILL, sim);
    });
    intent(&mut h, Intent::OpenSetup);
    assert_eq!(
        sent_one(&mut h),
        ClientMessage::Configure {
            machine: Some(LONGMILL.to_owned()),
            tools: None,
            material: None,
            job: None,
        }
    );
}

#[test]
fn c38_a_variant_combination_sends_its_own_db_id_in_one_configure() {
    let mut h = harness("c38c", None);
    connect(&mut h, run_hello(recorded_run(), ATC, None, false, BUILT));
    h.feed(full_catalog());
    let snapshot = sim_of(vec![
        run_hello(recorded_run(), ATC, None, false, BUILT),
        full_catalog(),
    ]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, sim| {
        s.select_machine(ORTUR, sim);
        s.choose_variant(1, "y-850", sim);
    });
    intent(&mut h, Intent::OpenSetup);
    assert_eq!(
        sent_one(&mut h),
        ClientMessage::Configure {
            machine: Some(ORTUR_LU2_Y850.to_owned()),
            tools: None,
            material: None,
            job: None,
        }
    );
}

#[test]
fn c38_a_machine_switch_keeps_a_dirty_job_without_a_discard_question() {
    let mut h = harness("c38d", None);
    connect(
        &mut h,
        run_hello(
            live_run("plate-at-job.nc", ControllerId::Grblhal),
            HOBBY,
            Some(LiveState::Setup),
            true,
            BUILT,
        ),
    );
    let snapshot = sim_of(vec![run_hello(
        live_run("plate-at-job.nc", ControllerId::Grblhal),
        HOBBY,
        Some(LiveState::Setup),
        true,
        BUILT,
    )]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, sim| {
        s.select_machine("probe-router", sim);
    });
    intent(&mut h, Intent::OpenSetup);
    assert!(
        screen(&h).discard.is_none(),
        "a dirty job is kept by a machine-only switch; nothing asks"
    );
    assert_eq!(
        sent_one(&mut h),
        ClientMessage::Configure {
            machine: Some("probe-router".to_owned()),
            tools: None,
            material: None,
            job: None,
        }
    );
}

// ---- 39: controller, pace, file, library: one Open without job --------------------------------------------------------------

#[test]
fn c39_a_controller_switch_sends_one_open_without_job() {
    let mut h = harness("c39a", None);
    let hello = run_hello(
        live_run("plate-at-job.nc", ControllerId::Grblhal),
        HOBBY,
        Some(LiveState::Setup),
        true,
        BUILT_TWO,
    );
    connect(&mut h, hello.clone());
    let snapshot = sim_of(vec![hello]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, sim| {
        s.choose(Choice::Controller(ControllerId::Linuxcnc), sim);
    });
    intent(&mut h, Intent::OpenSetup);
    let message = sent_one(&mut h);
    let ClientMessage::Open {
        machine,
        controller,
        job,
        ..
    } = &message
    else {
        panic!("a controller switch is an Open: {message:?}");
    };
    assert_eq!(machine, HOBBY);
    assert_eq!(*controller, Some(ControllerId::Linuxcnc));
    assert!(job.is_none(), "without job: the job is kept: {message:?}");
}

#[test]
fn c39_a_pace_switch_sends_one_open_without_job() {
    let mut h = harness("c39b", None);
    let hello = run_hello(
        live_run("plate-at-job.nc", ControllerId::Grblhal),
        HOBBY,
        Some(LiveState::Setup),
        false,
        BUILT,
    );
    connect(&mut h, hello.clone());
    let snapshot = sim_of(vec![hello]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, _| {
        s.set_pace(Pace::Fast);
    });
    intent(&mut h, Intent::OpenSetup);
    let message = sent_one(&mut h);
    let ClientMessage::Open { pace, job, .. } = &message else {
        panic!("a pace switch is an Open: {message:?}");
    };
    assert_eq!(*pace, Some(Pace::Fast));
    assert!(job.is_none(), "{message:?}");
}

#[test]
fn c39_a_file_switch_sends_one_open_without_job() {
    let mut h = harness("c39c", None);
    let hello = run_hello(
        live_run("plate-at-job.nc", ControllerId::Grblhal),
        HOBBY,
        Some(LiveState::Setup),
        false,
        BUILT,
    );
    connect(&mut h, hello.clone());
    let snapshot = sim_of(vec![hello]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, _| {
        s.choose_file("m0-change.nc");
    });
    intent(&mut h, Intent::OpenSetup);
    let message = sent_one(&mut h);
    let ClientMessage::Open { program, job, .. } = &message else {
        panic!("a file switch is an Open: {message:?}");
    };
    assert_eq!(program.as_deref(), Some("m0-change.nc"));
    assert!(job.is_none(), "{message:?}");
}

#[test]
fn c39_a_library_picked_for_the_open_makes_a_machine_switch_one_open() {
    let mut h = harness("c39d", None);
    let hello = run_hello(
        live_run("plate-at-job.nc", ControllerId::Grblhal),
        HOBBY,
        Some(LiveState::Setup),
        false,
        BUILT,
    );
    connect(&mut h, hello.clone());
    let snapshot = sim_of(vec![hello]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, sim| {
        s.select_machine("probe-router", sim);
        s.tools_pick = Some("probe-tools".to_owned());
    });
    intent(&mut h, Intent::OpenSetup);
    let message = sent_one(&mut h);
    let ClientMessage::Open {
        machine,
        tools,
        job,
        ..
    } = &message
    else {
        panic!("a library picked for the Open makes it an Open: {message:?}");
    };
    assert_eq!(machine, "probe-router");
    assert_eq!(tools.as_deref(), Some("probe-tools"));
    assert!(job.is_none(), "{message:?}");
}

#[test]
fn c39_a_dirty_job_and_a_recent_setup_with_another_job_ask_discard_changes_first() {
    let recent = RecentSetup {
        machine: HOBBY.to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: Some("plate-at-job.nc".to_owned()),
        recording: None,
        sender: None,
        job: Some("probe-demo".to_owned()),
        pace: Pace::RealTime,
        at: 1,
    };
    let mut h = harness("c39e", Some(&[recent]));
    connect(
        &mut h,
        run_hello(
            live_run("plate-at-job.nc", ControllerId::Grblhal),
            HOBBY,
            Some(LiveState::Setup),
            true,
            BUILT,
        ),
    );
    intent(&mut h, Intent::ToggleStart);
    intent(&mut h, Intent::OpenRecent(0));
    assert!(
        h.sent().is_empty(),
        "nothing is sent before Discard changes is answered"
    );
    assert_eq!(
        screen(&h).discard,
        Some(Some(0)),
        "the question is for the recent setup 0"
    );
    intent(&mut h, Intent::ConfirmDiscard);
    let message = sent_one(&mut h);
    let ClientMessage::Open { machine, job, .. } = &message else {
        panic!("the recent setup is an Open: {message:?}");
    };
    assert_eq!(machine, HOBBY);
    assert_eq!(job.as_deref(), Some("probe-demo"), "{message:?}");
}

#[test]
fn c39_an_unsaved_library_asks_discard_changes_before_a_machine_switch() {
    let mut h = harness("c39f", None);
    let hello = unsaved_library(run_hello(recorded_run(), ATC, None, false, BUILT));
    connect(&mut h, hello.clone());
    let snapshot = sim_of(vec![hello]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, sim| {
        s.select_machine(HOBBY, sim);
    });
    intent(&mut h, Intent::OpenSetup);
    assert!(
        h.sent().is_empty(),
        "an unsaved library is lost by a switch: nothing is sent yet"
    );
    assert!(screen(&h).discard.is_some(), "Discard changes? is asked");
    intent(&mut h, Intent::ConfirmDiscard);
    assert_eq!(
        sent_one(&mut h),
        ClientMessage::Configure {
            machine: Some(HOBBY.to_owned()),
            tools: None,
            material: None,
            job: None,
        }
    );
}

#[test]
fn c39_discard_changes_is_a_footer_row_that_esc_cancels_first() {
    let sim = sim_of(vec![run_hello(recorded_run(), ATC, None, false, BUILT)]);
    let ctx = context();
    let mut screen_state = StartScreen {
        shown: true,
        machine: Some(HOBBY.to_owned()),
        choice: Some(Choice::Recording),
        play: Play::File("3axis-lines.events.txt.gz".to_owned()),
        discard: Some(None),
        ..StartScreen::default()
    };
    let (texts, _, _) = run(&ctx, &sim, &mut screen_state, Vec::new(), SIZE, 3);
    assert!(
        texts
            .iter()
            .any(|text| text.words.contains("Discard changes?")),
        "the footer names the question"
    );
    let (_, asked, _) = run(
        &ctx,
        &sim,
        &mut screen_state,
        key(Key::Escape, Modifiers::NONE),
        SIZE,
        1,
    );
    assert_eq!(asked, [Intent::CancelDiscard]);
    assert!(
        screen_state.shown,
        "Esc answers the row before it closes anything"
    );
}

// ---- 40: the Files section's machine button -------------------------------------------------------------------------------

#[test]
fn c40_the_machine_button_opens_the_screen_with_the_machine_list_focused() {
    let mut h = harness("c40", None);
    connect(&mut h, run_hello(recorded_run(), ATC, None, false, BUILT));
    intent(&mut h, Intent::ChangeMachine);
    let shown = screen(&h);
    assert!(shown.shown, "the machine button opens the start screen");
    assert!(shown.ask_machines, "with the machine list focused");
    assert!(h.sent().is_empty(), "opening sends nothing");
}

// ---- 41: a run that runs or holds opens nothing ------------------------------------------------------------------------------

#[test]
fn c41_a_running_or_held_run_opens_nothing_and_ctrl_o_does_nothing() {
    for state in [LiveState::Running, LiveState::Held] {
        let mut h = harness(&format!("c41-{state:?}"), None);
        connect(
            &mut h,
            run_hello(
                live_run("plate-at-job.nc", ControllerId::Grblhal),
                HOBBY,
                Some(state),
                false,
                BUILT,
            ),
        );
        intent(&mut h, Intent::ToggleStart);
        assert!(!screen(&h).shown, "{state:?}: the chip's screen is refused");
        intent(&mut h, Intent::ChangeMachine);
        assert!(
            !screen(&h).shown,
            "{state:?}: the machine button is refused"
        );
        tap(&mut h, &[KeyCode::ControlLeft, KeyCode::KeyO]);
        assert!(!screen(&h).shown, "{state:?}: Ctrl+O does nothing");
        assert!(h.sent().is_empty(), "{state:?}: nothing is sent");
    }
}

// ---- 42: the chip of the switch from grblHAL to LinuxCNC (the server half is nightly) ----------------------------------

#[test]
fn c42_the_chip_after_the_switch_to_linuxcnc_names_the_setup() {
    let mut h = harness("c42", None);
    connect(
        &mut h,
        run_hello(
            live_run("grblhal-3axis.nc", ControllerId::Linuxcnc),
            HOBBY,
            Some(LiveState::Setup),
            false,
            BUILT_TWO,
        ),
    );
    assert_eq!(
        readout::status(h.sim()),
        "Live \u{b7} Setup \u{b7} hobby-router \u{b7} LinuxCNC \u{b7} grblhal-3axis.nc"
    );
}
