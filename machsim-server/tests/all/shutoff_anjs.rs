//! Spec anjs part A2 for the server: the Volksfraese VF1 machine file in the sender source, a move into its rear shut-off
//! switch (criteria 37, 38, 40 with the note of Frage 7d31: the motors lose their power, the controller stays on and
//! connected, the firmware raises its own hard limit alarm). Each body runs against the stand-in in the gate and,
//! `#[ignore]`d, against the built simulator.

use std::path::Path;
use std::time::Duration;

use machsim_core::homing::FirmwareState;
use machsim_core::stream::ServerMessage;
use machsim_core::switch::{End, Kind};
use machsim_core::{Axis, Mm};

use crate::homing_anjs::{firmware_is, real, start, until};
use crate::support::stand_in;

/// The settings of `config/scenarios/vf1-file-sender.toml` the cut needs, as `--setup` flags.
const HARD: [&str; 1] = ["$21=1"];

/// The VF1's Y rate and acceleration (the database entry's own settings), so that 456 mm take seconds, not a minute.
const FAST: [&str; 2] = ["$111=3000", "$121=100"];

fn power_cut(message: &ServerMessage) -> bool {
    matches!(message, ServerMessage::PowerCut { .. })
}

fn into_the_rear_switch(firmware: &Path, name: &str, setup: &[&str]) {
    let setup: Vec<&str> = FAST.iter().chain(setup).copied().collect();
    let (_server, mut client, mut sender, hello) = start(name, firmware, "volksfraese-vf1", &setup);
    // The Hello lists the six switches: three home switches and three shut-off switches (criterion 40).
    let ServerMessage::Hello { machine, .. } = &hello else {
        unreachable!()
    };
    let stops: Vec<_> = machine
        .switches
        .iter()
        .filter(|switch| switch.kind == Kind::Stop)
        .map(|switch| (switch.axis, switch.end, switch.at))
        .collect();
    assert_eq!(
        stops,
        [
            (Axis(0), End::Max, Mm(561.0)),
            (Axis(1), End::Max, Mm(911.0)),
            (Axis(2), End::Min, Mm(-146.0)),
        ]
    );
    assert_eq!(machine.switches.len(), 6);
    // The machine stands in the middle of its travel; the sender asks it to run into the rear switch.
    assert!(sender.line("G0 Y500").starts_with("ok"));
    let seen = until(&mut client, power_cut);
    let Some(ServerMessage::PowerCut {
        axis,
        end,
        position,
        ..
    }) = seen.last()
    else {
        unreachable!()
    };
    assert_eq!((*axis, *end), (Axis(1), End::Max));
    assert!((position.0 - 911.0).abs() <= 0.004 + 1e-9, "{position:?}");
    // The switch is pressed in the same step.
    assert!(seen.iter().any(|m| matches!(
        m,
        ServerMessage::Switch {
            axis: Axis(1),
            end: End::Max,
            pressed: true,
            ..
        }
    )));
    // The controller is still on and the sender still connected: the status request is answered with the limit input
    // active (the shut-off switch is wired to it), and the run is not over.
    sender.write("?");
    let status = sender.read_until(">\r\n");
    assert!(status.contains("Pn:Y"), "{status}");
    let mut rest = Vec::new();
    while let Some(message) = client.read_within(Duration::from_millis(800)) {
        rest.push(message);
    }
    assert!(
        !rest.iter().chain(&seen).any(|m| matches!(
            m,
            ServerMessage::Ended { .. }
                | ServerMessage::LiveState {
                    state: machsim_core::stream::LiveState::Ended,
                    ..
                }
        )),
        "{rest:?}"
    );
    // The machine stands at Y 911.000 whatever the firmware thinks.
    let last = seen
        .iter()
        .chain(&rest)
        .rev()
        .find_map(|m| match m {
            ServerMessage::Position { y, .. } => Some(y.0),
            _ => None,
        })
        .expect("a Position");
    assert!((last - 911.0).abs() <= 0.004 + 1e-9, "{last}");
    if setup.contains(&"$21=1") {
        // The firmware's own hard limit alarm, through the limit input.
        let alarm = seen
            .iter()
            .chain(&rest)
            .find_map(|m| match m {
                ServerMessage::Alarm { code, .. } => Some(*code),
                _ => None,
            })
            .expect("the firmware's alarm");
        assert_eq!(alarm, 1);
        assert!(
            seen.iter()
                .chain(&rest)
                .any(firmware_is(FirmwareState::Alarm))
        );
    }
}

#[test]
fn c38_a_move_into_the_rear_switch_cuts_the_motors_and_the_sender_stays_connected() {
    into_the_rear_switch(&stand_in(), "anjs2-c38", &[]);
}

#[test]
fn c38_with_hard_limits_the_firmware_raises_its_alarm() {
    into_the_rear_switch(&stand_in(), "anjs2-c38h", &HARD);
}

#[test]
#[ignore = "anjs criterion 38 on the built simulator: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c38_a_move_into_the_rear_switch_cuts_the_motors_and_the_sender_stays_connected_on_the_built_simulator()
 {
    into_the_rear_switch(&real(), "anjs2-c38r", &[]);
}

#[test]
#[ignore = "anjs criterion 38 on the built simulator: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c38_with_hard_limits_the_firmware_raises_its_alarm_on_the_built_simulator() {
    into_the_rear_switch(&real(), "anjs2-c38hr", &HARD);
}
