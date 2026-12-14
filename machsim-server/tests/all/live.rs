//! Criteria 15 to 17 with the stand-in firmware (the real simulator test is `#[ignore]`).

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage, Source, SpeedFactor};

use crate::support::{Client, Server, positions, scratch, stand_in};

fn check_run(out: &[ServerMessage]) {
    let shown = positions(out);
    let (_, last) = shown.last().unwrap();
    for (axis, expected) in last.iter().zip([0.0, 0.0, 5.0]) {
        assert!((axis - expected).abs() <= 0.004, "{last:?}");
    }
    assert!(matches!(out.last(), Some(ServerMessage::Ended { .. })));
    let tools: Vec<u32> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Tool { tool, .. } => Some(tool.0),
            _ => None,
        })
        .collect();
    assert_eq!(tools, [1, 2]);
}

/// Reads the `Hello` of a live run, which waits in Setup (spec hzak, Frage pke1), and presses Start.
fn hello_is_live(client: &mut Client) {
    let ServerMessage::Hello {
        source,
        duration_ns,
        controls,
        live,
        ..
    } = client.read()
    else {
        panic!("not a Hello");
    };
    assert_eq!(source, Source::Live);
    assert_eq!(duration_ns, None);
    assert_eq!(live, Some(machsim_core::stream::LiveState::Setup));
    // Start and Stop; a grblHAL run also takes `Continue` (spec hzak part C), the other controllers do not.
    assert_eq!(
        controls[..2],
        [
            machsim_core::stream::Control::Start,
            machsim_core::stream::Control::Stop,
        ]
    );
    assert!(
        controls[2..]
            .iter()
            .all(|control| *control == machsim_core::stream::Control::Continue)
    );
    client.send(&ClientMessage::Start);
}

#[test]
fn c15_a_live_run_streams_positions_and_ends_where_the_program_ends() {
    let mut server = Server::live(&scratch("c15"), "grblhal-3axis.nc", &stand_in());
    let mut client = server.connect();
    hello_is_live(&mut client);
    let out = client.until_ended();
    check_run(&out);
}

#[test]
fn c16_controls_of_a_live_run_are_unsupported_and_change_nothing() {
    let mut server = Server::live(&scratch("c16"), "grblhal-3axis.nc", &stand_in());
    let mut client = server.connect();
    hello_is_live(&mut client);
    for message in [
        ClientMessage::Pause,
        ClientMessage::Speed {
            factor: SpeedFactor::Max,
        },
        ClientMessage::Seek { at_ns: 0 },
    ] {
        client.send(&message);
    }
    let mut errors = 0;
    let mut out = Vec::new();
    loop {
        let message = client.read();
        match &message {
            ServerMessage::Error { code, .. } => {
                assert_eq!(*code, ErrorCode::Unsupported);
                errors += 1;
            }
            ServerMessage::Ended { .. } => {
                out.push(message);
                break;
            }
            _ => out.push(message),
        }
    }
    assert_eq!(errors, 3);
    check_run(&out);
}

#[test]
fn c17_a_late_client_gets_the_path_so_far_and_a_leaving_client_does_not_stop_the_run() {
    let mut server = Server::live(&scratch("c17"), "grblhal-3axis.nc", &stand_in());
    let mut first = server.connect();
    hello_is_live(&mut first);
    drop(first); // leaves at once
    std::thread::sleep(Duration::from_secs(1));
    let mut late = loop {
        let mut client = server.connect();
        match client.read() {
            ServerMessage::Hello { .. } => break client,
            ServerMessage::Error {
                code: ErrorCode::Busy,
                ..
            } => {
                std::thread::sleep(Duration::from_millis(50));
            }
            other => panic!("{other:?}"),
        }
    };
    let out = late.until_ended();
    check_run(&out);
    // History first: a Reset before the first Position unless the run had not started.
    let first_position = out
        .iter()
        .position(|m| matches!(m, ServerMessage::Position { .. }));
    let reset = out
        .iter()
        .position(|m| matches!(m, ServerMessage::Reset { .. }));
    if let Some(reset) = reset {
        assert!(reset < first_position.unwrap());
    }
}

#[test]
fn c17_a_firmware_that_exits_early_gives_an_error_and_a_failing_server() {
    let dir = scratch("c17-exit");
    let script = dir.join("dying_firmware.py");
    std::fs::write(
        &script,
        r#"#!/usr/bin/env python3
import socket, sys, time
port = int(sys.argv[sys.argv.index("-p") + 1])
open(sys.argv[sys.argv.index("-E") + 1], "a").close()  # appends, like the patched firmware
s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(("127.0.0.1", port)); s.listen(1)
c, _ = s.accept()
for line in c.makefile():
    if line.strip() == "" or line.startswith("$"):
        c.sendall(b"ok\r\n")             # the first line and the setup
    else:
        time.sleep(1.5)                  # the program starts; a client connects meanwhile
        sys.exit(3)
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut server = Server::live(&dir, "grblhal-3axis.nc", Path::new(&script));
    let mut client = server.connect();
    hello_is_live(&mut client);
    let error = loop {
        if let ServerMessage::Error { code, text } = client.read() {
            break (code, text);
        }
    };
    assert_eq!(error.0, ErrorCode::Failed);
    assert!(error.1.contains("exited early"), "{}", error.1);
    let (status, stderr) = server.wait(20);
    assert_eq!(status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("exited early"), "{stderr}");
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c15_the_real_simulator_runs_the_program_and_ends_at_the_recorded_position() {
    let firmware = machsim_firmware_io::locate(None).unwrap();
    let dir = scratch("c15-real");
    let gcode = crate::support::fixture("grblhal-3axis.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--firmware",
            firmware.to_str().unwrap(),
            "--speed",
            "0",
        ],
    );
    let mut client = server.connect();
    hello_is_live(&mut client);
    let out = client.until_ended();
    check_run(&out);
}

#[test]
#[ignore = "td2h criterion 14: needs LinuxCNC from scripts/build_linuxcnc.sh and takes about 45 s"]
fn td2h_c14_linuxcnc_runs_the_program_and_the_view_ends_where_it_ends() {
    let dir = scratch("td2h-c14");
    let gcode = crate::support::fixture("grblhal-3axis.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--controller",
            "linuxcnc",
            "--gcode",
            gcode.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    hello_is_live(&mut client);
    let out = client.until_ended();
    check_run(&out);
}

fn fluidnc_stand_in() -> std::path::PathBuf {
    crate::support::root().join("tests/stand-in/fluidnc_stand_in.py")
}

#[test]
fn p08pf_c14_a_live_run_with_the_fluidnc_stand_in_ends_where_the_program_ends() {
    let dir = scratch("08pf-c14");
    let gcode = crate::support::fixture("fluidnc-3axis.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--controller",
            "fluidnc",
            "--gcode",
            gcode.to_str().unwrap(),
            "--firmware",
            fluidnc_stand_in().to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    hello_is_live(&mut client);
    let out = client.until_ended();
    // What the app shows: the final position (the stand-in draws no arc: X0 Y0 Z5), the tool changes 1 and 2 and the
    // stock cut along the path; `check_run` holds the first two.
    check_run(&out);
    let cuts = out
        .iter()
        .filter(|m| matches!(m, ServerMessage::StockDelta { .. }))
        .count();
    assert!(cuts > 0, "no stock cut in the live stream");
}

#[test]
#[ignore = "08pf criterion 14: needs FluidNC from scripts/build_fluidnc.sh"]
fn p08pf_c14_fluidnc_runs_the_program_and_the_view_ends_where_it_ends() {
    let dir = scratch("08pf-c14-real");
    let gcode = crate::support::fixture("fluidnc-3axis.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--controller",
            "fluidnc",
            "--gcode",
            gcode.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    hello_is_live(&mut client);
    let out = client.until_ended();
    let shown = positions(&out);
    let (_, last) = shown.last().unwrap();
    for (axis, expected) in last.iter().zip([0.0, 0.0, 5.0]) {
        assert!((axis - expected).abs() <= 0.004, "{last:?}");
    }
    let tools: Vec<u32> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Tool { tool, .. } => Some(tool.0),
            _ => None,
        })
        .collect();
    assert_eq!(tools, [1, 2]);
}

fn g2core_stand_in() -> std::path::PathBuf {
    crate::support::root().join("tests/stand-in/g2core_stand_in.py")
}

#[test]
fn avqf_c17_a_live_run_with_the_g2core_stand_in_ends_where_the_program_ends() {
    let dir = scratch("avqf-c17");
    let gcode = crate::support::fixture("fluidnc-3axis.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--controller",
            "g2core",
            "--gcode",
            gcode.to_str().unwrap(),
            "--firmware",
            g2core_stand_in().to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    hello_is_live(&mut client);
    let out = client.until_ended();
    // The stand-in draws no arc: the program ends at X0 Y0 Z5, with the tool changes 1 and 2 and the stock cut.
    check_run(&out);
    assert!(
        out.iter()
            .any(|m| matches!(m, ServerMessage::StockDelta { .. })),
        "no stock cut in the live stream"
    );
}

#[test]
#[ignore = "avqf criterion 17: needs g2core from scripts/build_g2core.sh"]
fn avqf_c17_g2core_runs_the_program_and_the_view_ends_within_one_step_of_where_it_ends() {
    let dir = scratch("avqf-c17-real");
    let gcode = crate::support::fixture("fluidnc-3axis.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--controller",
            "g2core",
            "--gcode",
            gcode.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    hello_is_live(&mut client);
    let out = client.until_ended();
    let shown = positions(&out);
    let (_, last) = shown.last().unwrap();
    // g2core ends one step (0.004 mm) over on every axis, see tests/fixtures/README.md.
    for (axis, expected) in last.iter().zip([0.0, 0.0, 5.0]) {
        assert!((axis - expected).abs() <= 0.0041, "{last:?}");
    }
    let tools: Vec<u32> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Tool { tool, .. } => Some(tool.0),
            _ => None,
        })
        .collect();
    assert_eq!(tools, [1, 2]);
    assert!(
        out.iter()
            .any(|m| matches!(m, ServerMessage::StockDelta { .. })),
        "no stock cut in the live stream"
    );
    assert!(matches!(out.last(), Some(ServerMessage::Ended { .. })));
}

/// Issue #63: a firmware that dies right after its last steps is seen by the server while FluidNC's converter may still be
/// behind; the failure path must flush it, so that the view ends where the machine was.
#[test]
fn i63_a_fluidnc_that_dies_late_leaves_every_step_before_the_error() {
    let dir = scratch("i63-fluidnc-dies");
    let gcode = crate::support::fixture("fluidnc-dies-late.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--controller",
            "fluidnc",
            "--gcode",
            gcode.to_str().unwrap(),
            "--firmware",
            fluidnc_stand_in().to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    hello_is_live(&mut client);
    let mut out = Vec::new();
    loop {
        let message = client.read();
        let failed = matches!(message, ServerMessage::Error { .. });
        out.push(message);
        if failed {
            break;
        }
    }
    let last = positions(&out).last().copied().expect("positions");
    assert!(
        (last.1[0] - 5.0).abs() <= 1.0 / 250.0 + 1e-9
            && (last.1[1] - 100.0).abs() <= 1.0 / 250.0 + 1e-9,
        "the last position before the error is {last:?}, the machine was at X 5 Y 100"
    );
}
