//! Tester's black-box acceptance tests of spec mr92 part B through the socket, criteria 15, 18 to 20, 24, and the edges
//! that the stream shows (the table in `Hello`, the stock on the table, `stock_in_table`, `tool_in_table` in the
//! stream with its replay). Written from the specification before reading the implementation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::process::Command;

use machsim_core::stream::{ServerMessage, WarningCode, WarningLine};
use machsim_core::table::Table;

use crate::support::{Server, fixture, root, scratch};

/// The `Hello` of a server started with `args` on the 3-axis recording (only the start is read).
fn hello(name: &str, args: &[&str]) -> (Table, Option<(f64, f64)>, Vec<WarningLine>) {
    let dir = scratch(name);
    let events = fixture("3axis-lines.events.txt.gz");
    let config = root().join("config");
    let mut all = vec![
        "--events",
        events.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
    ];
    all.extend_from_slice(args);
    let mut server = Server::start(&dir, &all);
    let mut client = server.connect();
    match client.read() {
        ServerMessage::Hello {
            machine,
            stock,
            warnings,
            ..
        } => (
            machine.table,
            stock.map(|s| (s.top_z.0, s.bottom_z.0)),
            warnings,
        ),
        other => panic!("the first message is not Hello: {other:?}"),
    }
}

fn mm(table: &Table) -> (f64, f64, f64, f64, Option<f64>) {
    (
        table.x0.0,
        table.y0.0,
        table.x1.0,
        table.y1.0,
        table.top_z.map(|z| z.0),
    )
}

// Criterion 15 and 20 through the stream

#[test]
fn c20_hello_of_vf1_with_the_pinned_table_has_800_by_1200_at_minus_145() {
    let (table, _, _) = hello(
        "mr92b-vf1-hello",
        &["--machine", "db:unclephil-volksfraese-vf1"],
    );
    assert_eq!(mm(&table), (-120.0, -145.0, 680.0, 1055.0, Some(-145.0)));
}

#[test]
fn c15_hello_of_the_hobby_router_has_its_table_top_at_minus_60_and_the_travel_plus_20() {
    let (table, _, _) = hello("mr92b-hobby-table", &["--machine", "hobby-router"]);
    assert_eq!(mm(&table), (-20.0, -20.0, 320.0, 200.0, Some(-60.0)));
}

#[test]
fn c25_hello_of_a_laser_has_a_null_table_top() {
    let (table, _, _) = hello("mr92b-laser-table", &["--machine", "diode-laser-10w"]);
    assert_eq!(table.top_z, None);
    assert_eq!((table.x0.0, table.x1.0), (-20.0, 420.0));
}

// Criterion 18: the stock on the table

#[test]
fn c18_pine_on_hobby_router_is_at_minus_40_top_and_minus_60_bottom() {
    let (_, stock, warnings) = hello(
        "mr92b-pine",
        &["--machine", "hobby-router", "--material", "pine"],
    );
    assert_eq!(stock, Some((-40.0, -60.0)));
    assert!(
        warnings.iter().all(|w| w.code != WarningCode::StockInTable),
        "{warnings:?}"
    );
}

#[test]
fn c18_the_stock_flag_without_z_lies_on_the_hobby_router_table() {
    let (_, stock, _) = hello(
        "mr92b-stock-flag",
        &["--machine", "hobby-router", "--stock", "0,0,100,60,20"],
    );
    assert_eq!(stock, Some((-40.0, -60.0)));
}

#[test]
fn c18_pine_sign_job_spans_minus_60_to_minus_42_and_is_the_same_before_and_after_the_change() {
    let (_, stock, _) = hello(
        "mr92b-pine-sign",
        &["--machine", "hobby-router", "--job", "pine-sign"],
    );
    assert_eq!(
        stock,
        Some((-42.0, -60.0)),
        "a job without top_z keeps its bottom on the table, 18 mm thick"
    );
}

// Criterion 19: a stock with its own top_z

#[test]
fn c19_pine_probe_on_probe_router_spans_minus_80_to_minus_60_without_a_warning() {
    let (table, stock, warnings) = hello(
        "mr92b-pine-probe",
        &["--machine", "probe-router", "--material", "pine-probe"],
    );
    assert_eq!(table.top_z.map(|z| z.0), Some(-100.0));
    assert_eq!(stock, Some((-60.0, -80.0)));
    assert!(
        warnings.iter().all(|w| w.code != WarningCode::StockInTable),
        "{warnings:?}"
    );
}

#[test]
fn c19_a_stock_bottom_5_mm_below_the_vf1_table_gives_stock_in_table_and_keeps_its_place() {
    let root_dir = scratch("mr92b-deep-cfg");
    let config = root_dir.join("config");
    let status = Command::new("cp")
        .arg("-r")
        .arg(root().join("config"))
        .arg(&root_dir)
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::write(
        config.join("materials/deep.toml"),
        "format_version = 1\nname = \"Deep\"\ncolor = \"#d8b27a\"\n\n[stock]\nx0 = 0\ny0 = 0\nx1 = 100\ny1 = 60\n\
         thickness = 20\ntop_z = -130\ncell = 0.15\n",
    )
    .unwrap();
    let (table, stock, warnings) = hello(
        "mr92b-deep-run",
        &[
            "--machine",
            "db:unclephil-volksfraese-vf1",
            "--config",
            config.to_str().unwrap(),
            "--material",
            "deep",
        ],
    );
    assert_eq!(table.top_z.map(|z| z.0), Some(-145.0));
    assert_eq!(
        stock,
        Some((-130.0, -150.0)),
        "a stock with its own top_z stays where it says"
    );
    let warning = warnings
        .iter()
        .find(|w| w.code == WarningCode::StockInTable)
        .unwrap_or_else(|| panic!("no stock_in_table in {warnings:?}"));
    assert!(
        warning.text.contains("-150")
            && warning.text.contains("5 mm")
            && warning.text.contains("-145"),
        "{}",
        warning.text
    );
}

// Criterion 24 through the stream: a recorded program on probe-router, the tool T1 (gauge 40).

/// Steps of an axis at 250 steps per mm, rounded.
#[allow(clippy::cast_possible_truncation)]
fn steps_of(mm: f64) -> i64 {
    (mm * 250.0).round() as i64
}

/// Events of `steps` on the three axes as the server's text format: one `S` line per step at 16 MHz (16 ticks per µs).
fn write_probe_events(path: &Path, points: &[[i64; 3]]) {
    let mut lines = vec!["0 T 1".to_owned()];
    let mut tick: u64 = 16;
    let mut current = [0_i64; 3];
    for point in points {
        // X and Y first, then Z, one axis per step event, so that the steps follow the path (250 steps per mm).
        for axis in [0_usize, 1, 2] {
            while current[axis] != point[axis] {
                let negative = point[axis] < current[axis];
                current[axis] += if negative { -1 } else { 1 };
                let mask = 1_u8 << axis;
                let dir = if negative { mask } else { 0 };
                lines.push(format!("{tick} S {mask} {dir}"));
                tick += 16;
            }
        }
    }
    std::fs::write(path, lines.join("\n") + "\n").unwrap();
}

fn probe_warnings(name: &str) -> Vec<(u64, String)> {
    let dir = scratch(name);
    let events = dir.join("probe.events.txt");
    // Steps: 1 mm = 250 steps. Path: X 100 Y 100 at Z 0, down to -70, up to -50, down to -65, up to 0.
    let s = steps_of;
    write_probe_events(
        &events,
        &[
            [s(100.0), s(100.0), 0],
            [s(100.0), s(100.0), s(-70.0)],
            [s(100.0), s(100.0), s(-50.0)],
            [s(100.0), s(100.0), s(-65.0)],
            [s(100.0), s(100.0), 0],
        ],
    );
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            root().join("config").to_str().unwrap(),
            "--machine",
            "probe-router",
            "--tools",
            "probe-tools",
        ],
    );
    let mut client = server.connect();
    client.max_and_play();
    let messages = client.until_ended();
    messages
        .into_iter()
        .filter_map(|m| match m {
            ServerMessage::Warning {
                at_ns,
                code: WarningCode::ToolInTable,
                text,
            } => Some((at_ns.0, text)),
            _ => None,
        })
        .collect()
}

#[test]
fn c24_the_stream_carries_exactly_two_tool_in_table_warnings_and_two_replays_match() {
    let first = probe_warnings("mr92b-probe-a");
    assert_eq!(first.len(), 2, "{first:?}");
    for (_, text) in &first {
        assert!(
            text.starts_with(
                "Tool in the table at X 100 Y 100: tip Z -100.004 is 0.004 mm below the table top"
            ),
            "{text}"
        );
    }
    assert!(first[1].0 > first[0].0);
    let second = probe_warnings("mr92b-probe-b");
    assert_eq!(first, second, "two replays give identical warnings");
}

/// Plays the probe program on `client` to its end and returns the `tool_in_table` warnings it sent.
fn play_to_end_warnings(client: &mut crate::support::Client) -> Vec<(u64, String)> {
    client.max_and_play();
    client
        .until_ended()
        .into_iter()
        .filter_map(|m| match m {
            ServerMessage::Warning {
                at_ns,
                code: WarningCode::ToolInTable,
                text,
            } => Some((at_ns.0, text)),
            _ => None,
        })
        .collect()
}

#[test]
fn c24_edge_a_seek_back_and_a_second_play_give_the_same_two_warnings() {
    let dir = scratch("mr92b-probe-seek");
    let events = dir.join("probe.events.txt");
    let s = steps_of;
    write_probe_events(
        &events,
        &[
            [s(100.0), s(100.0), 0],
            [s(100.0), s(100.0), s(-70.0)],
            [s(100.0), s(100.0), s(-50.0)],
            [s(100.0), s(100.0), s(-65.0)],
            [s(100.0), s(100.0), 0],
        ],
    );
    let config = root().join("config");
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--machine",
            "probe-router",
            "--tools",
            "probe-tools",
        ],
    );
    let mut client = server.connect();
    let first = play_to_end_warnings(&mut client);
    assert_eq!(first.len(), 2, "{first:?}");
    client.send(&machsim_core::stream::ClientMessage::Seek { at_ns: 0 });
    let second = play_to_end_warnings(&mut client);
    assert_eq!(
        second, first,
        "a replay from the start must send the same warnings again"
    );
}
