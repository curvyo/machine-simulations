//! Spec s9ke part C, criteria 37 to 42, and the half of spec 95sn criterion 21 that this part carries (one `Configure` on a
//! machine switch over a run): the chip, the start screen opened over a run, `Configure` or `Open`, "Discard changes?", the
//! machine button and the blocked states. Headless: the model, the pure functions and the plugin under `MinimalPlugins`.

#![allow(clippy::field_reassign_with_default)]

use machsim_app::controls::{Intent, Intents};
use machsim_app::model::Sim;
use machsim_app::net::NetEvent;
use machsim_app::readout::status;
use machsim_app::start_plugin::{StartPlugin, run_blocks_open};
use machsim_app::start_screen::{Choice, Play, StartScreen};
use machsim_core::job::JobInfo;
use machsim_core::stream::{
    ClientMessage, ControllerId, ErrorCode, LibraryInfo, LiveState, Pace, RunInfo, SenderInfo,
    SenderRequest, ServerMessage, Source,
};

use crate::start_s9ke::{ALTMILL, LONGMILL, catalog_message, harness, with_run};
use crate::support::Harness;

/// A recorded run of `machine` opened with `file`.
fn recorded_run(machine: &str, file: &str) -> ServerMessage {
    let mut message = with_run(
        Some(RunInfo {
            source: Source::Recorded,
            controller: None,
            program: None,
            recording: Some(file.to_owned()),
            pace: Pace::RealTime,
            sender: None,
        }),
        Source::Recorded,
    );
    name_machine(&mut message, machine);
    message
}

/// A live run in Setup of `machine` with `program` on `controller`.
fn live_run(machine: &str, controller: ControllerId, program: &str) -> ServerMessage {
    let mut message = with_run(
        Some(RunInfo {
            source: Source::Live,
            controller: Some(controller),
            program: Some(program.to_owned()),
            recording: None,
            pace: Pace::RealTime,
            sender: None,
        }),
        Source::Live,
    );
    name_machine(&mut message, machine);
    if let ServerMessage::Hello { live, .. } = &mut message {
        *live = Some(LiveState::Setup);
    }
    message
}

fn name_machine(message: &mut ServerMessage, machine: &str) {
    if let ServerMessage::Hello {
        machine: info,
        config,
        ..
    } = message
    {
        machine.clone_into(&mut info.name);
        config.machine = Some(machine.to_owned());
    }
}

/// The harness connected to a server that runs `hello`.
fn connected(hello: ServerMessage) -> Harness {
    let (mut h, _) = harness();
    h.event(NetEvent::Connected);
    h.feed(hello);
    h.feed(catalog_message());
    h
}

fn ask(h: &mut Harness, intent: Intent) {
    h.app.world_mut().resource_mut::<Intents>().0.push(intent);
    h.app.update();
}

fn screen(h: &Harness) -> StartScreen {
    h.app.world().resource::<StartScreen>().clone()
}

/// Chooses on the screen of `h` with the folded stream of `h`.
fn choose(h: &mut Harness, change: impl FnOnce(&mut StartScreen, &Sim)) {
    h.app
        .world_mut()
        .resource_scope(|world, mut screen: bevy::prelude::Mut<StartScreen>| {
            change(&mut screen, world.resource::<Sim>());
        });
}

fn configures(sent: &[ClientMessage]) -> Vec<&ClientMessage> {
    sent.iter()
        .filter(|message| matches!(message, ClientMessage::Configure { .. }))
        .collect()
}

fn opens(sent: &[ClientMessage]) -> Vec<&ClientMessage> {
    sent.iter()
        .filter(|message| matches!(message, ClientMessage::Open { .. }))
        .collect()
}

// ---- 37: the chip, the screen opened over a run ----------------------------------------------------------------------------

#[test]
fn c37_the_chip_names_the_machine_the_controller_the_file_and_the_job() {
    let mut h = connected(recorded_run("atc-router", "3axis-lines.events.txt.gz"));
    assert_eq!(
        status(h.sim()),
        "Recorded \u{b7} atc-router \u{b7} 3axis-lines.events.txt.gz"
    );
    h.feed(live_run(
        "hobby-router",
        ControllerId::Grblhal,
        "plate-at-job.nc",
    ));
    assert_eq!(
        status(h.sim()),
        "Live \u{b7} Setup \u{b7} hobby-router \u{b7} grblHAL \u{b7} plate-at-job.nc"
    );
    // The job comes last, with its unsaved dot.
    let mut message = live_run("hobby-router", ControllerId::Linuxcnc, "grblhal-3axis.nc");
    if let ServerMessage::Hello { job, .. } = &mut message {
        *job = JobInfo {
            name: Some("probe-demo".to_owned()),
            dirty: true,
            ..JobInfo::default()
        };
    }
    h.feed(message);
    assert_eq!(
        status(h.sim()),
        "Live \u{b7} Setup \u{b7} hobby-router \u{b7} LinuxCNC \u{b7} grblhal-3axis.nc \u{b7} probe-demo \u{2022}"
    );
}

#[test]
fn c37_a_long_file_name_is_cut_in_the_middle_above_32_characters() {
    let name = "a-very-long-recording-name-of-the-test-run.events.txt.gz";
    let h = connected(recorded_run("atc-router", name));
    let chip = status(h.sim());
    let file = chip.rsplit(" \u{b7} ").next().unwrap();
    assert_eq!(file.chars().count(), 32, "{file}");
    assert!(file.contains('\u{2026}') && file.starts_with("a-very-long") && file.ends_with("t.gz"));
}

#[test]
fn c37_a_server_that_names_no_run_keeps_the_chip_of_the_job_or_the_machine() {
    let (mut h, _) = harness();
    h.event(NetEvent::Connected);
    h.feed(with_run(None, Source::Recorded));
    assert_eq!(status(h.sim()), "Recorded \u{b7} generic-3axis");
}

#[test]
fn c37_ctrl_o_and_the_chip_open_the_screen_with_the_current_setup_and_the_search_asks_for_the_keyboard()
 {
    let mut h = connected(live_run(
        "hobby-router",
        ControllerId::Grblhal,
        "plate-at-job.nc",
    ));
    assert!(!screen(&h).shown, "a run: the screen waits for Ctrl+O");
    // Stale choices of an earlier opening are gone.
    choose(&mut h, |screen, _| {
        screen.search = "falcon".to_owned();
        screen.filters.kind = machsim_app::start_machines::KindFilter::Laser;
    });
    ask(&mut h, Intent::ToggleStart);
    let screen = screen(&h);
    assert!(screen.shown);
    assert_eq!(screen.machine.as_deref(), Some("hobby-router"));
    assert_eq!(
        screen.choice,
        Some(Choice::Controller(ControllerId::Grblhal))
    );
    assert_eq!(screen.pace, Pace::RealTime);
    assert_eq!(screen.play, Play::File("plate-at-job.nc".to_owned()));
    assert!(
        screen.search.is_empty(),
        "the machine in use must be in the list"
    );
    assert!(screen.ask_search && !screen.ask_machines);
    // Ctrl+O again, or Esc, goes back and sends nothing.
    ask(&mut h, Intent::ToggleStart);
    assert!(!super::start_s9ke_c::screen(&h).shown);
    assert!(h.sent().is_empty());
}

#[test]
fn c37_the_screen_over_a_sender_run_shows_the_address_the_run_holds() {
    let (mut h, _) = harness();
    h.event(NetEvent::Connected);
    let mut message = with_run(
        Some(RunInfo {
            source: Source::Live,
            controller: Some(ControllerId::Grblhal),
            program: None,
            recording: None,
            pace: Pace::Fast,
            sender: Some(SenderRequest {
                tcp: None,
                pty: true,
                open_to_network: false,
            }),
        }),
        Source::Live,
    );
    name_machine(&mut message, "hobby-router");
    if let ServerMessage::Hello { live, sender, .. } = &mut message {
        *live = Some(LiveState::Setup);
        *sender = Some(SenderInfo {
            tcp: Some("127.0.0.1:41234".to_owned()),
            pty: Some("/dev/pts/9".to_owned()),
            network: false,
            connected: None,
        });
    }
    h.feed(message);
    h.feed(catalog_message());
    ask(&mut h, Intent::ToggleStart);
    let screen = screen(&h);
    assert_eq!(screen.play, Play::Sender);
    assert!(screen.pty && !screen.network);
    assert_eq!(screen.pace, Pace::Fast);
    // The empty field stands for the address the run holds: a controller switch keeps the port.
    assert_eq!(screen.tcp_text(), "127.0.0.1:41234");
    assert_eq!(
        screen.summary(h.sim()),
        "hobby-router \u{b7} grblHAL \u{b7} sender on 127.0.0.1:41234 \u{b7} pty"
    );
    // A request with a fixed port keeps that port, not the bound one.
    assert_eq!(
        machsim_app::start_switch::kept_address(
            &SenderRequest {
                tcp: Some("5000".to_owned()),
                ..SenderRequest::default()
            },
            Some("127.0.0.1:5000"),
        ),
        None
    );
}

// ---- 38 and 95sn 21: only the machine changed, one Configure -------------------------------------------------------------

#[test]
fn c38_only_the_machine_changed_sends_one_configure_and_no_open() {
    let mut h = connected(recorded_run("hobby-router", "3axis-lines.events.txt.gz"));
    ask(&mut h, Intent::ToggleStart);
    choose(&mut h, |screen, sim| {
        screen.select_machine("atc-router", sim);
    });
    assert_eq!(
        screen(&h).summary(h.sim()),
        "machine: hobby-router -> atc-router"
    );
    ask(&mut h, Intent::OpenSetup);
    let sent = h.sent();
    assert_eq!(
        configures(&sent),
        [&ClientMessage::Configure {
            machine: Some("atc-router".to_owned()),
            tools: None,
            material: None,
            job: None,
        }]
    );
    assert!(opens(&sent).is_empty(), "{sent:?}");
    assert!(screen(&h).opening);
    // The Hello of the new machine closes the screen and remembers the setup with the new machine.
    h.feed(recorded_run("atc-router", "3axis-lines.events.txt.gz"));
    assert!(!screen(&h).shown);
    assert_eq!(screen(&h).recent[0].machine, "atc-router");
    assert_eq!(
        screen(&h).recent[0].recording.as_deref(),
        Some("3axis-lines.events.txt.gz")
    );
}

#[test]
fn c95sn_21_a_catalog_machine_chosen_over_a_run_sends_exactly_one_configure_with_its_id() {
    let mut h = connected(live_run(
        "hobby-router",
        ControllerId::Grblhal,
        "plate-at-job.nc",
    ));
    ask(&mut h, Intent::ToggleStart);
    choose(&mut h, |screen, sim| screen.select_machine(LONGMILL, sim));
    ask(&mut h, Intent::OpenSetup);
    ask(&mut h, Intent::OpenSetup);
    let sent = h.sent();
    assert_eq!(
        sent,
        [ClientMessage::Configure {
            machine: Some(LONGMILL.to_owned()),
            tools: None,
            material: None,
            job: None,
        }],
        "one message, the second press waits for the answer"
    );
}

#[test]
fn c38_a_machine_the_server_refuses_shows_its_text_and_leaves_the_screen_open() {
    let mut h = connected(live_run(
        "hobby-router",
        ControllerId::Linuxcnc,
        "grblhal-3axis.nc",
    ));
    ask(&mut h, Intent::ToggleStart);
    choose(&mut h, |screen, sim| {
        screen.select_machine("probe-router", sim);
    });
    ask(&mut h, Intent::OpenSetup);
    assert!(screen(&h).opening);
    h.feed(ServerMessage::Error {
        code: ErrorCode::Config,
        text: "a machine with a tool setter, a touch plate or limit switches needs --controller grblhal, not linuxcnc"
            .to_owned(),
    });
    let screen = screen(&h);
    assert!(screen.shown && !screen.opening);
    assert!(
        screen
            .refused
            .unwrap()
            .text
            .contains("needs --controller grblhal")
    );
}

/// A change of the screen's choices that is not the machine.
type Change = fn(&mut StartScreen, &Sim);

// ---- 39: every other change is one Open without a job -------------------------------------------------------------------------

#[test]
fn c39_another_controller_the_pace_or_the_file_sends_one_open_without_a_job() {
    let changes: [(&str, Change); 3] = [
        ("controller", |screen, sim| {
            screen.choose(Choice::Controller(ControllerId::Linuxcnc), sim);
        }),
        ("pace", |screen, _| screen.set_pace(Pace::Fast)),
        ("file", |screen, _| screen.choose_file("m0-change.nc")),
    ];
    for (what, change) in changes {
        let mut h = connected(live_run(
            "hobby-router",
            ControllerId::Grblhal,
            "plate-at-job.nc",
        ));
        // The Linux controller is not built in the fixture: build it for this case.
        if what == "controller" {
            let mut message = live_run("hobby-router", ControllerId::Grblhal, "plate-at-job.nc");
            if let ServerMessage::Hello { controllers, .. } = &mut message {
                *controllers = crate::start_s9ke::controllers(&[
                    ControllerId::Grblhal,
                    ControllerId::Linuxcnc,
                ]);
            }
            h.feed(message);
        }
        ask(&mut h, Intent::ToggleStart);
        choose(&mut h, change);
        ask(&mut h, Intent::OpenSetup);
        let sent = h.sent();
        assert!(configures(&sent).is_empty(), "{what}: {sent:?}");
        let [ClientMessage::Open { machine, job, .. }] = opens(&sent)[..] else {
            panic!("{what}: one Open expected: {sent:?}")
        };
        assert_eq!(machine, "hobby-router", "{what}");
        assert_eq!(*job, None, "{what}: the job is kept by the server");
    }
}

#[test]
fn c39_the_machine_together_with_another_choice_is_one_open() {
    let mut h = connected(recorded_run("hobby-router", "3axis-lines.events.txt.gz"));
    ask(&mut h, Intent::ToggleStart);
    choose(&mut h, |screen, sim| {
        screen.select_machine("atc-router", sim);
        screen.choose_file("3axis-fast-a.events.txt.gz");
    });
    ask(&mut h, Intent::OpenSetup);
    let sent = h.sent();
    assert_eq!(
        (configures(&sent).len(), opens(&sent).len()),
        (0, 1),
        "{sent:?}"
    );
}

#[test]
fn c39_a_library_picked_for_this_open_makes_it_an_open_not_a_configure() {
    let mut h = connected(recorded_run("hobby-router", "3axis-lines.events.txt.gz"));
    ask(&mut h, Intent::ToggleStart);
    choose(&mut h, |screen, sim| {
        screen.select_machine("atc-router", sim);
        screen.tools_pick = Some("atc-tools".to_owned());
    });
    ask(&mut h, Intent::OpenSetup);
    let sent = h.sent();
    let [ClientMessage::Open { tools, .. }] = opens(&sent)[..] else {
        panic!("{sent:?}")
    };
    assert_eq!(tools.as_deref(), Some("atc-tools"));
}

#[test]
fn c39_unsaved_tools_ask_discard_changes_first_for_an_open_and_for_a_configure() {
    for machine_only in [false, true] {
        let mut h = connected(recorded_run("hobby-router", "3axis-lines.events.txt.gz"));
        let mut message = recorded_run("hobby-router", "3axis-lines.events.txt.gz");
        if let ServerMessage::Hello { library, .. } = &mut message {
            *library = Some(LibraryInfo {
                name: Some("hobby-tools".to_owned()),
                title: "Hobby".to_owned(),
                dirty: true,
            });
        }
        h.feed(message);
        ask(&mut h, Intent::ToggleStart);
        choose(&mut h, |screen, sim| {
            screen.select_machine("atc-router", sim);
            if !machine_only {
                screen.choose_file("3axis-fast-a.events.txt.gz");
            }
        });
        ask(&mut h, Intent::OpenSetup);
        assert!(h.sent().is_empty(), "nothing is sent before Discard");
        assert_eq!(screen(&h).discard, Some(None));
        // Enter, or Open again, does not answer the question.
        ask(&mut h, Intent::OpenSetup);
        ask(&mut h, Intent::ServerPrimary);
        assert!(h.sent().is_empty());
        // Cancel keeps the screen and the choices.
        ask(&mut h, Intent::CancelDiscard);
        assert_eq!(screen(&h).discard, None);
        assert!(screen(&h).shown && screen(&h).machine.as_deref() == Some("atc-router"));
        // Discard sends the one message.
        ask(&mut h, Intent::OpenSetup);
        ask(&mut h, Intent::ConfirmDiscard);
        let sent = h.sent();
        assert_eq!(
            (configures(&sent).len(), opens(&sent).len()),
            if machine_only { (1, 0) } else { (0, 1) },
            "{sent:?}"
        );
        assert_eq!(screen(&h).discard, None);
    }
}

#[test]
fn c39_a_dirty_job_and_a_recent_setup_with_a_job_ask_discard_changes_and_without_a_job_do_not() {
    let mut h = connected(recorded_run("hobby-router", "3axis-lines.events.txt.gz"));
    let mut message = recorded_run("hobby-router", "3axis-lines.events.txt.gz");
    if let ServerMessage::Hello { job, .. } = &mut message {
        *job = JobInfo {
            name: Some("probe-demo".to_owned()),
            dirty: true,
            ..JobInfo::default()
        };
    }
    h.feed(message);
    let recent = |job: Option<&str>| machsim_core::recent::RecentSetup {
        machine: "atc-router".to_owned(),
        controller: None,
        program: None,
        recording: Some("3axis-fast-a.events.txt.gz".to_owned()),
        sender: None,
        job: job.map(str::to_owned),
        pace: Pace::RealTime,
        at: 1,
    };
    ask(&mut h, Intent::ToggleStart);
    h.app.world_mut().resource_mut::<StartScreen>().recent =
        vec![recent(Some("pine-sign")), recent(None)];
    ask(&mut h, Intent::OpenRecent(0));
    assert!(h.sent().is_empty());
    assert_eq!(screen(&h).discard, Some(Some(0)));
    ask(&mut h, Intent::ConfirmDiscard);
    let sent = h.sent();
    let [ClientMessage::Open { job, .. }] = opens(&sent)[..] else {
        panic!("{sent:?}")
    };
    assert_eq!(job.as_deref(), Some("pine-sign"));
    // A recent setup without a job keeps the edited job: nothing is lost, nothing is asked.
    let mut h2 = connected(recorded_run("hobby-router", "3axis-lines.events.txt.gz"));
    let mut dirty = recorded_run("hobby-router", "3axis-lines.events.txt.gz");
    if let ServerMessage::Hello { job, .. } = &mut dirty {
        job.dirty = true;
        job.name = Some("probe-demo".to_owned());
    }
    h2.feed(dirty);
    ask(&mut h2, Intent::ToggleStart);
    h2.app.world_mut().resource_mut::<StartScreen>().recent = vec![recent(None)];
    ask(&mut h2, Intent::OpenRecent(0));
    assert_eq!(opens(&h2.sent()).len(), 1);
}

// ---- 41: a run that runs or holds ---------------------------------------------------------------------------------------------

#[test]
fn c41_a_run_that_runs_or_holds_opens_nothing_by_ctrl_o_the_chip_or_the_machine_button() {
    for state in [LiveState::Running, LiveState::Held] {
        let mut h = connected(live_run(
            "hobby-router",
            ControllerId::Grblhal,
            "plate-at-job.nc",
        ));
        h.feed(ServerMessage::LiveState {
            at_ns: machsim_core::Ns(0),
            state,
        });
        assert!(run_blocks_open(h.sim()));
        for intent in [Intent::ToggleStart, Intent::ChangeMachine] {
            ask(&mut h, intent);
            assert!(!screen(&h).shown, "{state:?} {intent:?}");
            assert!(h.sent().is_empty());
        }
    }
    // In Setup the machine button shows the screen with the machine list focused.
    let mut h = connected(live_run(
        "hobby-router",
        ControllerId::Grblhal,
        "plate-at-job.nc",
    ));
    ask(&mut h, Intent::ChangeMachine);
    let screen = screen(&h);
    assert!(screen.shown && screen.ask_machines && !screen.ask_search);
    assert_eq!(screen.machine.as_deref(), Some("hobby-router"));
}

#[test]
fn c40_the_machine_button_names_the_machine_with_the_tag_file_or_catalog() {
    use machsim_app::ui::machine_button::tag;
    assert_eq!(tag(Some("hobby-router")), "file");
    assert_eq!(tag(Some(ALTMILL)), "catalog");
    assert_eq!(tag(None), "file");
    let _ = StartPlugin;
}

// ---- the screen drawn: the Discard changes? row, the focus, the chip ----------------------------------------------------------

mod drawn {
    use bevy_egui::egui::{Key, Modifiers};
    use machsim_app::controls::Intent;
    use machsim_app::start_screen::StartScreen;
    use machsim_core::stream::ControllerId;

    use crate::start_ui_s9ke::{assert_fits, context, key, run, sim_with, words};

    #[test]
    fn c39_the_discard_row_replaces_the_footer_line_with_two_buttons_that_ask() {
        let sim = sim_with(&[ControllerId::Grblhal]);
        let mut screen = StartScreen::default();
        screen.shown = true;
        screen.select_machine("hobby-router", &sim);
        screen.choose_file("m0-change.nc");
        screen.refuse("program: there is no file /x/m0-change.nc");
        screen.discard = Some(None);
        let ctx = context();
        let (shown, _, _) = run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 4);
        let list = words(&shown);
        assert!(list.contains(&"Discard changes?"), "{list:?}");
        assert!(
            list.contains(&"Discard") && list.contains(&"Cancel"),
            "{list:?}"
        );
        assert!(
            !list.contains(&"program: there is no file /x/m0-change.nc"),
            "the question comes first"
        );
        assert_fits("discard", &shown, (1280.0, 800.0));
        // Esc answers the question and does not close the screen.
        let (_, asked, _) = run(
            &ctx,
            &sim,
            &mut screen,
            key(Key::Escape, Modifiers::NONE),
            (1280.0, 800.0),
            1,
        );
        assert_eq!(asked, [Intent::CancelDiscard]);
        assert!(screen.shown);
    }

    #[test]
    fn c37_a_screen_opened_over_a_run_gives_the_search_the_keyboard() {
        let sim = sim_with(&[ControllerId::Grblhal]);
        let mut screen = StartScreen::default();
        screen.shown = true;
        screen.ask_search = true;
        let ctx = context();
        run(&ctx, &sim, &mut screen, Vec::new(), (1280.0, 800.0), 4);
        assert!(!screen.ask_search, "the field has the focus");
        assert_eq!(
            ctx.memory(bevy_egui::egui::Memory::focused),
            Some(crate::start_ui_s9ke::start_id("start-search"))
        );
    }
}

mod chip_and_button {
    use bevy_egui::egui::Pos2;
    use machsim_app::controls::Intent;
    use machsim_core::stream::{ControllerId, LiveState, ServerMessage};

    use super::{connected, live_run, recorded_run};
    use crate::start_ui_s9ke::click_at;
    use crate::visual_hzak::{Text, Window};

    fn centre(texts: &[Text], starts: &str) -> Pos2 {
        let text = texts
            .iter()
            .find(|text| text.words.starts_with(starts))
            .unwrap_or_else(|| panic!("no text {starts:?}"));
        text.rect.center()
    }

    #[test]
    fn c37_a_click_on_the_chip_asks_for_the_screen() {
        let h = connected(recorded_run("atc-router", "3axis-lines.events.txt.gz"));
        let mut window = Window::new(1280.0, 800.0);
        let texts = window.draw(h.sim());
        let at = centre(&texts, "Recorded");
        window.events = click_at(at);
        window.draw(h.sim());
        assert_eq!(window.asked, [Intent::ToggleStart]);
    }

    #[test]
    fn c37_the_chip_under_the_pointer_is_painted_in_the_hover_colour() {
        use machsim_app::ui::theme;
        let h = connected(recorded_run("atc-router", "3axis-lines.events.txt.gz"));
        let mut window = Window::new(1280.0, 800.0);
        let texts = window.draw(h.sim());
        let at = centre(&texts, "Recorded");
        let chip = |window: &Window| {
            window
                .fills
                .iter()
                .any(|(rect, fill)| *fill == theme::BG_HOVER && rect.contains(at))
        };
        assert!(!chip(&window), "no hover fill without the pointer");
        window.hover(h.sim(), at);
        assert!(chip(&window), "the chip under the pointer is bg.hover");
    }

    #[test]
    fn c41_while_the_run_runs_the_chip_does_not_ask_and_says_why() {
        let mut h = connected(live_run(
            "hobby-router",
            ControllerId::Grblhal,
            "plate-at-job.nc",
        ));
        h.feed(ServerMessage::LiveState {
            at_ns: machsim_core::Ns(0),
            state: LiveState::Running,
        });
        let mut window = Window::new(1280.0, 800.0);
        let texts = window.draw(h.sim());
        let at = centre(&texts, "Live \u{b7} Running");
        window.events = click_at(at);
        window.draw(h.sim());
        assert!(window.asked.is_empty(), "{:?}", window.asked);
        let tips = window.hover(h.sim(), Pos2::new(at.x + 1.0, at.y));
        assert!(
            tips.iter()
                .any(|tip| tip == "stop the run to change the setup"),
            "{tips:?}"
        );
    }

    #[test]
    fn c40_the_machine_button_in_the_files_section_asks_to_change_the_machine() {
        let h = connected(recorded_run("atc-router", "3axis-lines.events.txt.gz"));
        let mut window = Window::new(1280.0, 800.0);
        window.column.show(machsim_app::left_column::LeftTab::Job);
        let texts = window.draw(h.sim());
        let words: Vec<&str> = texts.iter().map(|text| text.words.as_str()).collect();
        assert!(words.contains(&"file"), "the tag: {words:?}");
        let at = centre(&texts, "file");
        window.events = click_at(Pos2::new(at.x - 60.0, at.y));
        window.draw(h.sim());
        assert!(
            window.asked.contains(&Intent::ChangeMachine),
            "{:?}",
            window.asked
        );
    }

    #[test]
    fn c40_a_click_on_the_name_in_the_machine_button_asks_to_change_the_machine() {
        let h = connected(recorded_run("atc-router", "3axis-lines.events.txt.gz"));
        let mut window = Window::new(1280.0, 800.0);
        window.column.show(machsim_app::left_column::LeftTab::Job);
        let texts = window.draw(h.sim());
        // The button names the machine and its tag in one row.
        let tag = centre(&texts, "file");
        let name = texts
            .iter()
            .find(|text| text.words == "atc-router" && (text.rect.center().y - tag.y).abs() < 6.0)
            .unwrap_or_else(|| panic!("the button names the machine"));
        window.events = click_at(name.rect.center());
        window.draw(h.sim());
        assert!(
            window.asked.contains(&Intent::ChangeMachine),
            "the name is part of the button: {:?}",
            window.asked
        );
    }

    #[test]
    fn c41_the_machine_button_of_a_running_run_says_why_on_hover() {
        let mut h = connected(live_run(
            "hobby-router",
            ControllerId::Grblhal,
            "plate-at-job.nc",
        ));
        h.feed(ServerMessage::LiveState {
            at_ns: machsim_core::Ns(0),
            state: LiveState::Running,
        });
        let mut window = Window::new(1280.0, 800.0);
        window.column.show(machsim_app::left_column::LeftTab::Job);
        let texts = window.draw(h.sim());
        // The name of the machine button sits in the row of its tag.
        let tag = centre(&texts, "file");
        let name = texts
            .iter()
            .find(|text| text.words == "hobby-router" && (text.rect.center().y - tag.y).abs() < 6.0)
            .unwrap_or_else(|| panic!("the button names the machine"))
            .rect
            .center();
        let tips = window.hover(h.sim(), name);
        assert!(
            tips.iter()
                .any(|tip| tip == "stop the run to change the setup"),
            "the machine button over the name shows the reason: {tips:?}"
        );
        window.events = click_at(name);
        window.draw(h.sim());
        assert!(window.asked.is_empty(), "{:?}", window.asked);
    }
}

// ---- 42: grblHAL to LinuxCNC on a live run in Setup ---------------------------------------------------------------------------

#[test]
fn c42_the_chip_after_the_hello_of_a_switch_from_grblhal_to_linuxcnc_names_the_new_controller() {
    let mut h = connected(live_run(
        "hobby-router",
        ControllerId::Grblhal,
        "grblhal-3axis.nc",
    ));
    assert_eq!(
        status(h.sim()),
        "Live \u{b7} Setup \u{b7} hobby-router \u{b7} grblHAL \u{b7} grblhal-3axis.nc"
    );
    // The server answers the one Open of criterion 39 with this Hello.
    h.feed(live_run(
        "hobby-router",
        ControllerId::Linuxcnc,
        "grblhal-3axis.nc",
    ));
    assert_eq!(
        status(h.sim()),
        "Live \u{b7} Setup \u{b7} hobby-router \u{b7} LinuxCNC \u{b7} grblhal-3axis.nc"
    );
}

// ---- the screen over a run shows the machine with its variants, and a variant switch is one Configure -------------------------

#[test]
fn c37_a_combination_in_use_is_chosen_with_its_variants_and_changing_one_axis_is_one_configure() {
    const IN_USE: &str = "db:ortur-laser-master-3--lu2-10a--none";
    let (mut h, _) = harness();
    h.event(NetEvent::Connected);
    let mut message = live_run("hobby-router", ControllerId::Grblhal, "grblhal-3axis.nc");
    name_machine(&mut message, IN_USE);
    h.feed(message);
    h.feed(
        machsim_core::catalog::Catalog::load()
            .unwrap()
            .message()
            .unwrap(),
    );
    ask(&mut h, Intent::ToggleStart);
    let shown = screen(&h);
    assert_eq!(shown.machine.as_deref(), Some(IN_USE));
    let row = shown.selected_row(h.sim()).expect("the entry's row");
    assert_eq!(row.id, "db:ortur-laser-master-3");
    choose(&mut h, |screen, sim| screen.choose_variant(1, "y-850", sim));
    ask(&mut h, Intent::OpenSetup);
    assert_eq!(
        h.sent(),
        [ClientMessage::Configure {
            machine: Some("db:ortur-laser-master-3--lu2-10a--y-850".to_owned()),
            tools: None,
            material: None,
            job: None,
        }]
    );
}

#[test]
fn c37_the_tools_drop_down_over_a_run_shows_the_library_in_use_for_the_machine_in_use_and_the_memory_for_another()
 {
    use machsim_core::stream::MachineToolsName;
    let (mut h, _) = harness();
    h.event(NetEvent::Connected);
    let mut message = recorded_run("hobby-router", "3axis-lines.events.txt.gz");
    if let ServerMessage::Hello {
        config, available, ..
    } = &mut message
    {
        // A library chosen by hand; both machines remember another one.
        config.tools = Some("my-tools".to_owned());
        available.tools = ["my-tools", "hobby-tools", "atc-tools"]
            .map(String::from)
            .to_vec();
        available.machine_tools = vec![
            MachineToolsName {
                machine: "hobby-router".to_owned(),
                tools: "hobby-tools".to_owned(),
            },
            MachineToolsName {
                machine: "atc-router".to_owned(),
                tools: "atc-tools".to_owned(),
            },
        ];
    }
    h.feed(message);
    h.feed(catalog_message());
    ask(&mut h, Intent::ToggleStart);
    let sim = h.sim();
    let rows = machsim_app::start_machines::rows(sim);
    let shown = |id: &str| {
        let row = rows.iter().find(|row| row.id == id).unwrap();
        machsim_app::start_tools::shown(row, Some(id), sim, None)
    };
    assert_eq!(shown("hobby-router"), "my-tools", "the Open keeps it");
    assert_eq!(
        shown("atc-router"),
        "atc-tools",
        "the other machine brings its own"
    );
}

// ---- tools shown and picked over a run; stale base on an idle server; the discard question ------------------------------------

fn tools_sim(machine_in_use: &str, chosen: &str) -> (Harness, machsim_app::start_machines::Row) {
    use machsim_core::stream::MachineToolsName;
    let (mut h, _) = harness();
    h.event(NetEvent::Connected);
    let mut message = recorded_run("hobby-router", "3axis-lines.events.txt.gz");
    if let ServerMessage::Hello {
        config,
        available,
        machine_tools,
        ..
    } = &mut message
    {
        config.machine = Some(machine_in_use.to_owned());
        config.tools = Some(chosen.to_owned());
        available.tools = ["my-tools", "other-tools"].map(String::from).to_vec();
        available.machine_tools = vec![
            MachineToolsName {
                machine: "hobby-router".to_owned(),
                tools: "my-tools".to_owned(),
            },
            MachineToolsName {
                machine: "db:some-mill".to_owned(),
                tools: "my-tools".to_owned(),
            },
        ];
        *machine_tools = Some(machsim_core::stream::MachineToolsInfo {
            key: "hobby-router".to_owned(),
            tools: Some(chosen.to_owned()),
            slots: Vec::new(),
            slots_dirty: false,
            tools_from: Some(machsim_core::config::ToolsFrom::Chosen),
        });
    }
    h.feed(message);
    h.feed(catalog_message());
    let row = machsim_app::start_machines::rows(h.sim())
        .into_iter()
        .find(|row| row.id == "hobby-router")
        .unwrap();
    (h, row)
}

#[test]
fn c37_the_remembered_library_can_be_picked_for_the_machine_in_use() {
    let (h, row) = tools_sim("hobby-router", "other-tools");
    let sim = h.sim();
    let machine = Some("hobby-router");
    assert_eq!(
        machsim_app::start_tools::shown(&row, machine, sim, None),
        "other-tools",
        "the Open keeps the library in use"
    );
    // Picking the memory is a pick: the Open must carry it, else the run keeps `other-tools`.
    assert_eq!(
        machsim_app::start_tools::pick_for("my-tools", &row, machine, sim).as_deref(),
        Some("my-tools")
    );
    // Picking what the Open uses anyway asks for nothing.
    assert_eq!(
        machsim_app::start_tools::pick_for("other-tools", &row, machine, sim),
        None
    );
}

#[test]
fn c37_another_combination_of_the_entry_shows_the_memory_the_switch_uses() {
    let (h, row) = tools_sim("db:some-mill--a", "other-tools");
    let sim = h.sim();
    // The same combination keeps the library in use; another one is a machine change and brings the entry's memory.
    assert_eq!(
        machsim_app::start_tools::shown(&row, Some("db:some-mill--a"), sim, None),
        "other-tools"
    );
    assert_eq!(
        machsim_app::start_tools::shown(&row, Some("db:some-mill--b"), sim, None),
        "my-tools"
    );
}

#[test]
fn c38_a_machine_only_difference_over_no_run_is_an_open_and_the_summary_says_no_switch() {
    let mut h = connected(live_run(
        "hobby-router",
        ControllerId::Grblhal,
        "grblhal-3axis.nc",
    ));
    ask(&mut h, Intent::ToggleStart);
    assert!(screen(&h).base.is_some());
    // The run ends: the server answers with an idle `Hello`.
    let mut idle = with_run(None, Source::None);
    name_machine(&mut idle, "hobby-router");
    h.feed(idle);
    assert!(screen(&h).shown, "the idle server shows the screen");
    assert!(screen(&h).base.is_none(), "nothing is left to switch from");
    choose(&mut h, |s, sim| s.select_machine("atc-router", sim));
    let summary = {
        let s = screen(&h);
        s.summary(h.sim())
    };
    assert!(!summary.contains("->"), "{summary}");
    h.sent();
    ask(&mut h, Intent::OpenSetup);
    let sent = h.sent();
    assert!(configures(&sent).is_empty(), "{sent:?}");
}

#[test]
fn c39_selecting_another_recent_setup_withdraws_the_discard_question() {
    let (mut h, _) = harness();
    h.event(NetEvent::Connected);
    h.feed(recorded_run("atc-router", "3axis-lines.events.txt.gz"));
    h.feed(catalog_message());
    let setup = |machine: &str| machsim_core::recent::RecentSetup {
        machine: machine.to_owned(),
        controller: None,
        program: None,
        recording: Some("3axis-lines.events.txt.gz".to_owned()),
        sender: None,
        pace: Pace::RealTime,
        job: None,
        at: 1,
    };
    let mut screen = StartScreen::default();
    screen.recent = vec![setup("hobby-router"), setup("atc-router")];
    screen.discard = Some(Some(0));
    screen.select_recent(1);
    assert_eq!(screen.discard, None, "the question was for another setup");
    screen.discard = Some(Some(0));
    screen.take_recent(&setup("atc-router"));
    assert_eq!(screen.discard, None);
}
