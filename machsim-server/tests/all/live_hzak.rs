//! Spec hzak part B for the binary, with a socket client and the stand-in firmware: a live run waits in Setup,
//! `Start`, `Stop`, the setup lines, the work zero and the rule file (criteria 22 to 26).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use machsim_core::job::{Anchor, JobInfo, JobValues};
use machsim_core::stream::{ClientMessage, Control, ErrorCode, LiveState, ServerMessage, Source};

use crate::support::{Client, Server, fixture, root, scratch, stand_in};

/// A copy of the repository's `config/` below the scratch folder of `name`.
fn config_copy(name: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    (dir, config)
}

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

/// A live server on the stand-in with the copy of `config/` and these extra flags.
fn live(name: &str, extra: &[&str]) -> Server {
    live_program(name, "grblhal-3axis.nc", extra)
}

/// The same with a program that keeps the stand-in busy for seconds (`long-wait.nc`), so that the run is still
/// running when the test acts.
fn live_long(name: &str, extra: &[&str]) -> Server {
    live_program(name, "long-wait.nc", extra)
}

fn live_program(name: &str, program: &str, extra: &[&str]) -> Server {
    let (dir, config) = config_copy(name);
    let gcode = fixture(program);
    let mut args = vec![
        "--live",
        "--gcode",
        gcode.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
    ];
    args.extend(extra);
    let firmware = stand_in();
    args.extend(["--firmware", firmware.to_str().unwrap()]);
    Server::start(&dir, &args)
}

/// The run directory the server made for its `number`th run.
fn run_dir(server: &Server, number: u32) -> PathBuf {
    std::env::temp_dir().join(format!("machsim-server-{}-{number}", server.child.id()))
}

/// The non-blank lines the stand-in received in run `number`, once it has seen the program's first line.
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
        assert!(Instant::now() < end, "the stand-in never got N1: {text:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn hello(client: &mut Client) -> (Option<LiveState>, Vec<Control>, JobInfo, ServerMessage) {
    let message = client.read();
    let ServerMessage::Hello {
        live,
        controls,
        job,
        source,
        ..
    } = message.clone()
    else {
        panic!("not a Hello: {message:?}");
    };
    assert_eq!(source, Source::Live);
    // What follows `Hello` on a connection: the program, the first `Line` and the first `Position`.
    until(client, |m| matches!(m, ServerMessage::Position { .. }));
    (live, controls, job, message)
}

/// Reads until a message matches.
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

fn live_state(state: LiveState) -> impl Fn(&ServerMessage) -> bool {
    move |message| matches!(message, ServerMessage::LiveState { state: seen, .. } if *seen == state)
}

fn error_code(message: &ServerMessage) -> Option<ErrorCode> {
    match message {
        ServerMessage::Error { code, .. } => Some(*code),
        _ => None,
    }
}

/// Whether a process of this run directory is still there (the firmware is started with it as its events path).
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
fn c22_a_live_run_waits_in_setup_with_the_jobs_stock_and_no_firmware() {
    let mut server = live("hzak-b-c22", &["--job", "pine-sign"]);
    let mut client = server.connect();
    let (state, controls, job, hello) = hello(&mut client);
    assert_eq!(state, Some(LiveState::Setup));
    // A grblHAL run also takes `Continue` (spec hzak part C).
    assert_eq!(controls, [Control::Start, Control::Stop, Control::Continue]);
    assert_eq!(job.name.as_deref(), Some("pine-sign"));
    let ServerMessage::Hello { stock, .. } = hello else {
        unreachable!()
    };
    assert_eq!(stock.unwrap().x0.0, 50.0);
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        !run_dir(&server, 1).exists(),
        "a firmware run directory exists in Setup"
    );
    assert!(!firmware_running(&server, 1));
}

#[test]
fn c22_set_job_in_setup_answers_like_a_recorded_run_without_state() {
    let mut server = live("hzak-b-c22-set", &["--job", "pine-sign"]);
    let mut client = server.connect();
    let (.., job, _) = hello(&mut client);
    let mut values: JobValues = job.values;
    values.stock.as_mut().unwrap().x = machsim_core::Mm(73.0);
    client.send(&ClientMessage::SetJob { job: values });
    let out = until(&mut client, live_state(LiveState::Setup));
    let kinds: Vec<&str> = out
        .iter()
        .map(|message| match message {
            ServerMessage::Hello { .. } => "Hello",
            ServerMessage::Program { .. } => "Program",
            ServerMessage::Reset { .. } => "Reset",
            ServerMessage::StockDelta { .. } => "StockDelta",
            ServerMessage::LiveState { .. } => "LiveState",
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        ["Hello", "Program", "Reset", "StockDelta", "LiveState"]
    );
    let ServerMessage::Hello { job, stock, .. } = &out[0] else {
        unreachable!()
    };
    assert!(job.dirty);
    assert_eq!(stock.as_ref().unwrap().x0.0, 73.0);
    // A value out of range keeps the old job.
    let mut bad = job.values.clone();
    bad.stock.as_mut().unwrap().length = machsim_core::Mm(0.0);
    client.send(&ClientMessage::SetJob { job: bad });
    let error = client.read();
    assert_eq!(error_code(&error), Some(ErrorCode::Job), "{error:?}");
}

#[test]
fn c23_start_sends_the_setup_lines_in_order_before_the_program() {
    let mut server = live("hzak-b-c23", &["--job", "pine-sign"]);
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Start);
    let out = until(&mut client, live_state(LiveState::Running));
    assert!(matches!(out[0], ServerMessage::Reset { .. }), "{out:?}");
    let lines = received(&server, 1);
    assert_eq!(
        lines[..5],
        [
            // The machine has no home switches (spec anjs part A1, Frage 8jfp).
            "$22=0",
            "$341=0",
            "M61 Q2",
            "G10 L2 P1 X50.000 Y40.000 Z-42.000",
            lines[4].as_str()
        ]
    );
    assert!(lines[4].starts_with("N1 "), "{lines:?}");
}

#[test]
fn c23_anchor_machine_without_a_start_tool_sends_only_the_setting() {
    let mut server = live("hzak-b-c23-plain", &[]);
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Start);
    let lines = received(&server, 1);
    assert_eq!(lines[..2], ["$22=0", "$341=0"]);
    assert!(lines[2].starts_with("N1 "), "{lines:?}");
}

#[test]
fn c23_while_running_set_job_and_start_answer_error_running() {
    let mut server = live_long("hzak-b-c23-running", &["--job", "pine-sign"]);
    let mut client = server.connect();
    let (.., job, _) = hello(&mut client);
    client.send(&ClientMessage::Start);
    client.send(&ClientMessage::SetJob { job: job.values });
    client.send(&ClientMessage::Start);
    let first = until(&mut client, |m| error_code(m).is_some());
    let second = until(&mut client, |m| error_code(m).is_some());
    for out in [first, second] {
        assert_eq!(
            error_code(out.last().unwrap()),
            Some(ErrorCode::Running),
            "{out:?}"
        );
    }
}

#[test]
fn c24_stop_resets_the_firmware_ends_the_run_and_a_new_start_runs_the_program_again() {
    let mut server = live_long("hzak-b-c24", &["--job", "pine-sign"]);
    let mut client = server.connect();
    let (.., job, _) = hello(&mut client);
    client.send(&ClientMessage::Start);
    until(&mut client, live_state(LiveState::Running));
    received(&server, 1);
    client.send(&ClientMessage::Stop);
    let out = until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    let kinds: Vec<_> = out.iter().rev().take(2).collect();
    assert!(matches!(kinds[0], ServerMessage::Ended { .. }));
    assert!(live_state(LiveState::Ended)(kinds[1]), "{kinds:?}");
    assert!(
        !out.iter().any(|m| matches!(m, ServerMessage::Reset { .. })),
        "the cut stays"
    );
    let file = run_dir(&server, 1).join("events.txt.received");
    assert!(
        std::fs::read_to_string(file)
            .unwrap()
            .lines()
            .any(|l| l == "0x18")
    );
    let end = Instant::now() + Duration::from_secs(5);
    while firmware_running(&server, 1) {
        assert!(
            Instant::now() < end,
            "the firmware is still there 5 s after Stop"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // An edit goes back to Setup with a fresh stock.
    let mut values = job.values;
    values.stock.as_mut().unwrap().x = machsim_core::Mm(60.0);
    client.send(&ClientMessage::SetJob { job: values });
    let out = until(&mut client, live_state(LiveState::Setup));
    assert!(matches!(out[0], ServerMessage::Hello { .. }), "{out:?}");
    // Start again: Reset, and the program from N1 in a new run directory.
    client.send(&ClientMessage::Start);
    let out = until(&mut client, live_state(LiveState::Running));
    assert!(matches!(out[0], ServerMessage::Reset { .. }), "{out:?}");
    let lines = received(&server, 2);
    assert!(lines.iter().any(|l| l.starts_with("N1 ")), "{lines:?}");
    assert_ne!(run_dir(&server, 1), run_dir(&server, 2));
}

#[test]
fn c24_a_run_that_ends_by_itself_ends_in_ended_and_start_works_again() {
    let mut server = live("hzak-b-c24-end", &[]);
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Start);
    let out = until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    let n = out.len();
    assert!(
        live_state(LiveState::Ended)(&out[n - 2]),
        "{:?}",
        &out[n - 2..]
    );
    client.send(&ClientMessage::Start);
    let out = until(&mut client, live_state(LiveState::Running));
    assert!(matches!(out[0], ServerMessage::Reset { .. }));
    let again = until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    assert!(
        again
            .iter()
            .any(|m| matches!(m, ServerMessage::Position { .. }))
    );
}

#[test]
fn c25_every_anchor_gives_the_work_zero_in_hello_and_in_the_g10_line() {
    let cases = [
        (
            Anchor::FrontRight,
            210.0,
            40.0,
            "G10 L2 P1 X210.000 Y40.000 Z-42.000",
        ),
        (
            Anchor::BackLeft,
            50.0,
            130.0,
            "G10 L2 P1 X50.000 Y130.000 Z-42.000",
        ),
        (
            Anchor::BackRight,
            210.0,
            130.0,
            "G10 L2 P1 X210.000 Y130.000 Z-42.000",
        ),
        (
            Anchor::Centre,
            130.0,
            85.0,
            "G10 L2 P1 X130.000 Y85.000 Z-42.000",
        ),
        (
            Anchor::FrontLeft,
            50.0,
            40.0,
            "G10 L2 P1 X50.000 Y40.000 Z-42.000",
        ),
    ];
    // The job starts at `front-left`, so every case changes the anchor and is answered with a new `Hello`.
    let mut server = live_long("hzak-b-c25", &["--job", "pine-sign"]);
    let mut client = server.connect();
    let (.., job, _) = hello(&mut client);
    for (index, (anchor, x, y, line)) in cases.into_iter().enumerate() {
        let mut values = job.values.clone();
        values.anchor = anchor;
        client.send(&ClientMessage::SetJob { job: values });
        let out = until(&mut client, live_state(LiveState::Setup));
        let ServerMessage::Hello { job, .. } = &out[0] else {
            panic!("{out:?}")
        };
        let at = job.origin_point.unwrap();
        assert_eq!((at.x.0, at.y.0, at.z.0), (x, y, -42.0), "{anchor:?}");
        client.send(&ClientMessage::Start);
        let number = u32::try_from(index).unwrap() + 1;
        let lines = received(&server, number);
        assert!(lines.contains(&line.to_owned()), "{anchor:?}: {lines:?}");
        client.send(&ClientMessage::Stop);
        until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    }
}

#[test]
fn c26_the_rule_file_is_written_from_the_job_at_start() {
    let mut server = live(
        "hzak-b-c26",
        &["--job", "probe-demo", "--controller", "grblhal"],
    );
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Start);
    received(&server, 1);
    let rules = std::fs::read_to_string(run_dir(&server, 1).join("events.txt.rules")).unwrap();
    let lines: Vec<&str> = rules.lines().collect();
    assert!(
        lines.contains(&"box 1 16250 6250 23750 13750 -2500"),
        "{rules}"
    );
    assert!(
        lines.contains(&"disc 1 62500 37500 1250 1250 -7500"),
        "{rules}"
    );
}

/// Starts the real simulator on `plate-at-job.nc` with the job `probe-demo`, `edit` applied to the job in Setup.
/// Returns the messages up to the contact or, when there is none, up to the tool's arrival at Z -60 (then stops).
fn real_plate_probe(name: &str, edit: impl Fn(&mut JobValues)) -> Vec<ServerMessage> {
    let (dir, config) = config_copy(name);
    let gcode = fixture("plate-at-job.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--job",
            "probe-demo",
            "--speed",
            "0",
        ],
    );
    let mut client = server.connect();
    let (.., job, _) = hello(&mut client);
    let mut values = job.values;
    edit(&mut values);
    client.send(&ClientMessage::SetJob { job: values });
    client.send(&ClientMessage::Start);
    let mut out = Vec::new();
    loop {
        let message = client.read();
        let done = match &message {
            ServerMessage::Probe {
                triggered: true, ..
            }
            | ServerMessage::Ended { .. }
            | ServerMessage::Error { .. } => true,
            ServerMessage::Position { z, .. } => z.0 <= -59.9,
            _ => false,
        };
        out.push(message);
        if done {
            client.send(&ClientMessage::Stop);
            return out;
        }
    }
}

fn last_position(out: &[ServerMessage]) -> [f64; 3] {
    out.iter()
        .rev()
        .find_map(|message| match message {
            ServerMessage::Position { x, y, z, .. } => Some([x.0, y.0, z.0]),
            _ => None,
        })
        .unwrap()
}

#[test]
#[ignore = "criterion 27: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c27_real_grblhal_the_plate_probe_finds_the_plate_where_the_job_puts_it() {
    let out = real_plate_probe("hzak-b-c27", |_| {});
    assert!(
        out.iter().any(|m| matches!(
            m,
            ServerMessage::Probe {
                triggered: true,
                ..
            }
        )),
        "no contact: {:?}",
        last_position(&out)
    );
    // [PRB:80.000,40.000,-10.000:1]: the contact at the plate of the job, the gauge line 10 mm below the machine's top.
    let at = last_position(&out);
    for (axis, expected) in at.iter().zip([80.0, 40.0, -10.0]) {
        assert!((axis - expected).abs() <= 0.6, "{at:?}");
    }
}

#[test]
#[ignore = "criterion 27: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c27_real_grblhal_with_the_plate_moved_away_the_probe_finds_nothing() {
    let out = real_plate_probe("hzak-b-c27-away", |values| {
        values.plate = Some(machsim_core::job::Point {
            x: machsim_core::Mm(20.0),
            y: machsim_core::Mm(20.0),
        });
    });
    // `ALARM:5` in the firmware: the tool goes the whole 60 mm and no contact is reported.
    assert!(
        !out.iter().any(|m| matches!(
            m,
            ServerMessage::Probe {
                triggered: true,
                ..
            }
        )),
        "a contact with the plate gone"
    );
    assert!(last_position(&out)[2] <= -59.9, "{:?}", last_position(&out));
}
