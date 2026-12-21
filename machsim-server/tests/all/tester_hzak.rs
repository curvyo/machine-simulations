//! Tester's black-box checks of spec hzak part B, criteria 22 to 24 and 26 for the binary, with a socket client and the
//! stand-in firmware, plus the edge cases of the tester's brief: Start twice, Stop while idle, Stop and Start again, a
//! client that leaves while the run waits in Setup, a second client, other controllers, a firmware that does not start.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use machsim_core::job::JobInfo;
use machsim_core::stream::{ClientMessage, Control, ErrorCode, LiveState, ServerMessage, Source};

use crate::support::{Client, Server, fixture, root, scratch, stand_in};

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

/// A live server with a private copy of `config/`, the program `program` and the stand-in (or `firmware`).
fn live_with(name: &str, program: &str, firmware: &Path, extra: &[&str]) -> Server {
    let dir = scratch(name);
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    let gcode = fixture(program);
    let mut args: Vec<String> = [
        "--live",
        "--gcode",
        gcode.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
        "--firmware",
        firmware.to_str().unwrap(),
    ]
    .map(str::to_owned)
    .to_vec();
    args.extend(extra.iter().map(|s| (*s).to_owned()));
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    Server::start(&dir, &refs)
}

fn live(name: &str, extra: &[&str]) -> Server {
    live_with(name, "grblhal-3axis.nc", &stand_in(), extra)
}

/// A program that keeps the stand-in busy for seconds, so that the run is still going when the test acts.
fn live_long(name: &str, extra: &[&str]) -> Server {
    live_with(name, "long-wait.nc", &stand_in(), extra)
}

/// The directory the server gives its `number`th firmware run (the stand-in writes `events.txt.received` in it).
fn run_dir(server: &Server, number: u32) -> PathBuf {
    std::env::temp_dir().join(format!("machsim-server-{}-{number}", server.child.id()))
}

/// The lines the stand-in received in run `number`, once it has seen `N1`.
fn received(server: &Server, number: u32) -> Vec<String> {
    let file = run_dir(server, number).join("events.txt.received");
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let lines: Vec<String> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .collect();
        if lines.iter().any(|line| line.starts_with("N1 ")) {
            return lines;
        }
        assert!(Instant::now() < end, "no N1 in run {number}: {text:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Reads up to and including the first message that matches.
fn until(client: &mut Client, found: impl Fn(&ServerMessage) -> bool) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    loop {
        let message = client.read();
        let done = found(&message);
        out.push(message);
        if done {
            return out;
        }
    }
}

fn live_is(state: LiveState) -> impl Fn(&ServerMessage) -> bool {
    move |m| matches!(m, ServerMessage::LiveState { state: seen, .. } if *seen == state)
}

fn is_error(message: &ServerMessage) -> bool {
    matches!(message, ServerMessage::Error { .. })
}

fn error_code(message: &ServerMessage) -> Option<ErrorCode> {
    match message {
        ServerMessage::Error { code, .. } => Some(*code),
        _ => None,
    }
}

/// Reads the `Hello` of a connection and skips what follows it up to the first position.
fn hello(client: &mut Client) -> (Option<LiveState>, Vec<Control>, JobInfo) {
    let first = client.read();
    let ServerMessage::Hello {
        live,
        controls,
        job,
        source,
        ..
    } = first.clone()
    else {
        panic!("the first message of a connection is not Hello: {first:?}");
    };
    assert_eq!(source, Source::Live);
    until(client, |m| matches!(m, ServerMessage::Position { .. }));
    (live, controls, job)
}

/// Whether a process with this run directory in its command line is still there.
fn firmware_running(server: &Server, number: u32) -> bool {
    let needle = run_dir(server, number).display().to_string();
    let found = std::process::Command::new("pgrep")
        .args(["-f", &needle])
        .output()
        .unwrap();
    String::from_utf8_lossy(&found.stdout).lines().any(|pid| {
        pid.trim()
            .parse::<u32>()
            .is_ok_and(|pid| pid != std::process::id())
    })
}

#[test]
fn t22_tester_setup_has_no_firmware_and_set_job_answers_without_state() {
    let mut server = live("tst-b-c22", &["--job", "pine-sign"]);
    let mut client = server.connect();
    let (live, controls, job) = hello(&mut client);
    assert_eq!(live, Some(LiveState::Setup));
    // A grblHAL run also takes `Continue` (spec hzak part C).
    assert_eq!(controls, [Control::Start, Control::Stop, Control::Continue]);
    assert_eq!(job.name.as_deref(), Some("pine-sign"));
    std::thread::sleep(Duration::from_millis(500));
    assert!(!run_dir(&server, 1).exists(), "a firmware run in Setup");
    assert!(!firmware_running(&server, 1));

    let mut values = job.values;
    values.stock.as_mut().unwrap().x = machsim_core::Mm(73.0);
    client.send(&ClientMessage::SetJob { job: values });
    let out = until(&mut client, live_is(LiveState::Setup));
    assert!(
        !out.iter().any(|m| matches!(m, ServerMessage::State { .. })),
        "SetJob in Setup sent a State: {out:?}"
    );
    assert!(out.iter().any(|m| matches!(m, ServerMessage::Reset { .. })));
    let ServerMessage::Hello { stock, job, .. } = &out[0] else {
        panic!("SetJob did not answer with Hello first: {out:?}");
    };
    assert!(job.dirty);
    assert_eq!(stock.as_ref().unwrap().x0.0, 73.0);
    assert!(!run_dir(&server, 1).exists(), "SetJob started firmware");
}

#[test]
fn t23_tester_start_sends_setup_lines_before_n1_in_a_new_run_directory() {
    let mut server = live("tst-b-c23", &["--job", "pine-sign"]);
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Start);
    until(&mut client, live_is(LiveState::Running));
    let lines = received(&server, 1);
    assert_eq!(
        lines[1..4],
        ["$341=0", "M61 Q2", "G10 L2 P1 X50.000 Y40.000 Z-42.000"],
        "{lines:?}"
    );
    assert!(lines[4].starts_with("N1 "), "{lines:?}");
}

#[test]
fn t23_tester_start_twice_answers_error_running_and_starts_no_second_run() {
    let mut server = live_long("tst-b-c23-twice", &["--job", "pine-sign"]);
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Start);
    until(&mut client, live_is(LiveState::Running));
    received(&server, 1);
    client.send(&ClientMessage::Start);
    let out = until(&mut client, is_error);
    assert_eq!(error_code(out.last().unwrap()), Some(ErrorCode::Running));
    assert!(
        !run_dir(&server, 2).exists(),
        "a second firmware run was started"
    );
    // The first run is untouched: the server is still answering and the run still has its stand-in.
    assert!(firmware_running(&server, 1));
}

#[test]
fn t23_tester_while_running_set_job_is_refused_and_the_job_stays() {
    let mut server = live_long("tst-b-c23-set", &["--job", "pine-sign"]);
    let mut client = server.connect();
    let (_, _, job) = hello(&mut client);
    client.send(&ClientMessage::Start);
    until(&mut client, live_is(LiveState::Running));
    let mut edited = job.values;
    edited.stock.as_mut().unwrap().x = machsim_core::Mm(60.0);
    client.send(&ClientMessage::SetJob { job: edited });
    let out = until(&mut client, is_error);
    assert_eq!(error_code(out.last().unwrap()), Some(ErrorCode::Running));
    assert!(
        !out.iter()
            .any(|m| matches!(m, ServerMessage::Hello { .. } | ServerMessage::Reset { .. })),
        "a refused edit changed the stock: {out:?}"
    );
}

#[test]
fn t24_tester_stop_ends_the_run_firmware_is_gone_and_start_runs_again() {
    let mut server = live_long("tst-b-c24", &["--job", "pine-sign"]);
    let mut client = server.connect();
    let (_, _, job) = hello(&mut client);
    client.send(&ClientMessage::Start);
    until(&mut client, live_is(LiveState::Running));
    received(&server, 1);
    client.send(&ClientMessage::Stop);
    let out = until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    assert!(
        out.iter().any(live_is(LiveState::Ended)),
        "no LiveState ended: {out:?}"
    );
    assert!(
        !out.iter().any(|m| matches!(m, ServerMessage::Reset { .. })),
        "Stop reset the stock"
    );
    assert!(
        std::fs::read_to_string(run_dir(&server, 1).join("events.txt.received"))
            .unwrap()
            .lines()
            .any(|l| l == "0x18"),
        "no soft reset 0x18 reached the firmware"
    );
    let end = Instant::now() + Duration::from_secs(5);
    while firmware_running(&server, 1) {
        assert!(
            Instant::now() < end,
            "the firmware is still there 5 s after Stop"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // The cut stays; the next edit goes back to Setup with a fresh stock.
    let mut values = job.values;
    values.stock.as_mut().unwrap().x = machsim_core::Mm(60.0);
    client.send(&ClientMessage::SetJob { job: values });
    until(&mut client, live_is(LiveState::Setup));
    client.send(&ClientMessage::Start);
    let out = until(&mut client, live_is(LiveState::Running));
    assert!(out.iter().any(|m| matches!(m, ServerMessage::Reset { .. })));
    let lines = received(&server, 2);
    assert!(lines.iter().any(|l| l.starts_with("N1 ")), "{lines:?}");
    assert_ne!(run_dir(&server, 1), run_dir(&server, 2));
}

#[test]
fn t24_tester_stop_while_idle_keeps_the_server_up_and_start_still_works() {
    let mut server = live("tst-b-c24-idle", &["--job", "pine-sign"]);
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Stop);
    // Spec silent on the answer: an `Error` or nothing; no run may start from it.
    let answer = client.read_within(Duration::from_secs(2));
    if let Some(message) = &answer {
        assert!(
            !matches!(message, ServerMessage::LiveState { state, .. } if *state == LiveState::Running),
            "{message:?}"
        );
    }
    assert!(
        !run_dir(&server, 1).exists(),
        "Stop in Setup started firmware"
    );
    client.send(&ClientMessage::Start);
    until(&mut client, live_is(LiveState::Running));
    assert!(received(&server, 1).iter().any(|l| l.starts_with("N1 ")));
}

#[test]
fn t24_tester_a_run_that_ends_by_itself_then_stop_is_not_fatal() {
    let mut server = live("tst-b-c24-stop-ended", &[]);
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Start);
    until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    client.send(&ClientMessage::Stop);
    let _ = client.read_within(Duration::from_secs(2));
    client.send(&ClientMessage::Start);
    until(&mut client, live_is(LiveState::Running));
    until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
}

#[test]
fn t22_tester_a_client_that_leaves_in_setup_leaves_the_server_waiting() {
    let mut server = live("tst-b-c22-leave", &["--job", "pine-sign"]);
    {
        let mut client = server.connect();
        hello(&mut client);
    }
    std::thread::sleep(Duration::from_millis(300));
    assert!(server.child.try_wait().unwrap().is_none(), "server exited");
    assert!(!run_dir(&server, 1).exists(), "firmware started in Setup");
    let mut again = server.connect();
    let (live_state, ..) = hello(&mut again);
    assert_eq!(live_state, Some(LiveState::Setup));
    again.send(&ClientMessage::Start);
    until(&mut again, live_is(LiveState::Running));
    received(&server, 1);
}

#[test]
fn t23_tester_a_second_client_is_refused_busy_and_the_first_run_goes_on() {
    // One client at a time (spec b9zd, Proposal): a second connection gets `Error busy` and the run is not touched.
    let mut server = live_long("tst-b-c23-second", &["--job", "pine-sign"]);
    let mut first = server.connect();
    hello(&mut first);
    first.send(&ClientMessage::Start);
    until(&mut first, live_is(LiveState::Running));
    received(&server, 1);
    let mut second = server.connect();
    let refused = second.read();
    assert_eq!(error_code(&refused), Some(ErrorCode::Busy), "{refused:?}");
    first.send(&ClientMessage::Stop);
    until(&mut first, |m| matches!(m, ServerMessage::Ended { .. }));
    // After the first client has gone, a new client gets the Hello in state ended.
    drop(first);
    std::thread::sleep(Duration::from_millis(300));
    let mut third = server.connect();
    let (live_state, ..) = hello(&mut third);
    assert_eq!(live_state, Some(LiveState::Ended));
}

#[test]
fn t26_tester_the_rule_file_appears_at_start_and_not_before() {
    let mut server = live(
        "tst-b-c26",
        &["--job", "probe-demo", "--controller", "grblhal"],
    );
    let mut client = server.connect();
    hello(&mut client);
    assert!(!run_dir(&server, 1).exists());
    let rules = run_dir(&server, 1).join("events.txt.rules");
    client.send(&ClientMessage::Start);
    received(&server, 1);
    let text = std::fs::read_to_string(&rules).expect("no rule file at Start");
    assert!(text.starts_with("machsim-probe 1\n"), "{text}");
    assert!(
        text.lines()
            .any(|l| l == "box 1 16250 6250 23750 13750 -2500"),
        "{text}"
    );
}

#[test]
fn t22_tester_other_controllers_start_in_setup_too() {
    // FluidNC and g2core run on a simulated clock (`--speed 0`), and a machine without a plate or setter is needed.
    for (controller, firmware) in [
        ("fluidnc", root().join("tests/stand-in/fluidnc_stand_in.py")),
        ("g2core", root().join("tests/stand-in/g2core_stand_in.py")),
    ] {
        let name = format!("tst-b-{controller}");
        let mut server = live_with(
            &name,
            "grblhal-3axis.nc",
            &firmware,
            &[
                "--job",
                "pine-sign",
                "--controller",
                controller,
                "--speed",
                "0",
            ],
        );
        let mut client = server.connect();
        let (live_state, controls, _) = hello(&mut client);
        assert_eq!(live_state, Some(LiveState::Setup), "{controller}");
        assert_eq!(controls, [Control::Start, Control::Stop], "{controller}");
        std::thread::sleep(Duration::from_millis(300));
        assert!(
            !run_dir(&server, 1).exists(),
            "{controller}: firmware in Setup"
        );
    }
}

#[test]
fn t23_tester_a_firmware_that_does_not_start_reports_error_failed_and_ends_the_server() {
    // An executable that exits at once: the firmware fails to start on Start (a missing path is refused at launch).
    // Spec b9zd criterion 17 and the plan of hzak ("a firmware that cannot be started or dies is `Error failed` and ends
    // the server, as before") decide this; the tester first expected a return to Setup, which no spec says.
    let failing = Path::new("/bin/false");
    let mut server = live_with(
        "tst-b-nofw",
        "grblhal-3axis.nc",
        failing,
        &["--job", "pine-sign"],
    );
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Start);
    let out = until(&mut client, is_error);
    assert_eq!(
        error_code(out.last().unwrap()),
        Some(ErrorCode::Failed),
        "{out:?}"
    );
    let end = Instant::now() + Duration::from_secs(15);
    let status = loop {
        if let Some(status) = server.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < end, "the server did not end");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(!status.success(), "the server ended with success");
}

#[test]
fn t24_tester_stop_in_the_tail_of_the_program_reaches_the_firmware_at_once() {
    // Every line is acknowledged, the firmware still reports `Run` for 30 s: Stop must send 0x18 and not wait for idle.
    let mut server = live_with(
        "tst-b-tail",
        "tail-run.nc",
        &stand_in(),
        &["--job", "pine-sign"],
    );
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Start);
    until(&mut client, live_is(LiveState::Running));
    let file = run_dir(&server, 1).join("events.txt.received");
    let end = Instant::now() + Duration::from_secs(10);
    while !std::fs::read_to_string(&file).is_ok_and(|text| text.contains("(run 30)")) {
        assert!(Instant::now() < end, "the program was not sent");
        std::thread::sleep(Duration::from_millis(20));
    }
    let stopped = Instant::now();
    client.send(&ClientMessage::Stop);
    let out = until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    assert!(
        stopped.elapsed() < Duration::from_secs(10),
        "Stop took {:?}",
        stopped.elapsed()
    );
    assert!(out.iter().any(live_is(LiveState::Ended)), "{out:?}");
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .lines()
            .any(|l| l == "0x18"),
        "no soft reset 0x18 reached the firmware"
    );
}

#[test]
fn t24_tester_the_events_before_a_failure_reach_the_client_before_the_error() {
    let mut server = live_with(
        "tst-b-late",
        "dies-late.nc",
        &stand_in(),
        &["--job", "pine-sign"],
    );
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Start);
    let out = until(&mut client, is_error);
    assert_eq!(
        error_code(out.last().unwrap()),
        Some(ErrorCode::Failed),
        "{out:?}"
    );
    let moved = out
        .iter()
        .filter(|m| matches!(m, ServerMessage::StockDelta { .. }))
        .count();
    assert!(
        moved > 0,
        "the cut before the failure was not sent: {out:?}"
    );
}

#[test]
fn t24_tester_stop_on_a_linuxcnc_run_ends_it_and_the_server_stays() {
    let firmware = root().join("tests/stand-in/linuxcnc/linuxcnc-env.sh");
    let mut server = live_with(
        "tst-b-lcnc",
        "tail-run.nc",
        &firmware,
        &["--job", "pine-sign", "--controller", "linuxcnc"],
    );
    let mut client = server.connect();
    let (_, _, job) = hello(&mut client);
    client.send(&ClientMessage::Start);
    until(&mut client, live_is(LiveState::Running));
    std::thread::sleep(Duration::from_millis(1500));
    client.send(&ClientMessage::Stop);
    let out = until(&mut client, |m| {
        matches!(m, ServerMessage::Ended { .. } | ServerMessage::Error { .. })
    });
    assert!(
        matches!(out.last(), Some(ServerMessage::Ended { .. })),
        "{out:?}"
    );
    assert!(out.iter().any(live_is(LiveState::Ended)), "{out:?}");
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        server.child.try_wait().unwrap().is_none(),
        "the server exited after Stop"
    );
    // The same server takes a SetJob and goes back to Setup.
    let mut values = job.values;
    values.stock.as_mut().unwrap().x = machsim_core::Mm(60.0);
    client.send(&ClientMessage::SetJob { job: values });
    until(&mut client, live_is(LiveState::Setup));
}
