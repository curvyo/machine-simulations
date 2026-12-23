//! Spec qrdr part B for `machsim-server`: the laser's `Hello` and the setup lines of a live Start (criteria 7 and 9). The
//! gate runs against the stand-in.

use std::time::{Duration, Instant};

use machsim_core::stream::{ClientMessage, ServerMessage, WarningCode};
use machsim_core::{MachineKind, SScale, Watts};

use crate::support::{Client, Server, fixture, root, scratch, stand_in};

fn hello_and_next(client: &mut Client) -> ServerMessage {
    let hello = client.read();
    assert!(matches!(hello, ServerMessage::Hello { .. }), "{hello:?}");
    hello
}

fn received(server: &Server) -> Vec<String> {
    let file = std::env::temp_dir()
        .join(format!("machsim-server-{}-1", server.child.id()))
        .join("events.txt.received");
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let lines: Vec<String> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_owned)
            .collect();
        if lines.iter().any(|line| line.starts_with("N1 ")) {
            return lines;
        }
        assert!(Instant::now() < end, "the stand-in never got N1: {text:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The last line of `laser-square.nc` runs in `M3` and the output stays lit until the `M5` that follows it: spec qrdr part D gives
/// that one `beam_on_still` (motion that ended with the beam lit); nothing else warns about a program of X and Y moves.
fn only_the_end_warning(out: &[ServerMessage]) {
    let warnings: Vec<WarningCode> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Warning { code, .. } => Some(*code),
            _ => None,
        })
        .collect();
    assert!(
        warnings
            .iter()
            .all(|code| *code == WarningCode::BeamOnStill),
        "a program of X and Y moves warns about nothing else: {warnings:?}"
    );
}

#[test]
fn c07_hello_names_the_laser_and_each_machine_files_kind() {
    let dir = scratch("qrdr-c7");
    let events = fixture("3axis-lines.events.txt.gz");
    let config = root().join("config");
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--machine",
            "diode-laser-10w",
        ],
    );
    let mut client = server.connect();
    let ServerMessage::Hello {
        format_version,
        machine,
        available,
        ..
    } = hello_and_next(&mut client)
    else {
        unreachable!()
    };
    assert_eq!(format_version, 18);
    assert_eq!(machine.kind, MachineKind::Laser);
    let laser = machine.laser.expect("the laser head");
    assert_eq!(
        (laser.power_w, laser.s_max, laser.air_assist),
        (Watts(10.0), SScale(1000.0), true)
    );
    assert!(laser.curve.is_none());
    assert!(machine.phantom_z);
    assert_eq!(
        (machine.axes[0].max.0, machine.axes[1].max.0),
        (400.0, 400.0)
    );
    assert_eq!(
        available.laser_machines,
        ["diode-laser-10w", "diode-laser-curve"]
    );
    assert!(available.machines.contains(&"hobby-router".to_owned()));
}

#[test]
fn c09_a_live_start_sends_the_laser_lines_before_the_jobs() {
    let dir = scratch("qrdr-c9");
    let gcode = root().join("config/programs/laser-square.nc");
    let config = root().join("config");
    let firmware = stand_in();
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--job",
            "laser-demo",
            "--firmware",
            firmware.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    let _ = hello_and_next(&mut client);
    client.send(&ClientMessage::Start);
    let lines = received(&server);
    assert_eq!(
        lines[..5],
        // `$22=0`: the laser has no home switches (spec anjs part A1, Frage 8jfp).
        ["$22=0", "$32=1", "$30=1000", "$31=0", "$341=0"],
        "{lines:?}"
    );
}

fn live_real(name: &str, args: &[&str]) -> Vec<ServerMessage> {
    let firmware = machsim_firmware_io::locate(None).unwrap();
    let dir = scratch(name);
    let mut all = vec![
        "--live",
        "--firmware",
        firmware.to_str().unwrap(),
        "--speed",
        "0",
    ];
    all.extend(args);
    let mut server = Server::start(&dir, &all);
    let mut client = server.connect();
    let _ = hello_and_next(&mut client);
    client.send(&ClientMessage::Start);
    client.until_ended()
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c05_a_mill_run_shows_the_rpm_the_firmware_applies_after_dollar_30() {
    let gcode = fixture("grblhal-3axis.nc");
    let out = live_real(
        "qrdr-c5",
        &["--gcode", gcode.to_str().unwrap(), "--setup", "$30=24000"],
    );
    let on: Vec<u32> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Spindle { on: true, s, .. } => Some(s.0),
            _ => None,
        })
        .collect();
    assert!(on.contains(&12_000_000), "M3 S12000 is 12000 rpm: {on:?}");
    assert!(on.contains(&8_000_000), "S8000 is 8000 rpm: {on:?}");
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c09_a_real_laser_run_streams_the_power_with_its_watts() {
    let gcode = root().join("config/programs/laser-square.nc");
    let config = root().join("config");
    let out = live_real(
        "qrdr-c9real",
        &[
            "--gcode",
            gcode.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--job",
            "laser-demo",
        ],
    );
    let power: Vec<(u32, Option<Watts>)> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Power { s, watts, .. } => Some((s.0, *watts)),
            _ => None,
        })
        .collect();
    assert!(
        power.contains(&(500_000, Some(Watts(5.0)))),
        "M3 S500: {power:?}"
    );
    assert!(
        power.contains(&(1_000_000, Some(Watts(10.0)))),
        "M3 S1000: {power:?}"
    );
    assert!(
        power.contains(&(0, Some(Watts(0.0)))),
        "the beam goes off: {power:?}"
    );
    only_the_end_warning(&out);
}

#[test]
fn c13_a_live_laser_run_on_the_stand_in_streams_the_power_with_its_watts_and_no_warning() {
    let dir = scratch("qrdr-c13");
    let gcode = root().join("config/programs/laser-square.nc");
    let config = root().join("config");
    let firmware = stand_in();
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--job",
            "laser-demo",
            "--firmware",
            firmware.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    let _ = hello_and_next(&mut client);
    client.send(&ClientMessage::Start);
    let out = client.until_ended();
    let power: Vec<(u32, Option<Watts>)> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Power { s, watts, .. } => Some((s.0, *watts)),
            _ => None,
        })
        .collect();
    // The stand-in imitates what the firmware does in laser mode (`$32=1` was sent first): M3 S500 lights the line at
    // S500, M3 S1000 at S1000, and a move that is not lit ends at 0.
    assert!(power.contains(&(500_000, Some(Watts(5.0)))), "{power:?}");
    assert!(power.contains(&(1_000_000, Some(Watts(10.0)))), "{power:?}");
    assert!(power.contains(&(0, Some(Watts(0.0)))), "{power:?}");
    only_the_end_warning(&out);
    assert!(matches!(out.last(), Some(ServerMessage::Ended { .. })));
}
