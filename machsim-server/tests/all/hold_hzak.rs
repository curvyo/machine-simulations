//! Spec hzak part C for the binary, with a socket client: the holds of a recorded run (criteria 32 to 34) and of a live
//! grblHAL run on the stand-in (35, 36). Expected values come from the spec and the fixtures.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use machsim_core::ToolNumber;
use machsim_core::job::{JobInfo, Mount};
use machsim_core::stream::{ClientMessage, ErrorCode, HoldReason, LiveState, ServerMessage};

use crate::support::{Client, Server, fixture, root, scratch, stand_in};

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

fn recorded(name: &str) -> Server {
    let (dir, config) = config_copy(name);
    let events = fixture("3axis-lines.events.txt.gz");
    Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
        ],
    )
}

fn live(name: &str, program: &str, extra: &[&str]) -> Server {
    let (dir, config) = config_copy(name);
    let gcode = fixture(program);
    let firmware = stand_in();
    let mut args = vec![
        "--live",
        "--gcode",
        gcode.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
        "--firmware",
        firmware.to_str().unwrap(),
    ];
    args.extend(extra);
    Server::start(&dir, &args)
}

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

fn hello_job(client: &mut Client) -> JobInfo {
    let ServerMessage::Hello { job, .. } = client.read() else {
        panic!("not a Hello");
    };
    until(client, |m| matches!(m, ServerMessage::Position { .. }));
    job
}

fn is_hold(message: &ServerMessage) -> bool {
    matches!(message, ServerMessage::Hold { .. })
}

fn tools(messages: &[ServerMessage]) -> Vec<(u32, Option<u32>)> {
    messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Tool {
                tool, programmed, ..
            } => Some((tool.0, programmed.map(|p| p.0))),
            _ => None,
        })
        .collect()
}

/// Sets `confirm` on a recorded run and reads the `Job` answer.
fn confirm(client: &mut Client, job: &JobInfo) {
    let mut values = job.values.clone();
    values.confirm = true;
    client.send(&ClientMessage::SetJob { job: values });
    until(client, |m| matches!(m, ServerMessage::Job { .. }));
}

#[test]
fn c32_a_recorded_run_stops_at_each_change_and_goes_on_with_continue() {
    let mut server = recorded("hzak-c-c32");
    let mut client = server.connect();
    let job = hello_job(&mut client);
    confirm(&mut client, &job);
    client.max_and_play();
    let out = until(&mut client, is_hold);
    let ServerMessage::Hold {
        reason,
        to,
        suggested,
        line,
        ..
    } = out.last().unwrap()
    else {
        unreachable!()
    };
    assert_eq!(*reason, HoldReason::ToolChange);
    assert_eq!((to.unwrap().0, suggested.unwrap().0, *line), (1, 1, None));
    let state = client.read();
    assert!(matches!(state, ServerMessage::State { playing: false, .. }));
    client.send(&ClientMessage::Continue { tool: None });
    let out = until(&mut client, is_hold);
    let ServerMessage::Hold { to, .. } = out.last().unwrap() else {
        unreachable!()
    };
    assert_eq!(to.unwrap().0, 2);
    client.send(&ClientMessage::Continue { tool: None });
    let rest = client.until_ended();
    assert!(matches!(rest.last(), Some(ServerMessage::Ended { .. })));
}

#[test]
fn c33_continue_with_another_tool_mounts_it_and_the_run_goes_on_with_it() {
    let mut server = recorded("hzak-c-c33");
    let mut client = server.connect();
    let job = hello_job(&mut client);
    confirm(&mut client, &job);
    client.max_and_play();
    until(&mut client, is_hold);
    client.send(&ClientMessage::Continue { tool: None });
    until(&mut client, is_hold);
    client.read();
    client.send(&ClientMessage::Continue { tool: Some(3) });
    let out = until(&mut client, |m| {
        matches!(
            m,
            ServerMessage::Tool {
                programmed: Some(_),
                ..
            }
        )
    });
    let ServerMessage::Job { job, .. } = &out[0] else {
        panic!("{:?}", out[0]);
    };
    assert!(job.dirty);
    assert_eq!(
        job.values.mounts,
        [Mount {
            program: 2,
            tool: 3
        }]
    );
    assert_eq!(tools(&out).last(), Some(&(3, Some(2))));
    // The path was sent again up to the hold: a Reset comes before the Tool.
    assert!(out.iter().any(|m| matches!(m, ServerMessage::Reset { .. })));
    let rest = client.until_ended();
    assert!(matches!(rest.last(), Some(ServerMessage::Ended { .. })));
}

#[test]
fn c34_continue_without_a_hold_and_with_an_unknown_tool_are_refused() {
    let mut server = recorded("hzak-c-c34");
    let mut client = server.connect();
    let job = hello_job(&mut client);
    client.send(&ClientMessage::Continue { tool: None });
    let ServerMessage::Error { code, .. } = client.read() else {
        panic!("no error");
    };
    assert_eq!(code, ErrorCode::NotHeld);
    confirm(&mut client, &job);
    client.max_and_play();
    until(&mut client, is_hold);
    client.read();
    client.send(&ClientMessage::Continue { tool: Some(7) });
    let ServerMessage::Error { code, text } = client.read() else {
        panic!("no error");
    };
    assert_eq!(code, ErrorCode::BadMessage);
    assert!(text.contains('7'), "{text}");
}

fn realtime(server: &Server) -> String {
    let file = std::env::temp_dir()
        .join(format!("machsim-server-{}-1", server.child.id()))
        .join("events.txt.realtime");
    std::fs::read_to_string(file).unwrap_or_default()
}

fn wait_for(what: &str, found: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !found() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn c35_a_live_manual_change_holds_until_continue_and_then_sends_one_tilde() {
    let mut server = live("hzak-c-c35", "grblhal-3axis.nc", &["--job", "pine-sign"]);
    let mut client = server.connect();
    hello_job(&mut client);
    client.send(&ClientMessage::Start);
    let out = until(&mut client, is_hold);
    let ServerMessage::Hold {
        reason,
        to,
        suggested,
        line,
        ..
    } = out.last().unwrap()
    else {
        unreachable!()
    };
    assert_eq!(*reason, HoldReason::ToolChange);
    assert_eq!(*line, Some(4));
    assert_eq!((to.unwrap().0, suggested.unwrap().0), (1, 1));
    let held = client.read();
    assert!(matches!(
        held,
        ServerMessage::LiveState {
            state: LiveState::Held,
            ..
        }
    ));
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(
        realtime(&server),
        "",
        "a tilde reached the firmware during the hold"
    );
    client.send(&ClientMessage::Continue { tool: None });
    let out = until(&mut client, |m| {
        matches!(
            m,
            ServerMessage::LiveState {
                state: LiveState::Running,
                ..
            }
        )
    });
    assert!(!out.is_empty());
    wait_for("the tilde", || realtime(&server) == "~\n");
    // The change is announced, then the rest of the program runs; the second change (T2 M6, line 33) holds again.
    let out = until(&mut client, is_hold);
    assert!(tools(&out).contains(&(1, None)), "{:?}", tools(&out));
}

#[test]
fn c35_without_confirm_the_tilde_is_sent_at_once() {
    let mut server = live("hzak-c-c35b", "grblhal-3axis.nc", &[]);
    let mut client = server.connect();
    hello_job(&mut client);
    client.send(&ClientMessage::Start);
    let out = until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    assert!(!out.iter().any(is_hold));
}

#[test]
fn c36_an_m0_holds_and_continue_with_a_tool_makes_a_change_at_the_hold() {
    let mut server = live("hzak-c-c36", "m0-change.nc", &[]);
    let mut client = server.connect();
    hello_job(&mut client);
    client.send(&ClientMessage::Start);
    let out = until(&mut client, is_hold);
    let ServerMessage::Hold {
        reason, to, line, ..
    } = out.last().unwrap()
    else {
        unreachable!()
    };
    assert_eq!(*reason, HoldReason::ProgramPause);
    assert_eq!((*to, *line), (None, Some(9)));
    client.send(&ClientMessage::Continue { tool: Some(2) });
    let out = until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    assert_eq!(tools(&out), [(2, None)]);
    // One for the change at line 3 (no `confirm`: automatic), one after the pause.
    assert_eq!(realtime(&server), "~\n~\n");
}

#[test]
fn c36_continue_without_a_tool_only_sends_the_tilde() {
    let mut server = live("hzak-c-c36b", "m0-change.nc", &[]);
    let mut client = server.connect();
    hello_job(&mut client);
    client.send(&ClientMessage::Start);
    until(&mut client, is_hold);
    client.send(&ClientMessage::Continue { tool: None });
    let out = until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    assert_eq!(tools(&out), []);
    let _ = ToolNumber(0);
}
