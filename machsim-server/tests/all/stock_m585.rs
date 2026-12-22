//! Spec m585 criteria 13 to 17 over the socket: stock in `Hello`, `StockDelta` after `Position`, seek, `--no-stock`,
//! the stock flags and their errors, and a late client of a live run.

use std::time::Duration;

use machsim_core::cut::{StockRun, ToolTable};
use machsim_core::stock::{CellRect, DEFAULT_CELL, Stock, StockBox};
use machsim_core::stream::{ClientMessage, ServerMessage, encode_server};
use machsim_core::{ClockRate, FirmwareEvent, Machine, parse_events};

use crate::support::{Client, Server, fixture, run, scratch, stand_in};

fn default_stock() -> Stock {
    Stock::new(StockBox::default_box(), DEFAULT_CELL).unwrap()
}

fn core_run() -> StockRun {
    StockRun::new(&Machine::generic_3axis(), default_stock(), ToolTable::new())
}

fn apply(grid: &mut Stock, message: &ServerMessage) {
    let ServerMessage::StockDelta {
        i0,
        j0,
        w,
        h,
        heights_um,
        ..
    } = message
    else {
        panic!("not a delta: {message:?}");
    };
    let rect = CellRect {
        i0: *i0,
        j0: *j0,
        w: *w,
        h: *h,
    };
    assert!(grid.set_cells(rect, heights_um), "{rect:?}");
}

fn is_delta(message: &ServerMessage) -> bool {
    matches!(message, ServerMessage::StockDelta { .. })
}

/// Reads `Hello`, `State` and the first `Position` (the outputs set at tick 0 come in between); returns the `Hello`.
fn start(client: &mut Client) -> ServerMessage {
    let hello = client.read();
    assert!(matches!(client.read(), ServerMessage::State { .. }));
    loop {
        match client.read() {
            ServerMessage::Position { .. } => break,
            ServerMessage::Tool { .. }
            | ServerMessage::Spindle { .. }
            | ServerMessage::Coolant { .. } => {}
            other => panic!("not a Position: {other:?}"),
        }
    }
    hello
}

#[test]
fn c13_c14_the_client_grid_equals_the_core_stock_at_every_position() {
    let mut server = Server::recorded(&scratch("m585-c13"), "3axis-fast-a.events.txt.gz");
    let mut client = server.connect();
    let ServerMessage::Hello {
        format_version,
        stock,
        ..
    } = start(&mut client)
    else {
        panic!("not a Hello");
    };
    assert_eq!(format_version, 17);
    assert_eq!(stock.unwrap().flat_stock().unwrap(), default_stock());
    let cpu_before = server.cpu_seconds();
    client.max_and_play();
    let out = client.until_ended();
    let cpu = server.cpu_seconds() - cpu_before;
    let events = run("3axis-fast-a.events.txt.gz").events().to_vec();
    let mut grid = default_stock();
    let mut core = core_run();
    let (mut fed, mut first_delta_checked, mut bytes) = (0, false, 0);
    for (index, message) in out.iter().enumerate() {
        match message {
            ServerMessage::Position { at_ns, .. } => {
                if let Some(next) = out.get(index + 1).filter(|m| is_delta(m)) {
                    apply(&mut grid, next);
                }
                let before = core.stock().clone();
                while fed < events.len() && events[fed].at() <= *at_ns {
                    core.apply(&events[fed]).unwrap();
                    fed += 1;
                }
                if !first_delta_checked && core.stock() != &before {
                    assert!(
                        out.get(index + 1).is_some_and(is_delta),
                        "the first Position that changed cells is followed by a delta"
                    );
                    first_delta_checked = true;
                }
                if !out.get(index + 1).is_some_and(is_delta) {
                    assert_eq!(
                        core.stock(),
                        &before,
                        "cells changed without a delta at {at_ns:?}"
                    );
                }
                assert_eq!(grid.heights(), core.stock().heights(), "at {at_ns:?}");
            }
            ServerMessage::StockDelta { .. } => {
                assert!(matches!(out[index - 1], ServerMessage::Position { .. }));
                bytes += encode_server(message).len() + 1;
            }
            _ => {}
        }
    }
    assert!(first_delta_checked);
    let mut whole = core_run();
    whole.feed(&events).unwrap();
    assert_eq!(grid.heights(), whole.stock().heights(), "at Ended");
    println!("deltas {bytes} bytes, server CPU {cpu} s");
    assert!(bytes <= 8_000_000, "{bytes} bytes");
    assert!(cpu <= 4.0, "{cpu} s of server CPU time (whole process)");
}

#[test]
fn c15_seek_sends_reset_the_whole_grid_and_a_replay_repeats_the_bytes() {
    let mut server = Server::recorded(&scratch("m585-c15"), "3axis-fast-a.events.txt.gz");
    let mut client = server.connect();
    start(&mut client);
    let events = run("3axis-fast-a.events.txt.gz").events().to_vec();
    let t = events.last().unwrap().at().0 / 2;
    client.send(&ClientMessage::Seek {
        at_ns: i64::try_from(t).unwrap(),
    });
    assert!(matches!(client.read(), ServerMessage::Reset { at_ns } if at_ns.0 == t));
    let full = client.read();
    let (nx, ny) = (default_stock().nx(), default_stock().ny());
    let ServerMessage::StockDelta {
        i0: 0, j0: 0, w, h, ..
    } = full
    else {
        panic!("not the whole grid: {full:?}");
    };
    assert_eq!((w, h), (nx, ny), "the whole grid");
    let mut grid = default_stock();
    apply(&mut grid, &full);
    let mut core = core_run();
    core.feed(
        &events
            .iter()
            .copied()
            .filter(|e| e.at().0 <= t)
            .collect::<Vec<FirmwareEvent>>(),
    )
    .unwrap();
    assert_eq!(grid.heights(), core.stock().heights());
    // The outputs set at tick 0 (tool, spindle, coolant) may come before the first position.
    loop {
        match client.read() {
            ServerMessage::Position { .. } => break,
            ServerMessage::Tool { .. }
            | ServerMessage::Spindle { .. }
            | ServerMessage::Coolant { .. } => {}
            other => panic!("not a Position: {other:?}"),
        }
    }
    loop {
        let message = client.read();
        assert!(!is_delta(&message), "the path after the grid has no deltas");
        if matches!(message, ServerMessage::State { .. }) {
            break;
        }
    }

    // From the start, twice: the second run after Seek 0 has the same bytes.
    client.send(&ClientMessage::Seek { at_ns: 0 });
    loop {
        if matches!(client.read(), ServerMessage::State { .. }) {
            break;
        }
    }
    client.max_and_play();
    let first: Vec<String> = client.until_ended().iter().map(encode_server).collect();
    client.send(&ClientMessage::Seek { at_ns: 0 });
    let reset = client.read();
    assert!(matches!(reset, ServerMessage::Reset { .. }));
    let flat = client.read();
    let mut grid = default_stock();
    apply(&mut grid, &flat);
    assert_eq!(grid, default_stock(), "the grid at t = 0 is flat");
    loop {
        if matches!(client.read(), ServerMessage::State { .. }) {
            break;
        }
    }
    client.max_and_play();
    let second: Vec<String> = client.until_ended().iter().map(encode_server).collect();
    assert!(first.iter().any(|l| l.contains("StockDelta")));
    assert_eq!(first, second);
}

fn whole_run(server: &mut Server) -> Vec<ServerMessage> {
    let mut client = server.connect();
    let mut out = vec![client.read(), client.read(), client.read()];
    client.max_and_play();
    out.extend(client.until_ended());
    out
}

#[test]
fn c16_no_stock_sends_no_stock_messages_and_the_rest_is_unchanged() {
    let path = fixture("3axis-fast-a.events.txt.gz");
    let path = path.to_str().unwrap();
    let mut plain = Server::start(&scratch("m585-c16a"), &["--events", path, "--no-stock"]);
    let without = whole_run(&mut plain);
    let ServerMessage::Hello { stock, tools, .. } = &without[0] else {
        panic!()
    };
    assert!(stock.is_none() && tools.is_empty());
    assert!(!without.iter().any(is_delta));
    let mut cutting = Server::recorded(&scratch("m585-c16b"), "3axis-fast-a.events.txt.gz");
    let with: Vec<ServerMessage> = whole_run(&mut cutting)
        .into_iter()
        .filter(|m| !is_delta(m))
        .collect();
    let lines = |messages: &[ServerMessage]| -> Vec<String> {
        messages[1..].iter().map(encode_server).collect()
    };
    assert_eq!(lines(&without), lines(&with));
}

#[test]
fn c16_tool_and_stock_flags_reach_the_hello() {
    let path = fixture("3axis-fast-a.events.txt.gz");
    let mut server = Server::start(
        &scratch("m585-c16c"),
        &[
            "--events",
            path.to_str().unwrap(),
            "--stock",
            "-10,-5,90,45,12",
            "--cell",
            "0.25",
            "--tool",
            "1=ball:4",
            "--tool",
            "3=v:10:60",
        ],
    );
    let mut client = server.connect();
    let ServerMessage::Hello { stock, tools, .. } = client.read() else {
        panic!()
    };
    let stock = stock.unwrap();
    assert_eq!((stock.nx, stock.ny, stock.cell.0), (400, 200, 0.25));
    assert_eq!(
        (stock.x0.0, stock.y1.0, stock.top_z.0, stock.bottom_z.0),
        // Spec mr92 part B: the flag's box lies on the built-in machine's table (top at Z -20); it was Z -12..0.
        (-10.0, 45.0, -8.0, -20.0)
    );
    let summary: Vec<String> = tools
        .iter()
        .map(|t| {
            format!(
                "{}={:?}:{}:{:?}",
                t.number.0,
                t.kind,
                t.diameter.0,
                t.angle.map(|a| a.0)
            )
        })
        .collect();
    assert_eq!(summary, ["1=Ball:4:None", "3=V:10:Some(60.0)"]);
}

#[test]
fn c16_bad_stock_cell_and_tool_flags_exit_non_zero_naming_the_flag() {
    let path = fixture("3axis-fast-a.events.txt.gz");
    let path = path.to_str().unwrap();
    for (n, (args, flag)) in [
        (&["--cell", "0.01"][..], "--cell"),
        (&["--cell", "6"][..], "--cell"),
        (&["--cell", "fine"][..], "--cell"),
        (&["--stock", "0,0,100,60"][..], "--stock"),
        (&["--stock", "10,0,10,60,20"][..], "--stock"),
        (&["--stock", "0,0,100,60,0"][..], "--stock"),
        (&["--stock", "0,0,2000,2000,10"][..], "--stock"),
        (&["--no-stock", "--cell", "1"][..], "--no-stock"),
        (&["--tool", "1=drill:3"][..], "--tool"),
        (&["--tool", "1=flat:0"][..], "--tool"),
        (&["--tool", "1=ball:-2"][..], "--tool"),
        (&["--tool", "x=flat:3"][..], "--tool"),
        (&["--tool", "2=v:6:5"][..], "--tool"),
        (&["--tool", "2=v:6:175"][..], "--tool"),
        (&["--tool", "2=v:6"][..], "--tool"),
    ]
    .into_iter()
    .enumerate()
    {
        let dir = scratch(&format!("m585-c16-bad{n}"));
        let mut all = vec!["--events", path];
        all.extend_from_slice(args);
        let mut server = Server::start(&dir, &all);
        let (status, stderr) = server.wait(10);
        assert!(!status.success(), "{args:?}");
        assert_eq!(stderr.trim_end().lines().count(), 1, "{args:?}: {stderr}");
        assert!(stderr.contains(flag), "{args:?}: {stderr}");
        assert!(!server.socket.exists(), "{args:?}: socket left behind");
    }
}

#[test]
fn c17_a_late_live_client_gets_the_stock_so_far_then_live_deltas() {
    let server = Server::live(&scratch("m585-c17"), "grblhal-3axis.nc", &stand_in());
    late_client_rebuilds_the_stock(server);
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c17_live_the_real_simulator_and_a_late_client_agree_on_the_stock() {
    let firmware = machsim_firmware_io::locate(None).unwrap();
    let gcode = fixture("grblhal-3axis.nc");
    let server = Server::start(
        &scratch("m585-c17-real"),
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--firmware",
            firmware.to_str().unwrap(),
            "--speed",
            "1",
        ],
    );
    late_client_rebuilds_the_stock(server);
}

/// Connects once the run has events (a `Reset` after `Hello`): then the whole grid, then live deltas; the grid at
/// `Ended` equals the core's stock of the events the server saw.
fn late_client_rebuilds_the_stock(mut server: Server) {
    server.start_run();
    std::thread::sleep(Duration::from_secs(1));
    let end = std::time::Instant::now() + Duration::from_secs(60);
    let mut client = loop {
        assert!(std::time::Instant::now() < end, "the run never had events");
        let mut client = server.connect();
        // Since spec 8s5x the program follows `Hello` (one message for this short program).
        if matches!(client.read(), ServerMessage::Hello { .. })
            && matches!(client.read(), ServerMessage::Program { .. })
            && matches!(client.read(), ServerMessage::Reset { .. })
        {
            break client;
        }
        // Too early (or still busy with the last try): leave and come back.
        drop(client);
        std::thread::sleep(Duration::from_millis(100));
    };
    let full = client.read();
    assert!(
        matches!(
            full,
            ServerMessage::StockDelta {
                i0: 0,
                j0: 0,
                w,
                h,
                ..
            } if (w, h) == (default_stock().nx(), default_stock().ny())
        ),
        "{full:?}"
    );
    let mut grid = default_stock();
    apply(&mut grid, &full);
    let out = client.until_ended();
    for message in out.iter().filter(|m| is_delta(m)) {
        apply(&mut grid, message);
    }
    // The events the server saw: the event file of its firmware, still there while the server runs.
    let events_file = std::env::temp_dir()
        .join(format!("machsim-server-{}-1", server.child.id()))
        .join("events.txt");
    let text = std::fs::read_to_string(&events_file).unwrap();
    let events = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap();
    let mut core = core_run();
    core.feed(&events).unwrap();
    assert!(
        core.stock().removed_volume().0 > 0.0,
        "the stand-in run cuts"
    );
    assert_eq!(grid.heights(), core.stock().heights());
}
