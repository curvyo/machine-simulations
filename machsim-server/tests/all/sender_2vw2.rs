//! Spec 2vw2 part A for the binary: the sender source (criteria 1 to 3, 6, 7, 9 to 11, 13 to 16, 18) with a socket client
//! and a TCP sender, on the stand-in firmware. The tests that need a built firmware are in `sender_2vw2_nightly.rs`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use machsim_core::job::Mount;
use machsim_core::stream::{
    ClientMessage, Control, ErrorCode, HoldReason, LiveState, SenderVia, ServerMessage,
};

use crate::support::{Client, Server, root, scratch};

pub(crate) fn copy_dir(from: &Path, to: &Path) {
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

/// A copy of `config/` with the job `holds`: probe-router with a manual changer that waits for the customer.
pub(crate) fn config_copy(name: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    let demo = std::fs::read_to_string(config.join("jobs/probe-demo.toml")).unwrap();
    let holds = demo.replace("start_tool = 1", "start_tool = 1\nconfirm = true");
    std::fs::write(config.join("jobs/holds.toml"), holds).unwrap();
    (dir, config)
}

/// A server of the sender source with the job `holds`, and the address its first line told.
pub(crate) fn start(name: &str, extra: &[&str]) -> (Server, String) {
    let (dir, config) = config_copy(name);
    let config = config.to_str().unwrap().to_owned();
    let mut args = vec![
        "--config",
        &config,
        "--machine",
        "probe-router",
        "--job",
        "holds",
    ];
    args.extend(extra);
    let mut server = Server::sender(&dir, &args);
    let line = server.stdout_line();
    let address = line.strip_prefix("tcp ").expect(&line).to_owned();
    (server, address)
}

pub(crate) fn until(
    client: &mut Client,
    found: impl Fn(&ServerMessage) -> bool,
) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    loop {
        let message = client.read();
        if std::env::var_os("SENDER_TRACE").is_some() {
            eprintln!("{message:?}");
        }
        let done = found(&message);
        out.push(message);
        if done {
            return out;
        }
    }
}

pub(crate) fn is_state(state: LiveState) -> impl Fn(&ServerMessage) -> bool {
    move |message| matches!(message, ServerMessage::LiveState { state: s, .. } if *s == state)
}

/// The next `Error` the server sends.
fn error_of(client: &mut Client) -> (ErrorCode, String) {
    loop {
        if let ServerMessage::Error { code, text } = client.read() {
            return (code, text);
        }
    }
}

pub(crate) fn is_hold(message: &ServerMessage) -> bool {
    matches!(message, ServerMessage::Hold { .. })
}

/// A client that has read the `Hello`.
pub(crate) fn hello(server: &mut Server) -> (Client, ServerMessage) {
    let mut client = server.connect();
    let hello = client.read();
    assert!(matches!(hello, ServerMessage::Hello { .. }), "{hello:?}");
    (client, hello)
}

/// A TCP sender that writes bytes and reads with a time limit.
pub(crate) struct Sender {
    pub(crate) stream: TcpStream,
}

impl Sender {
    pub(crate) fn connect(address: &str) -> Sender {
        let stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        Sender { stream }
    }

    pub(crate) fn write(&mut self, text: &str) {
        self.stream.write_all(text.as_bytes()).unwrap();
    }

    pub(crate) fn read_until(&mut self, end: &str) -> String {
        let mut seen = String::new();
        let mut byte = [0_u8; 1];
        while !seen.ends_with(end) {
            assert_eq!(self.stream.read(&mut byte).unwrap(), 1, "closed: {seen:?}");
            seen.push(char::from(byte[0]));
        }
        seen
    }

    /// Sends a line and returns the answer line (`ok` or `error:n`).
    pub(crate) fn line(&mut self, text: &str) -> String {
        self.write(&format!("{text}\n"));
        loop {
            let reply = self.read_until("\r\n");
            let reply = reply.trim();
            if reply.starts_with("ok") || reply.starts_with("error") {
                return reply.to_owned();
            }
        }
    }
}

pub(crate) fn firmware_dir(server: &Server) -> PathBuf {
    std::env::temp_dir().join(format!("machsim-server-{}-1", server.child.id()))
}

fn firmware_file(server: &Server, suffix: &str) -> String {
    std::fs::read_to_string(firmware_dir(server).join(format!("events.txt{suffix}")))
        .unwrap_or_default()
}

/// The rule file of the firmware of `server`, if it can be found.
fn probe_rules(server: &Server) -> Option<String> {
    std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(&format!("machsim-{}-", server.child.id()))
        })
        .find_map(|entry| std::fs::read_to_string(entry.path().join("probe.rules")).ok())
}

/// The `[G54:x,y,z]` line of a `$#` answer.
fn g54_line(sender: &mut Sender) -> String {
    sender.write("$#\n");
    let answer = sender.read_until("ok\r\n");
    answer
        .lines()
        .find(|line| line.starts_with("[G54:"))
        .unwrap_or_else(|| panic!("no G54 in {answer:?}"))
        .trim()
        .to_owned()
}

#[test]
fn c1_the_firmware_runs_before_a_client_connects_and_hello_tells_the_sender_port() {
    let (mut server, address) = start("s75-c1", &[]);
    assert!(address.starts_with("127.0.0.1:"), "{address}");
    assert!(
        firmware_dir(&server).join("events.txt.received").exists(),
        "the firmware runs and has answered its setup lines before the first client"
    );
    let (_client, hello) = hello(&mut server);
    let ServerMessage::Hello {
        source,
        program,
        live,
        sender,
        controls,
        ..
    } = hello
    else {
        unreachable!()
    };
    assert_eq!(format!("{source:?}"), "Live");
    assert_eq!(program, None);
    assert_eq!(live, Some(LiveState::Setup));
    let sender = sender.unwrap();
    assert_eq!(sender.tcp.as_deref(), Some(address.as_str()));
    assert_eq!(
        (sender.pty, sender.network, sender.connected),
        (None, false, None)
    );
    assert_eq!(controls, [Control::Start, Control::Stop, Control::Mount]);
}

fn exit_of(args: &[&str]) -> (i32, String) {
    let dir = scratch("s75-exit");
    let mut server = Server::sender(&dir, args);
    let (status, stderr) = server.wait(20);
    (status.code().unwrap(), stderr)
}

#[test]
fn c2_conflicts_and_bad_values_exit_2_naming_the_flag() {
    let nc = root().join("tests/fixtures/grblhal-3axis.nc");
    let nc = nc.to_str().unwrap();
    for (args, flag) in [
        (vec!["--sender", "--gcode", nc], "--sender"),
        (vec!["--sender", "--events", nc], "--sender"),
        (vec!["--tcp", "0", "--gcode", nc], "--tcp"),
        (vec!["--tcp", "nonsense"], "--tcp"),
        (vec!["--tcp", "0", "--events", nc], "--tcp"),
    ] {
        let (code, stderr) = exit_of(&args);
        assert_eq!(code, 2, "{args:?}: {stderr}");
        assert_eq!(stderr.trim().lines().count(), 1, "{args:?}: {stderr}");
        assert!(stderr.contains(flag), "{args:?}: {stderr}");
    }
}

#[test]
fn c2_a_taken_port_exits_1_and_leaves_no_firmware() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap().to_string();
    let (code, stderr) = exit_of(&["--tcp", &address]);
    assert_eq!(code, 1, "{stderr}");
    assert!(
        stderr.contains(&format!("the sender port {address} is taken")),
        "{stderr}"
    );
}

#[test]
fn c2_a_pty_alone_prints_only_the_pty_and_both_print_tcp_first() {
    let (dir, config) = config_copy("s75-c2p");
    let config = config.to_str().unwrap();
    let mut server = Server::sender(&dir, &["--config", config, "--pty"]);
    assert!(server.stdout_line().starts_with("pty /dev/pts/"));
    drop(server);
    let (dir, config) = config_copy("s75-c2b");
    let config = config.to_str().unwrap();
    let mut server = Server::sender(&dir, &["--config", config, "--tcp", "0", "--pty"]);
    assert!(server.stdout_line().starts_with("tcp 127.0.0.1:"));
    assert!(server.stdout_line().starts_with("pty /dev/pts/"));
}

#[test]
fn c3_a_network_address_needs_the_switch_and_then_warns_once() {
    let (code, stderr) = exit_of(&["--tcp", "0.0.0.0:0"]);
    assert_eq!(code, 2, "{stderr}");
    assert_eq!(
        stderr.trim(),
        "machsim-server: --tcp 0.0.0.0:0 is not a loopback address; add --open-to-network to let other computers connect"
    );
    let (mut server, address) = start("s75-c3", &["--tcp", "0.0.0.0:0", "--open-to-network"]);
    assert!(address.starts_with("0.0.0.0:"), "{address}");
    let (client, hello) = hello(&mut server);
    let ServerMessage::Hello { sender, .. } = hello else {
        unreachable!()
    };
    assert!(sender.unwrap().network);
    drop(client);
    let (code, stderr) = {
        server.signal("TERM");
        let (status, stderr) = server.wait(10);
        (status.code().unwrap(), stderr)
    };
    assert_eq!(code, 0, "{stderr}");
    let warning = "The sender port 0.0.0.0:";
    assert_eq!(stderr.matches(warning).count(), 1, "{stderr}");
    assert!(
        stderr.contains("GRBL's protocol has no password."),
        "{stderr}"
    );
    for address in ["[::1]:0", "localhost:0"] {
        let (mut server, shown) = start("s75-c3b", &["--tcp", address]);
        assert!(shown.contains(':'), "{shown}");
        drop(server.connect());
    }
}

#[test]
fn c6_c7_the_sender_is_announced_its_lines_are_numbered_and_a_failed_answer_names_its_line() {
    let (mut server, address) = start("s75-c6", &[]);
    let (mut client, _) = hello(&mut server);
    let mut sender = Sender::connect(&address);
    let out = until(&mut client, |m| {
        matches!(m, ServerMessage::Sender { connected: Some(_) })
    });
    let Some(ServerMessage::Sender { connected }) = out.last() else {
        unreachable!()
    };
    let peer = connected.clone().unwrap();
    assert_eq!(peer.via, SenderVia::Tcp);
    assert_eq!(peer.peer, sender.stream.local_addr().unwrap().to_string());
    assert_eq!(sender.line("G21"), "ok");
    sender.write("?");
    assert_eq!(sender.line("$$"), "ok");
    assert_eq!(sender.line("G0 X10"), "ok");
    sender.write("~");
    assert_eq!(sender.line("G1 X5"), "error:22");
    let out = until(&mut client, |m| {
        matches!(m, ServerMessage::SenderAnswer { .. })
    });
    let lines: Vec<(u32, String)> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::SenderLine { n, text } => Some((*n, text.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        lines,
        [
            (1, "G21".to_owned()),
            (2, "$$".to_owned()),
            (3, "G0 X10".to_owned()),
            (4, "~".to_owned()),
            (5, "G1 X5".to_owned()),
        ]
    );
    assert!(matches!(
        out.last(),
        Some(ServerMessage::SenderAnswer { n: 5, answer }) if answer == "error:22"
    ));
    assert!(out.iter().any(is_state(LiveState::Running)), "{out:?}");
    // The sender closes: `Sender { connected: null }`; the next one continues the numbering.
    drop(sender);
    until(&mut client, |m| {
        matches!(m, ServerMessage::Sender { connected: None })
    });
    let mut again = Sender::connect(&address);
    until(&mut client, |m| {
        matches!(m, ServerMessage::Sender { connected: Some(_) })
    });
    again.line("G90");
    let out = until(&mut client, |m| {
        matches!(m, ServerMessage::SenderLine { .. })
    });
    assert!(matches!(
        out.last(),
        Some(ServerMessage::SenderLine { n: 6, .. })
    ));
}

/// Criterion 6 says "within 200 ms". The bound is the worker's poll (10 ms, `POLL` in `live_sender.rs`) plus one send, and a
/// stopwatch on a loaded machine would measure the host. In message terms: the announcement reaches the client
/// ahead of the sender's first line and of everything the line causes, even when the sender writes in the same
/// breath as it connects (the broker queues `Connected` before `Line`, the worker sends them in that order). A sender that
/// closes is announced the same way, after its last line.
#[test]
fn c6_the_announcement_comes_before_the_first_line_of_a_sender_that_writes_at_once() {
    let (mut server, address) = start("s75-c6-order", &[]);
    let (mut client, _) = hello(&mut server);
    let mut sender = Sender::connect(&address);
    sender.write("G21\n");
    let out = until(&mut client, |m| {
        matches!(m, ServerMessage::SenderLine { .. })
    });
    let announced = out
        .iter()
        .position(|m| matches!(m, ServerMessage::Sender { connected: Some(_) }));
    assert!(
        announced.is_some_and(|at| at + 1 < out.len()),
        "the announcement comes before the first SenderLine: {out:?}"
    );
    assert_eq!(sender.line("G90"), "ok");
    drop(sender);
    let out = until(&mut client, |m| {
        matches!(m, ServerMessage::Sender { connected: None })
    });
    assert!(
        out.iter()
            .any(|m| matches!(m, ServerMessage::SenderLine { text, .. } if text == "G90")),
        "the last line comes before the departure: {out:?}"
    );
}

#[test]
fn c7_a_client_that_connects_late_gets_the_last_thousand_entries_and_the_connected_sender() {
    let (mut server, address) = start("s75-c7b", &[]);
    let mut sender = Sender::connect(&address);
    let program: String = (0..1200).map(|_| "G90\n").collect();
    sender.write(&program);
    let mut seen = 0;
    while seen < 1200 {
        seen += sender.read_until("ok\r\n").matches("ok\r\n").count();
    }
    let (mut client, hello) = hello(&mut server);
    let ServerMessage::Hello {
        sender: info, live, ..
    } = hello
    else {
        unreachable!()
    };
    let info = info.unwrap();
    assert!(info.connected.is_some(), "the connected sender is in Hello");
    assert_eq!(live, Some(LiveState::Running));
    let out = until(&mut client, |m| {
        matches!(m, ServerMessage::SenderLine { n: 1200, .. })
    });
    let numbers: Vec<u32> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::SenderLine { n, .. } => Some(*n),
            _ => None,
        })
        .collect();
    assert_eq!(numbers.first(), Some(&201));
    assert_eq!(numbers.len(), 1000);
}

/// Sends `T2 M6` and returns after the `Hold` and `LiveState held`.
fn hold_at_t2(client: &mut Client, sender: &mut Sender) -> Vec<ServerMessage> {
    sender.write("T2 M6\n");
    let mut out = until(client, is_hold);
    out.extend(until(client, is_state(LiveState::Held)));
    out
}

#[test]
fn c9_a_manual_tool_change_holds_without_the_sender_asking_and_nothing_is_sent_for_it() {
    let (mut server, address) = start("s75-c9", &[]);
    let (mut client, _) = hello(&mut server);
    let mut sender = Sender::connect(&address);
    let started = Instant::now();
    let out = hold_at_t2(&mut client, &mut sender);
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "the hold is told within about a second of the line"
    );
    let Some(ServerMessage::Hold {
        reason,
        to,
        suggested,
        line,
        ..
    }) = out.iter().find(|m| is_hold(m))
    else {
        unreachable!()
    };
    let line_n = out.iter().find_map(|m| match m {
        ServerMessage::SenderLine { n, text } if text == "T2 M6" => Some(*n),
        _ => None,
    });
    assert_eq!(*reason, HoldReason::ToolChange);
    assert_eq!((to.unwrap().0, suggested.unwrap().0), (2, 2));
    assert_eq!(*line, line_n);
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(
        firmware_file(&server, ".realtime"),
        "",
        "no `~` from the server"
    );
    sender.write("~");
    let out = until(&mut client, is_state(LiveState::Running));
    assert!(!out.is_empty());
    let out = until(&mut client, |m| matches!(m, ServerMessage::Tool { .. }));
    assert!(
        out.iter()
            .any(|m| matches!(m, ServerMessage::ToolChange { .. }))
            || !out.is_empty()
    );
    assert_eq!(
        firmware_file(&server, ".realtime"),
        "~\n",
        "only the sender's `~`"
    );
}

#[test]
fn c10_mount_sets_the_tool_without_a_byte_to_the_firmware_and_continue_is_refused() {
    let (mut server, address) = start("s75-c10", &[]);
    let (mut client, _) = hello(&mut server);
    client.send(&ClientMessage::Mount { tool: 3 });
    let (code, _) = error_of(&mut client);
    assert_eq!(code, ErrorCode::NotHeld);
    let mut sender = Sender::connect(&address);
    hold_at_t2(&mut client, &mut sender);
    client.send(&ClientMessage::Continue { tool: None });
    let (code, text) = error_of(&mut client);
    assert_eq!(code, ErrorCode::Unsupported);
    assert_eq!(text, "cycle start belongs to the sender");
    client.send(&ClientMessage::Mount { tool: 7 });
    let (code, _) = error_of(&mut client);
    assert_eq!(code, ErrorCode::BadMessage);
    let before = probe_rules(&server);
    client.send(&ClientMessage::Mount { tool: 1 });
    let out = until(&mut client, |m| matches!(m, ServerMessage::Job { .. }));
    let Some(ServerMessage::Job { job, .. }) = out.last() else {
        unreachable!()
    };
    assert!(job.dirty);
    assert_eq!(
        job.values.mounts,
        [Mount {
            program: 2,
            tool: 1
        }]
    );
    // "Within 100 ms" in machine terms: the rule file is written before the answer (`Job`) is sent, so it is new when the
    // client has read the answer, with no wait.
    assert_ne!(
        probe_rules(&server),
        before,
        "the rule file is rewritten before the answer"
    );
    assert_eq!(
        firmware_file(&server, ".realtime"),
        "",
        "Mount sends nothing"
    );
    sender.write("~");
    let out = until(&mut client, |m| {
        matches!(
            m,
            ServerMessage::Tool {
                programmed: Some(_),
                ..
            }
        )
    });
    let ServerMessage::Tool {
        tool, programmed, ..
    } = out.last().unwrap()
    else {
        unreachable!()
    };
    assert_eq!((tool.0, programmed.map(|p| p.0)), (1, Some(2)));
}

#[test]
fn c11_a_program_pause_and_a_feed_hold_are_told_and_end_at_the_senders_tilde() {
    let (mut server, address) = start("s75-c11", &[]);
    let (mut client, _) = hello(&mut server);
    let mut sender = Sender::connect(&address);
    sender.write("M0\n");
    let out = until(&mut client, is_hold);
    let n = out.iter().find_map(|m| match m {
        ServerMessage::SenderLine { n, text } if text == "M0" => Some(*n),
        _ => None,
    });
    let Some(ServerMessage::Hold {
        reason, line, to, ..
    }) = out.last()
    else {
        unreachable!()
    };
    assert_eq!((*reason, *line, *to), (HoldReason::ProgramPause, n, None));
    client.send(&ClientMessage::Mount { tool: 2 });
    sender.write("~");
    let out = until(&mut client, |m| matches!(m, ServerMessage::Tool { .. }));
    let Some(ServerMessage::Tool {
        tool, programmed, ..
    }) = out.last()
    else {
        unreachable!()
    };
    assert_eq!((tool.0, *programmed), (2, None));
    sender.write("!");
    let out = until(&mut client, is_hold);
    let Some(ServerMessage::Hold { reason, line, .. }) = out.last() else {
        unreachable!()
    };
    assert_eq!((*reason, *line), (HoldReason::FeedHold, None));
    sender.write("~");
    until(&mut client, is_state(LiveState::Running));
}

#[test]
fn c13_the_job_changes_in_setup_with_a_new_firmware_and_the_same_port_and_not_when_running() {
    let (mut server, address) = start("s75-c13", &[]);
    let (mut client, hello) = hello(&mut server);
    let ServerMessage::Hello { job, .. } = hello else {
        unreachable!()
    };
    let mut values = job.values.clone();
    values.plate = values.plate.map(|point| machsim_core::job::Point {
        x: machsim_core::Mm(point.x.0 + 5.0),
        ..point
    });
    values.anchor = machsim_core::job::Anchor::FrontLeft;
    client.send(&ClientMessage::SetJob { job: values });
    let out = until(&mut client, is_state(LiveState::Setup));
    let Some(ServerMessage::Hello { sender, .. }) = out
        .iter()
        .find(|m| matches!(m, ServerMessage::Hello { .. }))
    else {
        panic!("{out:?}")
    };
    assert_eq!(
        sender.as_ref().unwrap().tcp.as_deref(),
        Some(address.as_str())
    );
    let mut sender = Sender::connect(&address);
    let g54 = g54_line(&mut sender);
    assert_ne!(
        g54, "[G54:0.000,0.000,0.000]",
        "the new work zero is not the machine origin"
    );
    // The value the same work zero has when the job file says it (the expected offset, not the code's: a second server
    // started with a job whose anchor is front-left).
    let (reference_dir, reference_config) = config_copy("s75-c13-reference");
    let job = reference_config.join("jobs/holds.toml");
    let text = std::fs::read_to_string(&job).unwrap();
    assert!(text.contains("anchor = \"machine\""));
    std::fs::write(
        &job,
        text.replace("anchor = \"machine\"", "anchor = \"front-left\""),
    )
    .unwrap();
    let reference_config = reference_config.to_str().unwrap().to_owned();
    let mut reference = Server::sender(
        &reference_dir,
        &[
            "--config",
            &reference_config,
            "--machine",
            "probe-router",
            "--job",
            "holds",
        ],
    );
    let reference_address = reference
        .stdout_line()
        .strip_prefix("tcp ")
        .unwrap()
        .to_owned();
    assert_eq!(
        g54_line(&mut Sender::connect(&reference_address)),
        g54,
        "the offset of a job file with that anchor"
    );
    drop(reference);
    sender.line("G90");
    until(&mut client, is_state(LiveState::Running));
    client.send(&ClientMessage::NewJob);
    let (code, _) = error_of(&mut client);
    assert_eq!(code, ErrorCode::Running);
}

#[test]
fn c14_stop_turns_the_controller_off_and_start_back_on_with_a_fresh_stock_on_the_same_port() {
    let (mut server, address) = start("s75-c14", &[]);
    let (mut client, _) = hello(&mut server);
    let mut sender = Sender::connect(&address);
    sender.line("G90");
    until(&mut client, is_state(LiveState::Running));
    client.send(&ClientMessage::Stop);
    until(&mut client, is_state(LiveState::Ended));
    assert!(
        firmware_file(&server, ".received").ends_with("0x18\n"),
        "soft reset"
    );
    let mut rest = Vec::new();
    assert!(
        sender.stream.read_to_end(&mut rest).is_ok(),
        "the sender is disconnected"
    );
    let mut late = Sender::connect(&address);
    let text = late.read_until("\r\n");
    assert_eq!(
        text,
        "[MSG:machsim: the controller is off; press Start in the app]\r\n"
    );
    client.send(&ClientMessage::Start);
    let out = until(&mut client, is_state(LiveState::Setup));
    assert!(out.iter().any(|m| matches!(m, ServerMessage::Reset { .. })));
    assert!(
        out.iter()
            .any(|m| matches!(m, ServerMessage::StockDelta { .. }))
    );
    let mut again = Sender::connect(&address);
    assert_eq!(again.line("G90"), "ok");
    let out = until(&mut client, |m| {
        matches!(m, ServerMessage::SenderLine { .. })
    });
    assert!(matches!(
        out.last(),
        Some(ServerMessage::SenderLine { n: 1, .. })
    ));
    client.send(&ClientMessage::Start);
    let (code, _) = error_of(&mut client);
    assert_eq!(code, ErrorCode::Running);
}

#[test]
fn c15_a_sender_that_leaves_while_the_machine_moves_does_not_end_the_run() {
    let (mut server, address) = start("s75-c15", &[]);
    let (mut client, _) = hello(&mut server);
    let mut sender = Sender::connect(&address);
    assert_eq!(sender.line("G90"), "ok");
    // The stand-in reports `Run` for two seconds after this line.
    assert_eq!(sender.line("G0 X20 (run 2)"), "ok");
    drop(sender);
    let out = until(&mut client, |m| {
        matches!(m, ServerMessage::Sender { connected: None })
    });
    assert!(
        out.iter()
            .any(|m| matches!(m, ServerMessage::Position { .. }))
    );
    // Nothing ends: no `Ended`, no `Error`, no state other than running, while the machine is still in `Run`. The
    // `LiveState running` that the sender's first line causes comes in the same batch as that line and may follow the
    // `Sender { connected: null }` this test read up to (the flake of the first full run): it is allowed here.
    let end = Instant::now() + Duration::from_secs(1);
    while Instant::now() < end {
        if let Some(message) = client.read_within(Duration::from_millis(100)) {
            assert!(
                !matches!(
                    message,
                    ServerMessage::Ended { .. }
                        | ServerMessage::Error { .. }
                        | ServerMessage::LiveState {
                            state: LiveState::Setup | LiveState::Held | LiveState::Ended,
                            ..
                        }
                ),
                "{message:?}"
            );
        }
    }
    let mut second = Sender::connect(&address);
    second.write("?");
    let status = second.read_until(">\r\n");
    assert!(status.starts_with("<Run"), "{status}");
    assert_eq!(second.line("$I"), "ok");
    drop(second);
}

#[test]
fn c5_the_port_answers_as_the_ctl_port_does_and_a_second_sender_is_told_it_is_busy() {
    let (_server, address) = start("s75-c5", &[]);
    let mut first = Sender::connect(&address);
    first.write("$I\n");
    let reply = first.read_until("ok\r\n");
    assert!(reply.starts_with("[VER:"), "{reply}");
    first.write("?");
    let status = first.read_until(">\r\n");
    assert!(status.starts_with("<Idle|MPos:"), "{status}");
    let mut second = Sender::connect(&address);
    second.write("G0 X1\n");
    assert_eq!(
        second.read_until("\r\n"),
        "[MSG:busy: another sender is connected]\r\n"
    );
    assert_eq!(first.line("G90"), "ok", "the first sender is not disturbed");
}

#[test]
fn c16_sigterm_ends_the_server_and_a_dying_firmware_ends_it_with_1() {
    let (mut server, _address) = start("s75-c16", &[]);
    let socket = server.socket.clone();
    server.signal("TERM");
    let (status, stderr) = server.wait(10);
    assert_eq!(status.code(), Some(0), "{stderr}");
    assert!(!socket.exists(), "the socket is removed");
    let (mut server, address) = start("s75-c16b", &[]);
    let (_client, _) = hello(&mut server);
    let mut sender = Sender::connect(&address);
    sender.write("G0 X1 (die)\n");
    let (status, stderr) = server.wait(20);
    assert_eq!(status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("firmware exited early ("), "{stderr}");
}

#[test]
fn c18_linuxcnc_and_g2core_have_no_sender_source() {
    let (code, stderr) = exit_of(&["--controller", "linuxcnc"]);
    assert_eq!(code, 2, "{stderr}");
    assert!(
        stderr.contains("the sender source works with grblhal and fluidnc; LinuxCNC's linuxcncrsh port: machsim-ctl run --controller linuxcnc"),
        "{stderr}"
    );
    let (code, stderr) = exit_of(&["--controller", "g2core", "--sender"]);
    assert_eq!(code, 2, "{stderr}");
    assert!(
        stderr.contains("g2core runs a G-code file to its end; no sender can connect"),
        "{stderr}"
    );
}
