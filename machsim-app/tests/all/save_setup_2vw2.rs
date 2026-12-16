//! Spec 2vw2 part C, criterion 39 in the app: `SetupSaved` is folded into the state, and the intents of "Save setup as
//! file" become one `SaveSetup`, with "Replace?" first for a name that exists.

use machsim_app::job_edit::{JobIntent, JobUi};
use machsim_app::net::NetEvent;
use machsim_app::setup_save::SetupIntent;
use machsim_core::stream::{
    ClientMessage, Control, ControllerId, ErrorCode, Pace, RunInfo, SenderRequest, ServerMessage,
    Source,
};

use crate::support::{Harness, hello};

fn live_harness() -> Harness {
    let mut harness = Harness::new();
    harness.feed(hello(Source::Live, None, &[Control::Start, Control::Stop]));
    harness
}

#[test]
fn c39_setup_saved_is_folded_with_its_names() {
    let mut harness = live_harness();
    harness.feed(ServerMessage::SetupSaved {
        path: "/c/scenarios/x.toml".to_owned(),
        scenarios: vec!["x".to_owned()],
    });
    let sim = harness.sim();
    assert_eq!(sim.start.saved, Some((1, "/c/scenarios/x.toml".to_owned())));
    assert!(sim.start.scenario_exists(&[], "x"));
    assert!(!sim.start.scenario_exists(&[], "y"));
}

fn with_run(mut harness: Harness) -> Harness {
    let mut message = hello(Source::Live, None, &[Control::Start, Control::Stop]);
    if let ServerMessage::Hello { run, .. } = &mut message {
        *run = Some(RunInfo {
            source: Source::Live,
            controller: Some(ControllerId::Grblhal),
            program: None,
            recording: None,
            pace: Pace::RealTime,
            sender: Some(SenderRequest::default()),
        });
    }
    harness.event(NetEvent::Connected);
    harness.feed(message);
    harness
}

#[test]
fn c39_without_a_run_the_button_and_the_key_do_nothing() {
    let mut harness = live_harness();
    harness.event(NetEvent::Connected);
    let mut job = JobUi::default();
    assert_eq!(
        job.handle(JobIntent::Setup(SetupIntent::Open), harness.sim()),
        []
    );
    assert!(job.setup_save.row.is_none());
}

#[test]
fn c39_the_row_sends_save_setup_and_an_existing_name_asks_first() {
    let mut harness = with_run(Harness::new());
    harness.feed(ServerMessage::SetupSaved {
        path: "/c/scenarios/mine.toml".to_owned(),
        scenarios: vec!["mine".to_owned()],
    });
    let sim = harness.sim();
    let mut job = JobUi::default();
    assert_eq!(job.handle(JobIntent::Setup(SetupIntent::Open), sim), []);
    assert!(job.setup_save.row.is_some());
    let sent = job.handle(
        JobIntent::Setup(SetupIntent::Named("new-one".to_owned())),
        sim,
    );
    assert_eq!(
        sent,
        [ClientMessage::SaveSetup {
            name: "new-one".to_owned(),
            replace: false
        }]
    );
    job.handle(JobIntent::Setup(SetupIntent::Open), sim);
    let sent = job.handle(JobIntent::Setup(SetupIntent::Named("mine".to_owned())), sim);
    assert_eq!(sent, []);
    assert_eq!(job.setup_save.replace.as_deref(), Some("mine"));
    let sent = job.handle(JobIntent::Setup(SetupIntent::ConfirmReplace), sim);
    assert_eq!(
        sent,
        [ClientMessage::SaveSetup {
            name: "mine".to_owned(),
            replace: true
        }]
    );
    let sent = job.handle(JobIntent::Setup(SetupIntent::Named("a/b".to_owned())), sim);
    assert_eq!(sent, []);
    assert!(job.setup_save.name_error.is_some());
}

#[test]
fn c39_a_refusal_for_a_file_that_appeared_later_asks_replace_and_yes_sends_replace() {
    let mut harness = with_run(Harness::new());
    let mut job = JobUi::default();
    job.handle(JobIntent::Setup(SetupIntent::Open), harness.sim());
    let sent = job.handle(
        JobIntent::Setup(SetupIntent::Named("late".to_owned())),
        harness.sim(),
    );
    assert_eq!(
        sent,
        [ClientMessage::SaveSetup {
            name: "late".to_owned(),
            replace: false
        }]
    );
    harness.feed(ServerMessage::Error {
        code: ErrorCode::Save,
        text: format!(
            "/c/scenarios/late.toml: {}",
            machsim_core::stream::SETUP_EXISTS
        ),
    });
    let sim = harness.sim();
    assert_eq!(sim.save_error, None, "the job's save row stays quiet");
    job.setup_save.tick(None, sim.start.setup_exists, 1.0);
    assert_eq!(job.setup_save.replace.as_deref(), Some("late"));
    let sent = job.handle(JobIntent::Setup(SetupIntent::ConfirmReplace), sim);
    assert_eq!(
        sent,
        [ClientMessage::SaveSetup {
            name: "late".to_owned(),
            replace: true
        }]
    );
}
