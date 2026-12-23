//! Edge tests of spec s9ke part C through the start screen: the same setup, a sender run that keeps its port, a switch the
//! server refuses, Esc over a live run, a laser to a mill and back, two quick switches, an unsaved magazine. Black box
//! (the plugin under `MinimalPlugins` and the egui helpers of `start_ui_s9ke`).

use std::fs;
use std::path::{Path, PathBuf};

use bevy_egui::egui::{Key, Modifiers};
use machsim_app::controls::{Intent, Intents};
use machsim_app::model::{Sim, Trail};
use machsim_app::net::NetEvent;
use machsim_app::readout;
use machsim_app::start_plugin::{RecentPath, StartPlugin};
use machsim_app::start_screen::{Choice, Play, StartScreen};
use machsim_core::stream::{
    ClientMessage, ControllerId, ErrorCode, LiveState, MachineToolsInfo, Pace, RunInfo, SenderInfo,
    SenderRequest, ServerMessage, Source,
};

use crate::start_s9ke::{controllers, with_run};
use crate::start_ui_s9ke::{context, key, run};
use crate::support::Harness;

const BUILT: &[ControllerId] = &[ControllerId::Grblhal];
const BUILT_TWO: &[ControllerId] = &[ControllerId::Grblhal, ControllerId::Linuxcnc];
const SIZE: (f32, f32) = (1280.0, 800.0);
const SENDER_ADDRESS: &str = "127.0.0.1:41234";

fn recorded_hello(machine: &str) -> ServerMessage {
    let mut message = with_run(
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
    name_machine(&mut message, machine, &["diode-laser-10w"]);
    message
}

fn live_hello(machine: &str, live: LiveState, built: &[ControllerId]) -> ServerMessage {
    let mut message = with_run(
        Some(RunInfo {
            source: Source::Live,
            controller: Some(ControllerId::Grblhal),
            program: Some("plate-at-job.nc".to_owned()),
            recording: None,
            pace: Pace::RealTime,
            sender: None,
        }),
        Source::Live,
    );
    name_machine(&mut message, machine, &["diode-laser-10w"]);
    if let ServerMessage::Hello {
        controllers: list,
        live: state,
        ..
    } = &mut message
    {
        *list = controllers(built);
        *state = Some(live);
    }
    message
}

/// A `Hello` of a machine that names the machine, its config and the machine files the list offers.
fn name_machine(message: &mut ServerMessage, machine: &str, extra: &[&str]) {
    if let ServerMessage::Hello {
        machine: info,
        config,
        available,
        ..
    } = message
    {
        machine.clone_into(&mut info.name);
        config.machine = Some(machine.to_owned());
        available
            .machines
            .extend(extra.iter().map(|name| (*name).to_owned()));
    }
}

fn sender_hello() -> ServerMessage {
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
    name_machine(&mut message, "hobby-router", &[]);
    if let ServerMessage::Hello {
        sender,
        live,
        controllers: list,
        ..
    } = &mut message
    {
        *live = Some(LiveState::Setup);
        *list = controllers(BUILT_TWO);
        *sender = Some(SenderInfo {
            tcp: Some(SENDER_ADDRESS.to_owned()),
            pty: None,
            network: false,
            connected: None,
        });
    }
    message
}

fn sim_of(messages: Vec<ServerMessage>) -> Sim {
    let mut sim = Sim::new(PathBuf::from("/run/test/machsim.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    for message in messages {
        sim.apply(NetEvent::Message(message), &mut trail);
    }
    sim
}

fn harness(name: &str) -> Harness {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("s9c-edge-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    let mut h = Harness::new();
    h.app
        .add_plugins(StartPlugin)
        .insert_resource(RecentPath(Some(dir.join("recent.toml"))));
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

fn screen(h: &Harness) -> &StartScreen {
    h.app.world().resource::<StartScreen>()
}

fn edit(h: &mut Harness, sim: &Sim, change: impl FnOnce(&mut StartScreen, &Sim)) {
    let mut screen = h.app.world_mut().resource_mut::<StartScreen>();
    change(&mut screen, sim);
}

// ---- switches that change nothing or are refused ----------------------------------------------------------------------------

#[test]
fn e01_an_open_on_the_unchanged_setup_is_one_open_and_no_configure() {
    // Spec s9ke part C says nothing of an unchanged setup: Open is the button of the start screen and a recorded run
    // restarts at 0 (ed3f criterion 18), so one `Open` of the setup in use goes out; a `Configure` would only be for a
    // changed machine (criterion 38). Esc is what "sends nothing" (criterion 37, test e05).
    let mut h = harness("e01");
    let hello = recorded_hello("atc-router");
    connect(&mut h, hello.clone());
    let snapshot = sim_of(vec![hello]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, sim| {
        s.select_machine("atc-router", sim);
    });
    intent(&mut h, Intent::OpenSetup);
    let sent = h.sent();
    assert!(
        matches!(sent.as_slice(), [ClientMessage::Open { machine, .. }] if machine == "atc-router"),
        "the setup in use is opened again, as one Open: {sent:?}"
    );
}

#[test]
fn e02_a_sender_run_keeps_its_port_on_a_controller_switch() {
    let mut h = harness("e02");
    let hello = sender_hello();
    connect(&mut h, hello.clone());
    let snapshot = sim_of(vec![hello]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, sim| {
        s.choose(Choice::Controller(ControllerId::Linuxcnc), sim);
        s.choose_sender();
    });
    let blocker = {
        let mut blocked = None;
        edit(&mut h, &snapshot, |s, sim| {
            blocked = Some(s.open_blocker(sim));
        });
        blocked
    };
    intent(&mut h, Intent::OpenSetup);
    let sent = h.sent();
    assert_eq!(sent.len(), 1, "one message, blocker {blocker:?}: {sent:?}");
    let ClientMessage::Open { sender, .. } = &sent[0] else {
        panic!("a controller switch over a sender is an Open: {sent:?}");
    };
    let request = sender
        .as_ref()
        .expect("the sender request is sent with the Open");
    assert_eq!(
        request.tcp.as_deref(),
        Some(SENDER_ADDRESS),
        "the empty port field keeps the address the run holds"
    );
}

#[test]
fn e03_a_configure_the_server_refuses_keeps_the_old_run() {
    let mut h = harness("e03");
    connect(&mut h, live_hello("hobby-router", LiveState::Setup, BUILT));
    let before = readout::status(h.sim());
    let snapshot = sim_of(vec![live_hello("hobby-router", LiveState::Setup, BUILT)]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, sim| {
        s.select_machine("probe-router", sim);
    });
    intent(&mut h, Intent::OpenSetup);
    assert_eq!(h.sent().len(), 1, "the switch is sent once");
    h.feed(ServerMessage::Error {
        code: ErrorCode::Config,
        text: "machine: probe-router needs grblHAL".to_owned(),
    });
    assert!(h.sim().info.is_some(), "the run is still there");
    assert_eq!(
        readout::status(h.sim()),
        before,
        "the chip still names the old setup"
    );
}

#[test]
fn e04_an_open_the_server_refuses_keeps_the_old_run() {
    let mut h = harness("e04");
    connect(&mut h, live_hello("hobby-router", LiveState::Setup, BUILT));
    let before = readout::status(h.sim());
    let snapshot = sim_of(vec![live_hello("hobby-router", LiveState::Setup, BUILT)]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, _| {
        s.choose_file("no-such-program.nc");
    });
    intent(&mut h, Intent::OpenSetup);
    assert_eq!(h.sent().len(), 1, "the switch is sent once");
    h.feed(ServerMessage::Error {
        code: ErrorCode::Open,
        text: "program: no-such-program.nc is not in programs/".to_owned(),
    });
    assert!(h.sim().info.is_some(), "the run is still there");
    assert_eq!(readout::status(h.sim()), before);
    assert!(
        screen(&h).refused.is_some(),
        "the refusal is shown on the screen"
    );
}

// ---- Esc, the laser and the mill, two quick switches, the magazine ----------------------------------------------------------

#[test]
fn e05_esc_over_a_live_run_closes_the_screen_and_keeps_the_run() {
    let sim = sim_of(vec![live_hello("hobby-router", LiveState::Setup, BUILT)]);
    let ctx = context();
    let mut screen_state = StartScreen {
        shown: true,
        machine: Some("hobby-router".to_owned()),
        choice: Some(Choice::Controller(ControllerId::Grblhal)),
        play: Play::File("plate-at-job.nc".to_owned()),
        ..StartScreen::default()
    };
    run(&ctx, &sim, &mut screen_state, Vec::new(), SIZE, 2);
    let (_, asked, _) = run(
        &ctx,
        &sim,
        &mut screen_state,
        key(Key::Escape, Modifiers::NONE),
        SIZE,
        2,
    );
    assert!(asked.is_empty(), "Esc sends nothing: {asked:?}");
    assert!(!screen_state.shown, "Esc closes the screen");
    assert!(sim.info.is_some(), "the run is kept");
}

#[test]
fn e06_a_laser_and_back_are_two_configures_of_the_machine_files() {
    let mut h = harness("e06");
    connect(&mut h, recorded_hello("hobby-router"));
    let to_laser = sim_of(vec![recorded_hello("hobby-router")]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &to_laser, |s, sim| {
        s.select_machine("diode-laser-10w", sim);
    });
    intent(&mut h, Intent::OpenSetup);
    let first = h.sent();
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(
        matches!(&first[0], ClientMessage::Configure { machine, .. } if machine.as_deref() == Some("diode-laser-10w")),
        "{first:?}"
    );
    // The laser run is in place: the screen closes with its Hello, and the switch back is again one Configure.
    h.feed(recorded_hello("diode-laser-10w"));
    let back = sim_of(vec![recorded_hello("diode-laser-10w")]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &back, |s, sim| {
        s.select_machine("hobby-router", sim);
    });
    intent(&mut h, Intent::OpenSetup);
    let second = h.sent();
    assert_eq!(second.len(), 1, "{second:?}");
    assert!(
        matches!(&second[0], ClientMessage::Configure { machine, .. } if machine.as_deref() == Some("hobby-router")),
        "{second:?}"
    );
}

#[test]
fn e07_two_quick_switches_send_one_message_until_the_answer() {
    let mut h = harness("e07");
    let hello = recorded_hello("atc-router");
    connect(&mut h, hello.clone());
    let snapshot = sim_of(vec![hello]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, sim| {
        s.select_machine("hobby-router", sim);
    });
    intent(&mut h, Intent::OpenSetup);
    intent(&mut h, Intent::OpenSetup);
    let sent = h.sent();
    assert_eq!(
        sent.len(),
        1,
        "the button is disabled until the answer: {sent:?}"
    );
}

#[test]
fn e08_an_unsaved_magazine_asks_discard_changes_before_a_machine_switch() {
    let mut h = harness("e08");
    let mut hello = recorded_hello("atc-router");
    if let ServerMessage::Hello { machine_tools, .. } = &mut hello {
        *machine_tools = Some(MachineToolsInfo {
            key: "atc-router".to_owned(),
            tools: None,
            slots: Vec::new(),
            slots_dirty: true,
            tools_from: None,
        });
    }
    connect(&mut h, hello.clone());
    let snapshot = sim_of(vec![hello]);
    intent(&mut h, Intent::ToggleStart);
    edit(&mut h, &snapshot, |s, sim| {
        s.select_machine("hobby-router", sim);
    });
    intent(&mut h, Intent::OpenSetup);
    assert!(h.sent().is_empty(), "the magazine is lost by the switch");
    assert!(screen(&h).discard.is_some(), "Discard changes? is asked");
    intent(&mut h, Intent::CancelDiscard);
    assert!(h.sent().is_empty(), "Cancel sends nothing");
    assert!(screen(&h).discard.is_none());
}
