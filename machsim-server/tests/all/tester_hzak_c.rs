//! Tester's black-box checks of spec hzak part C, criteria 31 to 36, for the binary with a socket client, the recorded
//! fixtures and the stand-in firmware, plus the edge cases of the tester's brief: no M6 with a start tool, M6 to the
//! mounted tool, two M6 in a row, a tool missing from the library, Continue without a hold and twice, seek over holds,
//! Stop during a hold then Start, a client leaving a live hold, an ATC machine, M0 in a recorded run.
//! Criterion 37 (the rule file against real grblHAL) and 38 and 39 (the app) are not in this file.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use machsim_core::stream::{
    ClientMessage, ErrorCode, HoldReason, LiveState, ServerMessage, WarningCode,
};

use crate::support::{Client, Server, fixture, positions, root, scratch, stand_in};

/// A copy of `config/` below the scratch directory, with the job `tc` written in it.
fn setup(name: &str, job: &str) -> (PathBuf, PathBuf) {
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
    let dir = scratch(name);
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    std::fs::write(config.join("jobs").join("tc.toml"), job).unwrap();
    (dir, config)
}

/// A job on the hobby router with the tool library of the hobby router, and the given `[tool_change]` lines.
fn job(tool_change: &str) -> String {
    format!(
        "format_version = 1\nmachine = \"hobby-router\"\ntools = \"hobby-tools\"\n\n[tool_change]\n{tool_change}\n"
    )
}

fn recorded(name: &str, events: &Path, toml: &str) -> Server {
    let (dir, config) = setup(name, toml);
    Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--job",
            "tc",
        ],
    )
}

#[derive(Clone, Copy)]
enum Gcode {
    Fixture(&'static str),
    Text(&'static str),
}

fn live(name: &str, gcode: Gcode, toml: &str) -> Server {
    live_with(name, gcode, toml, |_| {})
}

/// [`live`], after `tweak` has changed the copy of the configuration (given its folder).
fn live_with(name: &str, gcode: Gcode, toml: &str, tweak: impl FnOnce(&Path)) -> Server {
    let (dir, config) = setup(name, toml);
    tweak(&config);
    let path = match gcode {
        Gcode::Fixture(name) => fixture(name),
        Gcode::Text(text) => {
            let path = dir.join("prog.nc");
            std::fs::write(&path, text).unwrap();
            path
        }
    };
    Server::start(
        &dir,
        &[
            "--live",
            "--gcode",
            path.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--firmware",
            stand_in().to_str().unwrap(),
            "--job",
            "tc",
        ],
    )
}

/// Reads up to and including the first message that matches `stop`.
fn until(client: &mut Client, stop: impl Fn(&ServerMessage) -> bool) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    loop {
        let message = client.read();
        let done = stop(&message);
        out.push(message);
        if done {
            return out;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hold {
    at: u64,
    reason: HoldReason,
    to: Option<u32>,
    suggested: Option<u32>,
    line: Option<u32>,
}

fn as_hold(message: &ServerMessage) -> Option<Hold> {
    match message {
        ServerMessage::Hold {
            at_ns,
            reason,
            to,
            suggested,
            line,
            ..
        } => Some(Hold {
            at: at_ns.0,
            reason: *reason,
            to: to.map(|t| t.0),
            suggested: suggested.map(|t| t.0),
            line: *line,
        }),
        _ => None,
    }
}

/// Reads until a hold or the end; the hold is the last message when there is one.
fn until_hold_or_end(client: &mut Client) -> (Vec<ServerMessage>, Option<Hold>) {
    let messages = until(client, |m| {
        as_hold(m).is_some() || matches!(m, ServerMessage::Ended { .. })
    });
    let hold = messages.last().and_then(as_hold);
    (messages, hold)
}

/// Reads until a hold, and fails when the run ends first.
fn next_hold(client: &mut Client) -> (Vec<ServerMessage>, Hold) {
    let (messages, hold) = until_hold_or_end(client);
    (
        messages,
        hold.expect("expected a Hold, the run ended first"),
    )
}

fn expect_ended(client: &mut Client) -> Vec<ServerMessage> {
    let messages = until(client, |m| matches!(m, ServerMessage::Ended { .. }));
    assert!(
        matches!(messages.last(), Some(ServerMessage::Ended { .. })),
        "no Ended"
    );
    messages
}

fn holds(messages: &[ServerMessage]) -> Vec<Hold> {
    messages.iter().filter_map(as_hold).collect()
}

fn hello(client: &mut Client) {
    match client.read() {
        ServerMessage::Hello { .. } => {}
        other => panic!("the first message is not Hello: {other:?}"),
    }
}

/// The cells of the stock as the stream sets them (last write wins; a `Reset` clears them to the top).
fn final_stock(messages: &[ServerMessage]) -> BTreeMap<(u32, u32), i32> {
    let mut cells = BTreeMap::new();
    for message in messages {
        match message {
            ServerMessage::Reset { .. } => cells.clear(),
            ServerMessage::StockDelta {
                i0,
                j0,
                w,
                h,
                heights_um,
                ..
            } => {
                assert_eq!(
                    heights_um.len(),
                    (*w * *h) as usize,
                    "a StockDelta with a wrong size"
                );
                for (k, um) in heights_um.iter().enumerate() {
                    let k = k as u32;
                    cells.insert((*i0 + k % *w, *j0 + k / *w), um.0);
                }
            }
            _ => {}
        }
    }
    cells
}

/// The server's `Tool` messages at time zero.
fn tools_at_zero(messages: &[ServerMessage]) -> Vec<(u32, Option<u32>)> {
    messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Tool {
                at_ns,
                tool,
                programmed,
            } if at_ns.0 == 0 => Some((tool.0, programmed.map(|p| p.0))),
            _ => None,
        })
        .collect()
}

/// Program-changing `~` lines the stand-in got, over every run of this server.
fn tildes(server: &Server) -> usize {
    let prefix = format!("machsim-server-{}-", server.child.id());
    let mut count = 0;
    for entry in std::fs::read_dir(std::env::temp_dir()).unwrap() {
        let path = entry.unwrap().path();
        if path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(&prefix)
        {
            let text =
                std::fs::read_to_string(path.join("events.txt.realtime")).unwrap_or_default();
            count += text.lines().filter(|line| *line == "~").count();
        }
    }
    count
}

/// Connects a live server, reads its Hello, sends Start and reads up to the run's `running`.
fn start_live(server: &mut Server) -> Client {
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Start);
    until(&mut client, |m| {
        matches!(
            m,
            ServerMessage::LiveState {
                state: LiveState::Running,
                ..
            }
        )
    });
    client
}

/// Reads until the next Error; it must have `code`. Messages that come first (State, Program) are skipped.
fn expect_error(client: &mut Client, code: ErrorCode) -> String {
    loop {
        let message = client
            .read_within(Duration::from_secs(5))
            .expect("no Error within 5 s");
        if let ServerMessage::Error { code: got, text } = message {
            assert_eq!(got, code, "wrong error code, text {text:?}");
            return text;
        }
    }
}

fn is_error(message: &ServerMessage, code: ErrorCode) -> bool {
    matches!(message, ServerMessage::Error { code: c, .. } if *c == code)
}

/// The events file of the recorded run: a program line in front, then the events of `stdin-min` (no tool change).
fn stdin_min_with_m0(dir: &Path) -> PathBuf {
    let text = std::fs::read_to_string(fixture("stdin-min.events.txt")).unwrap();
    let path = dir.join("m0.events.txt");
    std::fs::write(&path, format!("0 G 1 M0\n{text}")).unwrap();
    path
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 31: the start tool and the mount table, recorded run.

#[test]
fn c31_a_start_tool_is_announced_at_zero_and_none_is_not() {
    let (dir, config) = setup("tc31-start", &job("start_tool = 3\nconfirm = false"));
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            fixture("3axis-lines.events.txt.gz").to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--job",
            "tc",
        ],
    );
    let mut client = server.connect();
    hello(&mut client);
    let before_first_move = until(&mut client, |m| matches!(m, ServerMessage::Position { .. }));
    assert!(
        tools_at_zero(&before_first_move).contains(&(3, None)),
        "no Tool at 0 for the start tool 3: {:?}",
        tools_at_zero(&before_first_move)
    );

    let (dir2, config2) = setup("tc31-none", &job("confirm = false"));
    let mut server2 = Server::start(
        &dir2,
        &[
            "--events",
            fixture("3axis-lines.events.txt.gz").to_str().unwrap(),
            "--config",
            config2.to_str().unwrap(),
            "--job",
            "tc",
        ],
    );
    let mut client2 = server2.connect();
    hello(&mut client2);
    let before2 = until(&mut client2, |m| {
        matches!(m, ServerMessage::Position { .. })
    });
    assert!(
        !tools_at_zero(&before2).iter().any(|(t, _)| *t == 3),
        "a Tool 3 at 0 without a start tool: {:?}",
        tools_at_zero(&before2)
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Criteria 32 and 33: holds in a recorded run, Continue, seek and the mount.

const RECORDED: &str = "3axis-lines.events.txt.gz";

#[test]
fn c32_a_manual_change_holds_the_clock_and_continue_or_play_goes_on() {
    let mut server = recorded("tc32-hold", &fixture(RECORDED), &job("confirm = true"));
    let mut client = server.connect();
    hello(&mut client);
    client.max_and_play();
    let (first, h1) = next_hold(&mut client);
    assert_eq!(h1.reason, HoldReason::ToolChange);
    assert_eq!(h1.to, Some(1), "the first change is to T1");
    assert_eq!(h1.suggested, Some(1));
    assert_eq!(h1.line, None, "a recorded run has no line");
    assert!(
        positions(&first).iter().all(|(t, _)| *t <= h1.at),
        "a Position after the hold time {}",
        h1.at
    );
    // Whatever comes within a second after the hold: a paused State, and no Position.
    let mut after = Vec::new();
    while let Some(m) = client.read_within(Duration::from_millis(300)) {
        after.push(m);
    }
    let paused = after
        .iter()
        .any(|m| matches!(m, ServerMessage::State { playing: false, .. }));
    assert!(paused, "no State paused after the hold: {after:?}");
    assert!(
        positions(&after).is_empty(),
        "a Position while held: {:?}",
        positions(&after)
    );

    client.send(&ClientMessage::Continue { tool: None });
    let (_, h2) = next_hold(&mut client);
    assert_eq!(h2.to, Some(2), "the second change is to T2");
    assert!(h2.at > h1.at, "the second hold is not after the first");
    client.send(&ClientMessage::Continue { tool: None });
    expect_ended(&mut client);
}

#[test]
fn c32_play_after_a_hold_goes_on_to_the_next_change() {
    let mut server = recorded("tc32-play", &fixture(RECORDED), &job("confirm = true"));
    let mut client = server.connect();
    hello(&mut client);
    client.max_and_play();
    let (_, h1) = next_hold(&mut client);
    assert_eq!(h1.to, Some(1));
    client.send(&ClientMessage::Play);
    let (_, h2) = next_hold(&mut client);
    assert_eq!(
        h2.to,
        Some(2),
        "Play after the hold did not reach the second change"
    );
}

#[test]
fn c32_seek_before_a_change_stops_there_again_and_seek_past_it_does_not() {
    let mut server = recorded("tc32-seek", &fixture(RECORDED), &job("confirm = true"));
    let mut client = server.connect();
    hello(&mut client);
    client.max_and_play();
    let (_, h1) = next_hold(&mut client);
    client.send(&ClientMessage::Continue { tool: None });
    let (_, h2) = next_hold(&mut client);
    client.send(&ClientMessage::Continue { tool: None });
    expect_ended(&mut client);

    // Past the first change and before the second: the first change is not stopped at.
    let middle = u64::midpoint(h1.at, h2.at);
    client.send(&ClientMessage::Seek {
        at_ns: middle.cast_signed(),
    });
    client.send(&ClientMessage::Play);
    let (_, next) = next_hold(&mut client);
    assert_eq!(next.to, Some(2), "a seek past T1 stopped at T1 again");
    client.send(&ClientMessage::Continue { tool: None });
    expect_ended(&mut client);

    // Back to the start: the first change stops the clock again.
    client.send(&ClientMessage::Seek { at_ns: 0 });
    client.send(&ClientMessage::Play);
    let (_, again) = next_hold(&mut client);
    assert_eq!(again.to, Some(1), "a seek back did not stop at T1 again");
}

#[test]
fn c34_continue_without_a_hold_is_not_held() {
    let mut server = recorded("tc34-nothold", &fixture(RECORDED), &job("confirm = true"));
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Continue { tool: None });
    expect_error(&mut client, ErrorCode::NotHeld);
}

#[test]
fn c34_continue_with_a_tool_missing_from_the_library_is_bad_message_and_the_hold_stays() {
    let mut server = recorded("tc34-bad", &fixture(RECORDED), &job("confirm = true"));
    let mut client = server.connect();
    hello(&mut client);
    client.max_and_play();
    let (_, h1) = next_hold(&mut client);
    client.send(&ClientMessage::Continue { tool: Some(7) });
    let text = expect_error(&mut client, ErrorCode::BadMessage);
    assert!(text.contains('7'), "the text does not name tool 7: {text}");
    let stray = client.read_within(Duration::from_millis(800));
    assert!(
        stray
            .as_ref()
            .is_none_or(|m| !matches!(m, ServerMessage::Position { .. })),
        "the clock moved after a refused Continue: {stray:?}"
    );
    client.send(&ClientMessage::Continue { tool: None });
    let (_, h2) = next_hold(&mut client);
    assert_eq!(
        h2.to,
        Some(2),
        "the hold at T1 did not stay (h1 at {})",
        h1.at
    );
}

#[test]
fn c33_a_mount_replaces_the_tool_and_the_stock_equals_a_run_started_with_it() {
    // Run A: the mount from the start, no holds.
    let mut a = recorded(
        "tc33-a",
        &fixture(RECORDED),
        &job("confirm = false\n\n[[tool_change.mount]]\nprogram = 2\ntool = 3"),
    );
    let mut client_a = a.connect();
    hello(&mut client_a);
    client_a.max_and_play();
    let all_a = expect_ended(&mut client_a);
    let stock_a = final_stock(&all_a);

    // Run B: the programmed tools, a mount added at the T2 hold.
    let mut b = recorded("tc33-b", &fixture(RECORDED), &job("confirm = true"));
    let mut client = b.connect();
    hello(&mut client);
    client.max_and_play();
    let mut all_b = Vec::new();
    let (m1, h1) = next_hold(&mut client);
    all_b.extend(m1);
    client.send(&ClientMessage::Continue { tool: None });
    let (m2, h2) = next_hold(&mut client);
    all_b.extend(m2);
    assert_eq!(h2.to, Some(2));
    client.send(&ClientMessage::Continue { tool: Some(3) });
    let after = until(
        &mut client,
        |m| matches!(m, ServerMessage::Tool { tool, .. } if tool.0 == 3),
    );
    all_b.extend(after.clone());
    let tool3 = after.last().unwrap();
    match tool3 {
        ServerMessage::Tool {
            tool, programmed, ..
        } => {
            assert_eq!(tool.0, 3);
            assert_eq!(
                programmed.map(|p| p.0),
                Some(2),
                "Tool does not carry programmed 2"
            );
        }
        other => panic!("not a Tool: {other:?}"),
    }
    let rest = expect_ended(&mut client);
    all_b.extend(rest);
    // The whole grid is sent after a Reset at the top height; only the cells below the top are the cut.
    let cut_only = |cells: BTreeMap<(u32, u32), i32>| -> BTreeMap<(u32, u32), i32> {
        let top = cells.values().copied().max().unwrap_or(0);
        cells.into_iter().filter(|(_, v)| *v != top).collect()
    };
    let stock_a = cut_only(stock_a);
    let stock_b = cut_only(final_stock(&all_b));
    let differing: Vec<_> = stock_a
        .iter()
        .filter(|(k, v)| stock_b.get(k) != Some(v))
        .chain(stock_b.iter().filter(|(k, _)| !stock_a.contains_key(k)))
        .map(|(k, _)| *k)
        .collect();
    assert!(
        differing.is_empty(),
        "the stock at Ended differs from a run started with the mount in {} cells, first {:?}; holds at {} and {}; a: {} cells, b: {} cells",
        differing.len(),
        &differing[..differing.len().min(8)],
        h1.at,
        h2.at,
        stock_a.len(),
        stock_b.len()
    );

    // The next hold for T2 suggests the mounted tool 3.
    client.send(&ClientMessage::Seek { at_ns: 0 });
    client.send(&ClientMessage::Play);
    let (_, first_again) = next_hold(&mut client);
    assert_eq!(first_again.to, Some(1));
    client.send(&ClientMessage::Continue { tool: None });
    let (_, second_again) = next_hold(&mut client);
    assert_eq!(second_again.to, Some(2));
    assert_eq!(
        second_again.suggested,
        Some(3),
        "the next hold for T2 does not suggest the mounted tool 3"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Edge cases, recorded runs.

#[test]
fn edge_a_program_without_m6_with_a_start_tool_announces_it_and_never_holds() {
    let mut server = recorded(
        "tce-nom6",
        &fixture("stdin-min.events.txt"),
        &job("start_tool = 3\nconfirm = true"),
    );
    let mut client = server.connect();
    hello(&mut client);
    client.max_and_play();
    let messages = until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    assert!(tools_at_zero(&messages).contains(&(3, None)));
    assert!(holds(&messages).is_empty(), "a hold without any M6");
    assert!(matches!(messages.last(), Some(ServerMessage::Ended { .. })));
}

#[test]
fn edge_an_m6_to_the_tool_already_mounted_holds_nothing() {
    // The start tool is T1 and the program's first change asks for T1.
    let mut server = recorded(
        "tce-same",
        &fixture(RECORDED),
        &job("start_tool = 1\nconfirm = true"),
    );
    let mut client = server.connect();
    hello(&mut client);
    client.max_and_play();
    let (_, first) = next_hold(&mut client);
    assert_eq!(
        first.to,
        Some(2),
        "the M6 to T1, already mounted, held (first hold to {:?})",
        first.to
    );
}

#[test]
fn edge_an_atc_machine_never_holds_as_before() {
    let (dir, config) = setup(
        "tce-atc",
        "format_version = 1\nmachine = \"atc-router\"\ntools = \"atc-tools\"\n\n[tool_change]\nconfirm = true\n",
    );
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            fixture(RECORDED).to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--job",
            "tc",
        ],
    );
    let mut client = server.connect();
    hello(&mut client);
    client.max_and_play();
    let messages = expect_ended(&mut client);
    assert!(holds(&messages).is_empty(), "a magazine machine held");
}

#[test]
fn edge_an_m0_in_a_recorded_run_holds_nothing() {
    let (dir, config) = setup("tce-m0", &job("confirm = true"));
    let events = stdin_min_with_m0(&dir);
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--job",
            "tc",
        ],
    );
    let mut client = server.connect();
    hello(&mut client);
    client.max_and_play();
    let messages = expect_ended(&mut client);
    assert!(
        holds(&messages).is_empty(),
        "M0 held a recorded run: {:?}",
        holds(&messages)
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Criteria 35 and 36: live grblHAL, the stand-in firmware.

#[test]
fn c35_live_manual_change_waits_for_continue_and_sends_the_tilde_after_it() {
    let mut server = live(
        "tc35-hold",
        Gcode::Fixture("grblhal-3axis.nc"),
        &job("confirm = true"),
    );
    let mut client = start_live(&mut server);
    let (_, h1) = next_hold(&mut client);
    assert_eq!(h1.reason, HoldReason::ToolChange);
    assert_eq!(h1.to, Some(1));
    assert_eq!(h1.line, Some(4), "the hold does not name the M6 line 4");
    let held = until(&mut client, |m| {
        matches!(
            m,
            ServerMessage::LiveState {
                state: LiveState::Held,
                ..
            }
        )
    });
    assert!(!held.is_empty());
    let before = tildes(&server);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(
        tildes(&server),
        before,
        "a `~` reached the firmware while the run was held"
    );
    client.send(&ClientMessage::Continue { tool: None });
    let deadline = Instant::now() + Duration::from_secs(10);
    while tildes(&server) <= before {
        assert!(Instant::now() < deadline, "no `~` after Continue");
        std::thread::sleep(Duration::from_millis(50));
    }
    let (_, h2) = next_hold(&mut client);
    assert_eq!(h2.to, Some(2));
    assert_eq!(h2.line, Some(33), "the second hold does not name line 33");
    client.send(&ClientMessage::Continue { tool: None });
    expect_ended(&mut client);
}

#[test]
fn c35_live_without_confirm_goes_on_by_itself() {
    let mut server = live(
        "tc35-auto",
        Gcode::Fixture("grblhal-3axis.nc"),
        &job("confirm = false"),
    );
    let mut client = start_live(&mut server);
    let messages = until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    assert!(holds(&messages).is_empty(), "a hold with confirm off");
    assert!(
        tildes(&server) >= 2,
        "the `~` after the M6 lines was not sent"
    );
}

#[test]
fn edge_live_two_m6_in_a_row_hold_twice() {
    let mut server = live(
        "tce-two",
        Gcode::Text("T1 M6\nT2 M6\nG0 X1\n"),
        &job("confirm = true"),
    );
    let mut client = start_live(&mut server);
    let (_, first) = next_hold(&mut client);
    assert_eq!((first.to, first.line), (Some(1), Some(1)));
    client.send(&ClientMessage::Continue { tool: None });
    let (_, second) = next_hold(&mut client);
    assert_eq!((second.to, second.line), (Some(2), Some(2)));
    client.send(&ClientMessage::Continue { tool: None });
    expect_ended(&mut client);
}

#[test]
fn edge_live_an_m0_followed_at_once_by_another_m0_or_an_m6_holds_each_time() {
    let mut server = live(
        "tce-m0-m0",
        Gcode::Text("T1 M6\nM0\nM0\nT2 M6\nG0 X1\n"),
        &job("confirm = true"),
    );
    let mut client = start_live(&mut server);
    let mut seen = Vec::new();
    for (reason, line) in [
        (HoldReason::ToolChange, 1),
        (HoldReason::ProgramPause, 2),
        (HoldReason::ProgramPause, 3),
        (HoldReason::ToolChange, 4),
    ] {
        let (_, hold) = next_hold(&mut client);
        assert_eq!((hold.reason, hold.line), (reason, Some(line)), "{seen:?}");
        seen.push(hold);
        client.send(&ClientMessage::Continue { tool: None });
    }
    expect_ended(&mut client);
}

#[test]
fn edge_live_stop_at_a_hold_ends_the_run_and_a_late_client_is_not_asked_again() {
    let mut server = live(
        "tce-stop-hold",
        Gcode::Text("M3 S12000\nT2 M6\nG0 X1\n"),
        &job("confirm = true"),
    );
    let mut client = start_live(&mut server);
    let (_, hold) = next_hold(&mut client);
    assert_eq!(hold.line, Some(2));
    client.send(&ClientMessage::Stop);
    let after_stop = expect_ended(&mut client);
    // What the firmware did behind the hold (the spindle off of the stop) reaches the client before the end.
    assert!(
        after_stop
            .iter()
            .any(|m| matches!(m, ServerMessage::Spindle { on: false, .. })),
        "no spindle-off between the Stop and the Ended: {after_stop:?}"
    );
    drop(client);
    // A client that joins the ended run is told of no hold: it is over.
    let mut late = None;
    for _ in 0..50 {
        let mut candidate = server.connect();
        match candidate.read_within(Duration::from_secs(2)) {
            Some(ServerMessage::Hello { .. }) => {
                late = Some(candidate);
                break;
            }
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    let mut late = late.expect("no second connection");
    let messages = expect_ended(&mut late);
    assert!(holds(&messages).is_empty(), "{messages:?}");
    assert!(
        !messages.iter().any(|m| matches!(
            m,
            ServerMessage::LiveState {
                state: LiveState::Held,
                ..
            }
        )),
        "{messages:?}"
    );
}

#[test]
fn edge_live_m6_to_the_mounted_tool_holds_once_only() {
    let mut server = live(
        "tce-mounted",
        Gcode::Text("T1 M6\nT1 M6\nG0 X1\n"),
        &job("confirm = true"),
    );
    let mut client = start_live(&mut server);
    let (_, first) = next_hold(&mut client);
    assert_eq!(first.to, Some(1));
    client.send(&ClientMessage::Continue { tool: None });
    let messages = until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    assert!(holds(&messages).is_empty(), "the second M6 to T1 held");
}

#[test]
fn edge_live_a_tool_missing_from_the_library_holds_and_warns() {
    let mut server = live(
        "tce-miss",
        Gcode::Text("T7 M6\nG0 X1\n"),
        &job("confirm = true"),
    );
    let mut client = start_live(&mut server);
    let (before, hold) = next_hold(&mut client);
    assert_eq!(hold.to, Some(7));
    client.send(&ClientMessage::Continue { tool: None });
    let after = expect_ended(&mut client);
    let warned: Vec<&ServerMessage> = before.iter().chain(after.iter()).collect();
    let warning = warned.iter().any(|m| {
        matches!(m, ServerMessage::Warning { code: WarningCode::UnknownTool, text, .. } if text.contains('7'))
    });
    assert!(warning, "no UnknownTool warning naming 7 before the end");
}

#[test]
fn edge_live_continue_after_the_only_hold_and_again_is_not_held() {
    let mut server = live(
        "tce-twice",
        Gcode::Text("T1 M6\nG0 X1\n"),
        &job("confirm = true"),
    );
    let mut client = start_live(&mut server);
    let (_, hold) = next_hold(&mut client);
    assert_eq!(hold.to, Some(1));
    client.send(&ClientMessage::Continue { tool: None });
    client.send(&ClientMessage::Continue { tool: None });
    let messages = until(&mut client, |m| {
        is_error(m, ErrorCode::NotHeld) || matches!(m, ServerMessage::Ended { .. })
    });
    assert!(
        messages.iter().any(|m| is_error(m, ErrorCode::NotHeld)),
        "the second Continue was not refused: {messages:?}"
    );
}

#[test]
fn edge_live_stop_during_a_hold_then_start_holds_again() {
    let mut server = live(
        "tce-stop",
        Gcode::Fixture("grblhal-3axis.nc"),
        &job("confirm = true"),
    );
    let mut client = start_live(&mut server);
    let (_, hold) = next_hold(&mut client);
    assert_eq!(hold.to, Some(1));
    client.send(&ClientMessage::Stop);
    until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    client.send(&ClientMessage::Start);
    let (_, again) = next_hold(&mut client);
    assert_eq!(
        (again.to, again.line),
        (Some(1), Some(4)),
        "the new run did not hold at its first M6"
    );
}

#[test]
fn edge_live_a_client_that_leaves_during_a_hold_finds_the_hold_on_return() {
    let mut server = live(
        "tce-leave",
        Gcode::Fixture("grblhal-3axis.nc"),
        &job("confirm = true"),
    );
    let mut client = start_live(&mut server);
    let (_, hold) = next_hold(&mut client);
    assert_eq!(hold.to, Some(1));
    drop(client);
    let before = tildes(&server);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(
        tildes(&server),
        before,
        "the firmware went on without Continue"
    );

    let mut again = server.connect();
    match again.read() {
        ServerMessage::Hello { live, .. } => {
            assert_eq!(live, Some(LiveState::Held), "Hello does not show the hold");
        }
        other => panic!("first message is not Hello: {other:?}"),
    }
    let shown = until(&mut again, |m| {
        as_hold(m).is_some()
            || matches!(
                m,
                ServerMessage::LiveState {
                    state: LiveState::Held,
                    ..
                }
            )
    });
    assert!(!shown.is_empty());
    again.send(&ClientMessage::Continue { tool: None });
    let (_, second) = next_hold(&mut again);
    assert_eq!(second.to, Some(2));
}

/// Criterion 36: the M0 of `m0-change.nc` (line 9) holds after the M6 of line 3.
fn m0_program(continue_with: Option<u32>) -> Server {
    // The hobby router's manual changer has `change_time_s = 0`, and a change without a wait sends no `ToolChange` (ed3f
    // criterion 1 / m585: a machine with a change time of 0 behaves as before). A hand change at an `M0` is a change of
    // that machine, so this test gives the changer the 2 s a person takes; criterion 36's `ToolChange` is that wait.
    let mut server = live_with(
        if continue_with.is_some() {
            "tc36-tool"
        } else {
            "tc36-plain"
        },
        Gcode::Fixture("m0-change.nc"),
        &job("confirm = true"),
        |config| {
            let file = config.join("machines").join("hobby-router.toml");
            let text = std::fs::read_to_string(&file).unwrap();
            assert!(text.contains("change_time_s = 0"));
            std::fs::write(
                &file,
                text.replace("change_time_s = 0", "change_time_s = 2"),
            )
            .unwrap();
        },
    );
    let mut client = server.connect();
    hello(&mut client);
    client.send(&ClientMessage::Start);
    let mut seen = Vec::new();
    let change = loop {
        match client.read_within(Duration::from_secs(10)) {
            Some(m) => {
                if let Some(h) = as_hold(&m) {
                    seen.push(m);
                    break h;
                }
                seen.push(m);
            }
            None => panic!("no M6 hold within 10 s; messages: {seen:?}"),
        }
    };
    assert_eq!(
        (change.reason, change.to, change.line),
        (HoldReason::ToolChange, Some(1), Some(3))
    );
    client.send(&ClientMessage::Continue { tool: None });
    // Bounded waits, so that a missing Hold shows what the server did send.
    let mut messages = Vec::new();
    let pause = loop {
        match client.read_within(Duration::from_secs(10)) {
            Some(m) => {
                if let Some(h) = as_hold(&m) {
                    messages.push(m);
                    break h;
                }
                messages.push(m);
            }
            None => panic!(
                "no Hold at the M0 within 10 s; messages after the first Continue: {messages:?}"
            ),
        }
    };
    assert_eq!(
        pause.reason,
        HoldReason::ProgramPause,
        "the M0 hold has the wrong reason"
    );
    assert_eq!(pause.line, Some(9), "the M0 hold does not name line 9");
    assert_eq!(pause.to, None);
    assert_eq!(pause.suggested, None);
    assert!(!messages.is_empty());
    let before = tildes(&server);
    client.send(&ClientMessage::Continue {
        tool: continue_with,
    });
    if let Some(tool) = continue_with {
        let mut change = Vec::new();
        loop {
            let Some(m) = client.read_within(Duration::from_secs(10)) else {
                panic!(
                    "no ToolChange within 10 s after Continue {{ tool: 2 }} at the M0; messages: {change:?}"
                );
            };
            let done = matches!(m, ServerMessage::ToolChange { .. });
            change.push(m);
            if done {
                break;
            }
        }
        match change.last().unwrap() {
            ServerMessage::ToolChange {
                at_ns,
                to,
                programmed,
                ..
            } => {
                assert_eq!(to.0, tool);
                assert_eq!(
                    *programmed, None,
                    "a program pause change has no programmed tool"
                );
                assert_eq!(at_ns.0, pause.at, "the change is not at the hold time");
            }
            other => panic!("not a ToolChange: {other:?}"),
        }
        let tool_msg = until(&mut client, |m| matches!(m, ServerMessage::Tool { .. }));
        assert!(
            matches!(tool_msg.last(), Some(ServerMessage::Tool { tool: t, .. }) if t.0 == tool)
        );
    } else {
        let rest = until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
        assert!(
            !rest
                .iter()
                .any(|m| matches!(m, ServerMessage::ToolChange { .. })),
            "Continue {{}} at the M0 made a tool change"
        );
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while tildes(&server) <= before {
        assert!(Instant::now() < deadline, "no `~` after Continue at the M0");
        std::thread::sleep(Duration::from_millis(50));
    }
    if continue_with.is_some() {
        expect_ended(&mut client);
    }
    server
}

#[test]
fn c36_live_m0_holds_and_continue_with_a_tool_changes_it_at_the_hold_time() {
    m0_program(Some(2));
}

#[test]
fn c36_live_m0_continue_without_a_tool_only_sends_the_tilde() {
    let mut server = m0_program(None);
    let _ = &mut server;
}
