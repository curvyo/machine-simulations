//! Spec ed3f criteria 6 and 15 to 22 for the binary: the config flags, `Hello` format 3, the delayed tool changes,
//! `Configure` and `Reload` on a recorded run, their refusal on a live run, and the startup errors.

use std::path::{Path, PathBuf};
use std::time::Duration;

use machsim_core::changer::ChangerKind;
use machsim_core::cut::ToolTable;
use machsim_core::playback::Playback;
use machsim_core::stock::{DEFAULT_CELL, Stock, StockBox};
use machsim_core::stream::{
    ClientMessage, ErrorCode, ServerMessage, SpeedFactor, ToolShape, encode_server,
};
use machsim_core::{Mm, Ns, ToolNumber};

use crate::support::{Client, Server, fixture, root, run, scratch, stand_in};

/// The times of the two `T` lines of the rebased `3axis-fast-a` (issue 37: ticks 0 and 791 883 656 at 16 MHz, since issue 136).
const T1_NS: u64 = 0;
const T2_NS: u64 = 49_492_728_500;
const EIGHT_S: u64 = 8_000_000_000;

fn config_dir() -> PathBuf {
    root().join("config")
}

fn events() -> String {
    fixture("3axis-fast-a.events.txt.gz")
        .to_string_lossy()
        .into_owned()
}

fn start(name: &str, extra: &[&str]) -> Server {
    let mut args = vec!["--events".to_owned(), events()];
    args.extend(extra.iter().map(|s| (*s).to_owned()));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    Server::start(&scratch(name), &args)
}

fn atc_args(config: &Path) -> Vec<String> {
    [
        "--config",
        config.to_str().unwrap(),
        "--machine",
        "atc-router",
        "--tools",
        "atc-tools",
        "--material",
        "acrylic",
    ]
    .map(str::to_owned)
    .to_vec()
}

fn strs(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

/// Reads up to the first message `stop` accepts, inclusive.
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

fn is_state(message: &ServerMessage) -> bool {
    matches!(message, ServerMessage::State { .. })
}

/// `ToolChange` (at, duration) and `Tool` (at, number) of a stream.
type Changes = (Vec<(u64, u64)>, Vec<(u64, u32)>);

fn change_times(messages: &[ServerMessage]) -> Changes {
    let changes = messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::ToolChange {
                at_ns, duration_ns, ..
            } => Some((at_ns.0, duration_ns.0)),
            _ => None,
        })
        .collect();
    let tools = messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Tool { at_ns, tool, .. } => Some((at_ns.0, tool.0)),
            _ => None,
        })
        .collect();
    (changes, tools)
}

#[test]
#[allow(clippy::too_many_lines)] // the list of the shipped machine files grew by one (spec zr2q)
fn c15_the_atc_example_names_its_files_and_delays_every_change_by_8_s() {
    let config = crate::support::config_with_ed3f_atc("ed3f-c15-config");
    let mut server = start("ed3f-c15", &strs(&atc_args(&config)));
    let mut client = server.connect();
    let ServerMessage::Hello {
        format_version,
        machine,
        stock,
        tools,
        config,
        available,
        changer,
        material,
        warnings,
        duration_ns,
        ..
    } = client.read()
    else {
        panic!("not a Hello");
    };
    assert_eq!(format_version, 18);
    assert_eq!(
        (
            config.machine.as_deref(),
            config.tools.as_deref(),
            config.material.as_deref()
        ),
        (Some("atc-router"), Some("atc-tools"), Some("acrylic"))
    );
    assert_eq!(
        available.machines,
        [
            "atc-router",
            "diode-laser-10w",
            "diode-laser-curve",
            "hobby-router",
            "limits-router",
            "limits-setter-router",
            "probe-router",
            "volksfraese-vf1"
        ]
    );
    assert_eq!(available.tools, ["atc-tools", "hobby-tools", "probe-tools"]);
    assert_eq!(
        available.materials,
        [
            "acrylic",
            "acrylic-3mm",
            "anodised-aluminium",
            "cardboard-2mm",
            "pine",
            "pine-probe",
            "plywood-3mm"
        ]
    );
    assert_eq!(machine.name, "ATC router");
    let travel: Vec<(f64, f64)> = machine.axes.iter().map(|a| (a.min.0, a.max.0)).collect();
    assert_eq!(travel, [(0.0, 600.0), (0.0, 400.0), (-120.0, 0.0)]);
    assert_eq!(changer.kind, ChangerKind::Magazine);
    assert_eq!(changer.change_time_ns, Ns(EIGHT_S));
    assert_eq!(changer.slots.len(), 6);
    let rack = changer.rack.unwrap();
    assert_eq!(
        (rack.x, rack.y, rack.z, rack.pitch),
        // Lead note (2026-12-12, issue 32): the example rack stands on the table at Z 0 (was -40, below the table top).
        (Mm(150.0), Mm(380.0), Mm(0.0), Mm(50.0))
    );
    let stock = stock.unwrap();
    assert_eq!(
        (stock.x1, stock.y1, stock.bottom_z),
        // Spec mr92 part B: the blank lies on the ATC router's table (top at Z -120); it was Z -10 with its top at Z 0.
        (Mm(120.0), Mm(80.0), Mm(-120.0))
    );
    let material = material.unwrap();
    assert_eq!(
        (material.name.as_str(), material.color.as_str()),
        ("Acrylic", "#9fd3e6")
    );
    assert_eq!(tools.len(), 6);
    assert_eq!(tools[2].kind, ToolShape::Ball);
    assert_eq!(tools[2].name.as_deref(), Some("Ball end mill 6 mm"));
    assert_eq!(
        (tools[0].flutes, tools[0].length),
        (Some(3), Some(Mm(25.0)))
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    let plain = run("3axis-fast-a.events.txt.gz");
    let plain_end = plain.events().last().unwrap().at().0;
    assert_eq!(duration_ns, Some(Ns(plain_end + 2 * EIGHT_S)));

    client.max_and_play();
    let out = client.until_ended();
    let (changes, tools) = change_times(&out);
    assert_eq!(changes, [(T1_NS, EIGHT_S), (T2_NS + EIGHT_S, EIGHT_S)]);
    assert_eq!(tools, [(T1_NS + EIGHT_S, 1), (T2_NS + 2 * EIGHT_S, 2)]);
    let slots: Vec<Option<u32>> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::ToolChange { slot, .. } => Some(*slot),
            _ => None,
        })
        .collect();
    assert_eq!(slots, [Some(1), Some(2)]);
    assert!(
        matches!(out.last(), Some(ServerMessage::Ended { at_ns }) if at_ns.0 == plain_end + 2 * EIGHT_S)
    );
}

/// The m585 stream of the fixture, from the core: default stock, no tool library, no changer.
fn m585_lines() -> Vec<String> {
    let mut playback = Playback::recorded(&run("3axis-fast-a.events.txt.gz"))
        .unwrap()
        .with_cutting(
            Some(Stock::new(StockBox::default_box(), DEFAULT_CELL).unwrap()),
            ToolTable::new(),
        );
    let mut out = playback.begin();
    out.extend(playback.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Max,
    }));
    out.extend(playback.handle(&ClientMessage::Play));
    while !matches!(out.last(), Some(ServerMessage::Ended { .. })) {
        out.extend(playback.advance(Ns(16_666_667)));
    }
    position_and_stock_lines(&out)
}

fn position_and_stock_lines(messages: &[ServerMessage]) -> Vec<String> {
    messages
        .iter()
        .filter(|m| {
            matches!(
                m,
                ServerMessage::Position { .. } | ServerMessage::StockDelta { .. }
            )
        })
        .map(encode_server)
        .collect()
}

#[test]
fn c16_without_config_flags_the_stream_is_the_m585_stream() {
    // The test's working directory (the crate) has no `config/` folder: nothing is available either.
    let mut server = start("ed3f-c16", &[]);
    let mut client = server.connect();
    let ServerMessage::Hello {
        machine,
        config,
        available,
        changer,
        material,
        tools,
        ..
    } = client.read()
    else {
        panic!("not a Hello");
    };
    assert_eq!(
        (config.machine, config.tools, config.material),
        (None, None, None)
    );
    assert!(available.machines.is_empty() && available.tools.is_empty());
    assert_eq!(machine.name, "generic-3axis");
    assert_eq!(
        (changer.kind, changer.change_time_ns),
        (ChangerKind::Manual, Ns(0))
    );
    assert!(material.is_none() && tools.is_empty());
    client.max_and_play();
    let out = client.until_ended();
    assert!(change_times(&out).0.is_empty(), "no wait, no ToolChange");
    assert_eq!(position_and_stock_lines(&out), m585_lines());
}

/// Starts the server, expects it to exit non-zero with one line naming `words`, and no socket file.
fn fails(name: &str, args: &[&str], words: &[&str]) {
    let dir = scratch(name);
    let events = events();
    let mut all = vec!["--events", events.as_str()];
    all.extend(args);
    let mut server = Server::start(&dir, &all);
    let (status, stderr) = server.wait(30);
    assert!(!status.success(), "{stderr}");
    let line = stderr.trim();
    assert!(!line.contains('\n'), "one line: {line}");
    for word in words {
        assert!(line.contains(word), "`{word}` in: {line}");
    }
    assert!(!dir.join("s.sock").exists(), "a socket file was left");
}

#[test]
fn c06_c17_a_missing_name_or_a_bad_file_ends_the_server_before_it_listens() {
    let config = config_dir();
    let config = config.to_str().unwrap();
    fails(
        "ed3f-c17-name",
        &["--config", config, "--machine", "laser"],
        &[
            "laser",
            "machines",
            "atc-router, diode-laser-10w, diode-laser-curve, hobby-router",
        ],
    );
    fails(
        "ed3f-c17-tools",
        &["--config", config, "--tools", "nope"],
        &["nope", "tools", "atc-tools, hobby-tools"],
    );
    let empty = scratch("ed3f-c17-empty-config");
    fails(
        "ed3f-c17-folder",
        &[
            "--config",
            empty.to_str().unwrap(),
            "--machine",
            "atc-router",
        ],
        &["atc-router", "does not exist", "machines"],
    );
    // A file with an error: the error line of criterion 4.
    let broken = scratch("ed3f-c17-broken-config");
    std::fs::create_dir_all(broken.join("materials")).unwrap();
    std::fs::write(
        broken.join("materials/pine.toml"),
        std::fs::read_to_string(
            root().join("machsim-core/tests/fixtures/config/material-cell-6.toml"),
        )
        .unwrap(),
    )
    .unwrap();
    fails(
        "ed3f-c17-file",
        &["--config", broken.to_str().unwrap(), "--material", "pine"],
        &["materials/pine.toml:11:8: `cell` is 6 mm"],
    );
}

#[test]
fn c18_configure_restarts_the_run_with_the_new_machine_and_a_bad_name_keeps_the_old() {
    let config = crate::support::config_with_ed3f_atc("ed3f-c18-config");
    let mut server = start("ed3f-c18", &["--config", config.to_str().unwrap()]);
    let mut client = server.connect();
    until(&mut client, is_state);
    client.max_and_play();
    let first = client.until_ended();
    let first_lines = position_and_stock_lines(&first);

    client.send(&ClientMessage::Configure {
        job: None,
        machine: Some("atc-router".to_owned()),
        tools: None,
        material: None,
    });
    let out = until(&mut client, is_state);
    let ServerMessage::Hello {
        config,
        machine,
        changer,
        ..
    } = &out[0]
    else {
        panic!("not a Hello: {:?}", out[0]);
    };
    assert_eq!(config.machine.as_deref(), Some("atc-router"));
    assert_eq!(config.tools, None);
    assert_eq!(machine.axes[0].max, Mm(600.0));
    assert_eq!(changer.kind, ChangerKind::Magazine);
    assert!(matches!(out[1], ServerMessage::Reset { at_ns: Ns(0) }));
    let ServerMessage::StockDelta { i0, j0, w, h, .. } = out[2] else {
        panic!("not a StockDelta: {:?}", out[2]);
    };
    assert_eq!(
        (i0, j0, w, h),
        (0, 0, 667, 400),
        "the whole grid (issue 33: 0.15 mm)"
    );
    assert!(matches!(
        out.last(),
        Some(ServerMessage::State {
            playing: false,
            at_ns: Ns(0),
            ..
        })
    ));
    client.max_and_play();
    // The first change is at tick 0, so it arrives with the restart, before the `State`.
    let again = client.until_ended();
    let mut with_restart = out.clone();
    with_restart.extend(again.clone());
    assert_eq!(
        change_times(&with_restart).0,
        [(T1_NS, EIGHT_S), (T2_NS + EIGHT_S, EIGHT_S)]
    );

    // A name that does not exist: Error config, and the ATC run plays on unchanged.
    client.send(&ClientMessage::Configure {
        job: None,
        machine: Some("laser".to_owned()),
        tools: None,
        material: None,
    });
    let ServerMessage::Error { code, text } = client.read() else {
        panic!("not an Error");
    };
    assert_eq!(code, ErrorCode::Config);
    assert!(
        text.contains("laser")
            && text.contains("atc-router, diode-laser-10w, diode-laser-curve, hobby-router"),
        "{text}"
    );
    client.send(&ClientMessage::Seek { at_ns: 0 });
    until(&mut client, is_state);
    client.send(&ClientMessage::Play);
    let third = client.until_ended();
    assert_eq!(
        position_and_stock_lines(&third),
        position_and_stock_lines(&again)
    );
    assert_ne!(first_lines.len(), 0);
}

fn write_pine(dir: &Path, thickness: &str) {
    std::fs::write(
        dir.join("materials/pine.toml"),
        format!(
            "format_version = 1\nname = \"Pine\"\ncolor = \"#d8b27a\"\n\n[stock]\nx0 = 0\ny0 = 0\nx1 = 100\ny1 = 60\nthickness = {thickness}\ncell = 0.5\n"
        ),
    )
    .unwrap();
}

fn hello_thickness(message: &ServerMessage) -> f64 {
    let ServerMessage::Hello { stock, .. } = message else {
        panic!("not a Hello: {message:?}");
    };
    // The thickness (the stock lies on the table since spec mr92 part B, so its bottom is not minus the thickness).
    let stock = stock.unwrap();
    stock.top_z.0 - stock.bottom_z.0
}

#[test]
fn c19_reload_reads_a_changed_file_and_an_invalid_one_keeps_the_old_stock() {
    let config = scratch("ed3f-c19-config");
    std::fs::create_dir_all(config.join("materials")).unwrap();
    write_pine(&config, "20");
    let mut server = start(
        "ed3f-c19",
        &["--config", config.to_str().unwrap(), "--material", "pine"],
    );
    let mut client = server.connect();
    let hello = until(&mut client, is_state);
    assert_eq!(hello_thickness(&hello[0]), 20.0);

    // Changed on disk, no Reload: nothing changes (nothing is watched).
    write_pine(&config, "12");
    while let Some(message) = client.read_within(Duration::from_millis(500)) {
        assert!(
            !matches!(message, ServerMessage::Hello { .. }),
            "{message:?}"
        );
    }
    client.send(&ClientMessage::Reload);
    let out = until(&mut client, is_state);
    assert_eq!(hello_thickness(&out[0]), 12.0);

    write_pine(&config, "-3");
    client.send(&ClientMessage::Reload);
    let ServerMessage::Error { code, text } = client.read() else {
        panic!("not an Error");
    };
    assert_eq!(code, ErrorCode::Config);
    assert!(
        text.contains("materials/pine.toml:10:13: `thickness`"),
        "{text}"
    );
    drop(client);
    // The next client gets the last good configuration.
    let mut next = loop {
        let mut client = server.connect();
        match client.read() {
            message @ ServerMessage::Hello { .. } => break (client, message),
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    assert_eq!(hello_thickness(&next.1), 12.0);
    until(&mut next.0, is_state);
}

#[test]
fn c20_configure_and_reload_are_refused_while_a_live_run_runs() {
    let config = config_dir();
    let gcode = fixture("grblhal-3axis.nc");
    let firmware = stand_in();
    let mut server = Server::start(
        &scratch("ed3f-c20"),
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--firmware",
            firmware.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--machine",
            "atc-router",
            "--tools",
            "atc-tools",
        ],
    );
    let mut client = server.connect();
    let ServerMessage::Hello { changer, .. } = client.read() else {
        panic!("not a Hello");
    };
    assert_eq!(changer.kind, ChangerKind::Magazine);
    // A live run waits in Setup until Start (spec hzak, part B); while it runs, its files are fixed.
    client.send(&ClientMessage::Start);
    for message in [
        ClientMessage::Reload,
        ClientMessage::Configure {
            job: None,
            machine: Some("hobby-router".to_owned()),
            tools: None,
            material: None,
        },
    ] {
        client.send(&message);
        let refusal = loop {
            if let message @ ServerMessage::Error { .. } = client.read() {
                break message;
            }
        };
        assert!(
            matches!(
                &refusal,
                ServerMessage::Error {
                    code: ErrorCode::Running,
                    ..
                }
            ),
            "{refusal:?}"
        );
    }
    let out = client.until_ended();
    assert!(!change_times(&out).1.is_empty(), "the tools still change");
}

fn hello_tools_and_stock(name: &str, args: &[&str]) -> ServerMessage {
    let mut server = start(name, args);
    let mut client = server.connect();
    client.read()
}

#[test]
fn c21_flags_win_over_files_and_files_over_built_ins() {
    let config = config_dir();
    let config = config.to_str().unwrap();
    let ServerMessage::Hello {
        stock,
        machine,
        material,
        ..
    } = hello_tools_and_stock(
        "ed3f-c21-a",
        &[
            "--config",
            config,
            "--machine",
            "hobby-router",
            "--material",
            "pine",
            "--stock",
            "0,0,50,50,10",
        ],
    )
    else {
        panic!()
    };
    let stock = stock.unwrap();
    assert_eq!(
        (stock.x1, stock.y1, stock.bottom_z),
        // Spec mr92 part B: the flag's box lies on the hobby router's table (top at Z -60); it was Z -10 with its top at Z 0.
        (Mm(50.0), Mm(50.0), Mm(-60.0))
    );
    assert_eq!(stock.cell, Mm(0.15), "the material's cell");
    assert_eq!(machine.name, "Hobby router");
    assert_eq!(material.unwrap().name, "Pine");

    let ServerMessage::Hello { stock, .. } = hello_tools_and_stock(
        "ed3f-c21-b",
        &["--config", config, "--material", "pine", "--no-stock"],
    ) else {
        panic!()
    };
    assert!(stock.is_none());

    let ServerMessage::Hello { tools, .. } = hello_tools_and_stock(
        "ed3f-c21-c",
        &[
            "--config",
            config,
            "--tools",
            "hobby-tools",
            "--tool",
            "2=ball:3",
            "--cell",
            "1",
        ],
    ) else {
        panic!()
    };
    let two = tools.iter().find(|t| t.number == ToolNumber(2)).unwrap();
    assert_eq!(
        (two.kind, two.diameter, two.name.as_deref()),
        (ToolShape::Ball, Mm(3.0), None)
    );
    let four = tools.iter().find(|t| t.number == ToolNumber(4)).unwrap();
    assert_eq!(four.name.as_deref(), Some("V-bit 60 degrees"));
}

#[test]
fn c22_the_atc_example_at_speed_max_stays_under_the_m585_ceiling_plus_10_percent() {
    let mut server = start("ed3f-c22", &strs(&atc_args(&config_dir())));
    let mut client = server.connect();
    until(&mut client, is_state);
    let before = server.cpu_seconds();
    client.max_and_play();
    client.until_ended();
    let used = server.cpu_seconds() - before;
    println!("ATC example at speed max: {used:.2} s server CPU time");
    assert!(used <= 4.4, "{used} s");
}
