//! Spec anjs part A1 for the server: the sender source on a machine with switches (criteria 26, 28, 29, 30), each test
//! body run against the stand-in in the gate and, `#[ignore]`d, against the built simulator. No test compares something that
//! depends on which firmware answers: the order of the messages per axis, the positions, the alarm codes and the replies.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use machsim_core::homing::{FirmwareState, Phase};
use machsim_core::stream::{ServerMessage, WarningCode};
use machsim_core::switch::End;
use machsim_core::{Axis, Ns};

use crate::sender_2vw2::{Sender, copy_dir, hello};
use crate::support::{Client, Server, root, scratch, stand_in};

const REASON: &str = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh";
const WITHIN: Duration = Duration::from_secs(60);

/// The settings of `tests/fixtures/scenarios/limits-home.toml`, as `--setup` flags.
pub(crate) const HOME_SETTINGS: [&str; 9] = [
    "$22=9", "$23=3", "$24=100", "$25=1000", "$26=25", "$27=1", "$130=300", "$131=200", "$132=100",
];

pub(crate) fn real() -> PathBuf {
    machsim_firmware_io::locate(None).expect("the built simulator")
}

/// A server of the sender source on `machine` with `setup` lines, the sender connected and a stream client past `Hello`.
pub(crate) fn start(
    name: &str,
    firmware: &Path,
    machine: &str,
    setup: &[&str],
) -> (Server, Client, Sender, ServerMessage) {
    let dir = scratch(name);
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    let config = config.to_str().unwrap().to_owned();
    let mut args = vec!["--config", &config];
    if !machine.is_empty() {
        args.extend(["--machine", machine]);
    }
    for line in setup {
        args.extend(["--setup", line]);
    }
    let mut server = Server::sender_on(&dir, &args, firmware);
    let line = server.stdout_line();
    let address = line.strip_prefix("tcp ").expect(&line).to_owned();
    let (client, hello) = hello(&mut server);
    let sender = Sender::connect(&address);
    // A homing cycle on the built simulator runs in real time: 150 mm at 1000 mm/min before `$H` is answered.
    sender
        .stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    (server, client, sender, hello)
}

/// Every message up to and including the first that `found` accepts (within `WITHIN`).
pub(crate) fn until(
    client: &mut Client,
    found: impl Fn(&ServerMessage) -> bool,
) -> Vec<ServerMessage> {
    let end = Instant::now() + WITHIN;
    let mut out = Vec::new();
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        let Some(message) = client.read_within(left) else {
            break;
        };
        let done = found(&message);
        out.push(message);
        if done {
            return out;
        }
    }
    panic!("the message never came: {out:?}");
}

pub(crate) fn firmware_is(state: FirmwareState) -> impl Fn(&ServerMessage) -> bool {
    move |message| matches!(message, ServerMessage::Firmware { state: s, .. } if *s == state)
}

/// What one axis went through in a homing cycle, in order: `seek`, `pressed`, `pull-off`, `released`, `locate`, ...
fn per_axis(messages: &[ServerMessage], axis: Axis) -> Vec<String> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Homing { axis: a, phase, .. } if *a == axis => {
                Some(phase.word().to_owned())
            }
            ServerMessage::Switch {
                axis: a, pressed, ..
            } if *a == axis => Some(if *pressed { "pressed" } else { "released" }.to_owned()),
            _ => None,
        })
        .collect()
}

fn last_position(messages: &[ServerMessage]) -> [f64; 3] {
    messages
        .iter()
        .rev()
        .find_map(|message| match message {
            ServerMessage::Position { x, y, z, .. } => Some([x.0, y.0, z.0]),
            _ => None,
        })
        .expect("a Position")
}

fn assert_near(position: [f64; 3], want: [f64; 3]) {
    for (got, want) in position.into_iter().zip(want) {
        assert!(
            (got - want).abs() <= 0.004 + 1e-9,
            "{position:?} vs {want:?}"
        );
    }
}

const CYCLE: [&str; 8] = [
    "seek", "pressed", "pull-off", "released", "locate", "pressed", "pull-off", "released",
];

/// `reads`: the stream client reads while the cycle runs; else it reads nothing until `$H` is answered (issue 107: the run
/// and the answer do not wait for a client, and the client that comes back to its stream finds all of it).
fn homing_of_limits_router(firmware: &Path, name: &str, reads: bool) {
    let (_server, mut client, mut sender, hello) =
        start(name, firmware, "limits-router", &HOME_SETTINGS);
    let ServerMessage::Hello { machine, .. } = &hello else {
        unreachable!()
    };
    let switches: Vec<_> = machine
        .switches
        .iter()
        .map(|switch| (switch.axis, switch.end, switch.at.0))
        .collect();
    assert_eq!(
        switches,
        [
            (Axis(0), End::Min, -1.0),
            (Axis(1), End::Min, -1.0),
            (Axis(2), End::Max, 1.0)
        ]
    );
    // The machine stands where its file says before anything moves.
    let first = until(&mut client, |m| matches!(m, ServerMessage::Position { .. }));
    assert_near(last_position(&first), [150.0, 100.0, -50.0]);

    let cycle = if reads {
        sender.write("$H\n");
        let cycle = until(&mut client, firmware_is(FirmwareState::Idle));
        // The answer (status messages may come before it).
        while sender.read_until("\r\n").trim() != "ok" {}
        cycle
    } else {
        assert_eq!(sender.line("$H"), "ok");
        until(&mut client, firmware_is(FirmwareState::Idle))
    };
    assert!(
        cycle.iter().any(firmware_is(FirmwareState::Home)),
        "{cycle:?}"
    );
    for axis in [Axis(0), Axis(1), Axis(2)] {
        assert_eq!(per_axis(&cycle, axis), CYCLE, "axis {axis:?}");
    }
    // Z is homed before X and Y.
    let first_of = |axis: Axis| {
        cycle
            .iter()
            .position(|m| matches!(m, ServerMessage::Homing { axis: a, .. } if *a == axis))
            .unwrap()
    };
    assert!(first_of(Axis(2)) < first_of(Axis(0)) && first_of(Axis(2)) < first_of(Axis(1)));
    assert!(cycle.iter().any(|m| matches!(
        m,
        ServerMessage::Homed { axes, ok: true, .. } if axes == &[Axis(0), Axis(1), Axis(2)]
    )));
    assert!(!cycle.iter().any(|m| matches!(
        m,
        ServerMessage::OutOfTravel { .. }
            | ServerMessage::Warning {
                code: WarningCode::HomingWithoutSwitch,
                ..
            }
    )));
    // The machine ends at the firmware's zero.
    sender.write("?");
    let status = sender.read_until(">\r\n");
    assert!(status.contains("<Idle|MPos:0.000,0.000,0.000"), "{status}");
    let rest = {
        let mut rest = Vec::new();
        while let Some(m) = client.read_within(Duration::from_millis(500)) {
            rest.push(m);
        }
        rest
    };
    let all: Vec<_> = cycle.iter().chain(&rest).cloned().collect();
    assert_near(last_position(&all), [0.0, 0.0, 0.0]);
}

#[test]
fn c30_limits_router_stands_at_its_start_and_homes_to_zero() {
    homing_of_limits_router(&stand_in(), "anjs-c30", false);
}

#[test]
fn c30_the_same_with_a_client_that_reads_while_the_cycle_runs() {
    homing_of_limits_router(&stand_in(), "anjs-c30-reads", true);
}

#[test]
#[ignore = "anjs criterion 30 on the built simulator: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c30_limits_router_stands_at_its_start_and_homes_to_zero_on_the_built_simulator() {
    let _ = REASON;
    homing_of_limits_router(&real(), "anjs-c30-real", false);
}

#[test]
#[ignore = "anjs criterion 30 on the built simulator, the client reads: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c30_the_same_with_a_client_that_reads_while_the_cycle_runs_on_the_built_simulator() {
    let _ = REASON;
    homing_of_limits_router(&real(), "anjs-c30-real-reads", true);
}

fn without_22(firmware: &Path, name: &str) {
    let (_server, _client, mut sender, _) = start(name, firmware, "limits-router", &["$22=0"]);
    assert_eq!(sender.line("$H"), "error:5");
}

/// Frage 8jfp: a machine without home switches (the built-in one) has `$22=0` among its setup lines, so the firmware
/// refuses `$H` itself and nothing moves.
fn homing_is_off(firmware: &Path, name: &str) {
    let (_server, _client, mut sender, _) = start(name, firmware, "", &[]);
    assert_eq!(sender.line("$H"), "error:5");
    // The firmware goes on as before. (grblHAL answers G-code with the last error until a `$` line or an empty one
    // comes; `$X` is what a sender sends.)
    assert!(sender.line("$X").starts_with("ok"));
    assert!(sender.line("G0 X1").starts_with("ok"));
}

#[test]
fn c28_a_machine_without_switches_refuses_h() {
    homing_is_off(&stand_in(), "anjs-c28-off");
}

#[test]
#[ignore = "anjs criterion 28 on the built simulator: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c28_a_machine_without_switches_refuses_h_on_the_built_simulator() {
    homing_is_off(&real(), "anjs-c28-off-real");
}

#[test]
fn c26_a_setting_of_the_scenario_turns_homing_off() {
    without_22(&stand_in(), "anjs-c26");
}

#[test]
#[ignore = "anjs criterion 26 on the built simulator: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c26_a_setting_of_the_scenario_turns_homing_off_on_the_built_simulator() {
    without_22(&real(), "anjs-c26-real");
}

fn hard_limit(firmware: &Path, name: &str) {
    let mut setup = vec!["$21=1"];
    setup.extend(HOME_SETTINGS);
    let (_server, mut client, mut sender, _) = start(name, firmware, "limits-router", &setup);
    // The stream is read while the cycle runs; `$H` is answered when the cycle is over.
    sender.write("$H\n");
    until(&mut client, |m| matches!(m, ServerMessage::Homed { .. }));
    until(&mut client, firmware_is(FirmwareState::Idle));
    assert!(sender.read_until("ok\r\n").ends_with("ok\r\n"));
    assert_eq!(sender.line("G0 X-5"), "ok");
    let out = until(&mut client, |m| matches!(m, ServerMessage::Alarm { .. }));
    let pressed = out.iter().find_map(|m| match m {
        ServerMessage::Switch {
            axis: Axis(0),
            end: End::Min,
            pressed: true,
            ..
        } => Some(()),
        _ => None,
    });
    assert!(pressed.is_some(), "{out:?}");
    let Some(ServerMessage::Alarm { code, text, .. }) = out.last() else {
        unreachable!()
    };
    assert_eq!(
        (*code, text.as_str()),
        (1, machsim_core::alarms::alarm_text(1).as_str())
    );
    // The firmware changes its state, then names the alarm (the tap's `R` before its `A`).
    assert!(out.iter().any(firmware_is(FirmwareState::Alarm)), "{out:?}");
    // The machine stopped on the switch: X -1.000, one switch pressed.
    // (The `Position` of the last step may follow the alarm: positions are sent at the stream's rate.)
    let on_switch = |m: &ServerMessage| matches!(m, ServerMessage::Position { x, .. } if (x.0 + 1.0).abs() <= 0.004 + 1e-9);
    if !out.iter().any(on_switch) {
        until(&mut client, on_switch);
    }
    sender.write("?");
    let status = sender.read_until(">\r\n");
    assert!(status.contains("Pn:X"), "{status}");
    // The firmware's alarm 1 is a critical one: `$X` is refused until a soft reset (0x18), then it unlocks, and a move off
    // the switch releases it.
    assert_eq!(sender.line("$X"), "error:79");
    // The reset empties the firmware's input buffer when it starts again (grbllib.c: `reset_read_buffer`), so a line sent
    // before that is lost: a sender waits for the lock message the firmware prints after it (issue 91).
    sender.write("\u{18}");
    sender.read_until("[MSG:'$H'|'$X' to unlock]\r\n");
    assert!(sender.line("$X").starts_with("ok"));
    until(&mut client, firmware_is(FirmwareState::Idle));
    assert_eq!(sender.line("G91 G0 X2"), "ok");
    let out = until(&mut client, |m| {
        matches!(m, ServerMessage::Switch { pressed: false, .. })
    });
    assert!(out.iter().any(|m| matches!(
        m,
        ServerMessage::Switch {
            axis: Axis(0),
            end: End::Min,
            pressed: false,
            ..
        }
    )));
}

#[test]
fn c29_a_hard_limit_presses_the_switch_alarms_and_unlocks() {
    hard_limit(&stand_in(), "anjs-c29");
}

#[test]
#[ignore = "anjs criterion 29 on the built simulator: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c29_a_hard_limit_presses_the_switch_alarms_and_unlocks_on_the_built_simulator() {
    hard_limit(&real(), "anjs-c29-real");
}

fn no_switch(firmware: &Path, name: &str) {
    // A search distance of 1.5 x 2 mm keeps the run short; the built-in machine has no switch at all.
    let (_server, mut client, mut sender, _) = start(name, firmware, "", &["$22=9", "$132=2"]);
    sender.write("$H\n");
    let out = until(&mut client, |m| matches!(m, ServerMessage::Alarm { .. }));
    let warnings: Vec<_> = out
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Warning {
                code: WarningCode::HomingWithoutSwitch,
                text,
                ..
            } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(warnings.len(), 1, "{out:?}");
    assert!(warnings[0].starts_with("No switch on Z in this machine's model"));
    assert!(out.iter().any(firmware_is(FirmwareState::Home)));
    let Some(ServerMessage::Alarm { code, text, .. }) = out.last() else {
        unreachable!()
    };
    assert_eq!(*code, 9);
    assert_eq!(text, &machsim_core::alarms::alarm_text(9));
    assert!(out.iter().any(firmware_is(FirmwareState::Alarm)), "{out:?}");
    let _ = (Phase::Seek, Ns(0));
}

#[test]
fn c28_a_machine_without_switches_warns_once_and_ends_in_alarm_9() {
    no_switch(&stand_in(), "anjs-c28");
}

#[test]
#[ignore = "anjs criterion 28 on the built simulator: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c28_a_machine_without_switches_warns_once_and_ends_in_alarm_9_on_the_built_simulator() {
    no_switch(&real(), "anjs-c28-real");
}

/// The inputs file the server's firmware was started with: `machsim-<server pid>-<stamp>/probe.rules` of the temp folder.
fn inputs_file_of(server: &Server) -> String {
    let prefix = format!("machsim-{}-", server.child.id());
    let end = Instant::now() + WITHIN;
    loop {
        let found = std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
            .find_map(|entry| std::fs::read_to_string(entry.path().join("probe.rules")).ok());
        if let Some(text) = found {
            return text;
        }
        assert!(Instant::now() < end, "no inputs file of the server");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Criterion 14: the server's run writes the inputs file of criterion 2 and the firmware answers `$H` with `ok` and a zero
/// `MPos`.
fn inputs_file_and_home(firmware: &Path, name: &str) {
    let (server, _client, mut sender, _) = start(name, firmware, "limits-router", &HOME_SETTINGS);
    assert_eq!(
        inputs_file_of(&server),
        std::fs::read_to_string(root().join("tests/fixtures/inputs/limits-router.txt")).unwrap()
    );
    assert_eq!(sender.line("$H"), "ok");
    sender.write("?");
    let status = sender.read_until(">\r\n");
    assert!(status.contains("MPos:0.000,0.000,0.000"), "{status}");
}

#[test]
fn c14_the_server_writes_the_inputs_file_of_the_fixture_and_homes() {
    inputs_file_and_home(&stand_in(), "anjs-c14");
}

#[test]
#[ignore = "anjs criterion 14 on the built simulator: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c14_the_server_writes_the_inputs_file_of_the_fixture_and_homes_on_the_built_simulator() {
    inputs_file_and_home(&real(), "anjs-c14-real");
}
