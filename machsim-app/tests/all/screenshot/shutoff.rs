//! Spec anjs part A2, criteria 34 and 41: the pictures of the VF1 machine file with its home and shut-off switches, a run
//! into a rear shut-off switch, a laser after `$H`, a normally closed contact machine at rest and pressed, and the Received
//! log of a sender homing the VF1 file. Ignored like the other screenshot tests (a display and the built `machsim-server`);
//! the tester and the lead view the PNGs in `target/screenshots/`.

use super::{SenderScript, WAIT_IDLE, drip, shoot_sender};

/// The VF1 machine file in the sender source, the firmware's settings of `config/scenarios/vf1-file-sender.toml` with a faster
/// homing (the seek and locate rates `$24`, `$25`) so that a picture can wait for the end of a cycle.
const VF1_FILE: [&str; 36] = [
    "--machine",
    "volksfraese-vf1",
    "--speed",
    "1",
    "--tcp",
    "127.0.0.1:0",
    "--setup",
    "$110=3000",
    "--setup",
    "$111=3000",
    "--setup",
    "$112=600",
    "--setup",
    "$120=100",
    "--setup",
    "$121=100",
    "--setup",
    "$122=50",
    "--setup",
    "$130=560",
    "--setup",
    "$131=910",
    "--setup",
    "$132=145",
    "--setup",
    "$22=9",
    "--setup",
    "$23=3",
    "--setup",
    "$27=1",
    "--setup",
    "$24=300",
    "--setup",
    "$25=3000",
    "--setup",
    "$21=1",
];

fn vf1_file(extra: &[&'static str]) -> Vec<&'static str> {
    let mut args = VF1_FILE.to_vec();
    args.extend(extra);
    args
}

/// The VF1 file at rest: three home switches (filled squares) and three shut-off switches (outlined) around the travel box.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs2_c41_the_vf1_file_shows_its_home_and_shut_off_switches() {
    let picture = shoot_sender(
        "shutoff-vf1-rest",
        &vf1_file(&[]),
        None,
        &["--screenshot-key", "g", "--screenshot-key", "f"],
    );
    // Issue 90: six tags, each where the app says it drew it, none covering another.
    super::markers::assert_tags(
        &picture,
        &["X\u{2212}", "X+", "Y\u{2212}", "Y+", "Z+", "Z\u{2212}"],
        &[],
    );
}

/// A run into the rear Y switch: the marker lit in the error colour, the chip's "Motors off", the line with the firmware's
/// limit alarm and what to do next.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs2_c41_a_move_into_the_rear_switch_cuts_the_motors_and_says_what_to_do() {
    let script: SenderScript = Box::new(|address| {
        drip(&address, &["G0 Y500"], &[]);
    });
    let picture = shoot_sender(
        "shutoff-vf1-cut",
        &vf1_file(&[]),
        Some(script),
        &[
            "--screenshot-key",
            "g",
            "--screenshot-key",
            "f",
            "--screenshot-job",
            "wait:22",
        ],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

/// The same run without hard limits: no alarm, the controller does not know, the line says so.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs2_c41_without_hard_limits_the_controller_does_not_know() {
    let script: SenderScript = Box::new(|address| {
        drip(&address, &["G0 Y500"], &[]);
    });
    let mut args = vf1_file(&[]);
    args.extend(["--setup", "$21=0"]);
    let picture = shoot_sender(
        "shutoff-vf1-cut-soft",
        &args,
        Some(script),
        &[
            "--screenshot-key",
            "g",
            "--screenshot-key",
            "f",
            "--screenshot-job",
            "wait:22",
        ],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

/// A sender jogs the VF1 file near its front switches and homes it: the Received log with `$H` and its answers.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs2_c34_a_sender_homes_the_vf1_file_and_the_received_log_shows_it() {
    let script: SenderScript = Box::new(|address| {
        drip(&address, &["G0 X20 Y20 Z-5", WAIT_IDLE, "$H"], &[]);
    });
    let picture = shoot_sender(
        "shutoff-vf1-homed",
        &vf1_file(&[]),
        Some(script),
        &[
            "--screenshot-key",
            "g",
            "--screenshot-key",
            "f",
            "--screenshot-job",
            "wait:28",
        ],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

/// A catalog laser after `$H`: X and Y homed, no Z.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs2_c34_a_laser_homes_x_and_y_only() {
    let script: SenderScript = Box::new(|address| {
        drip(&address, &["G0 X20 Y20", WAIT_IDLE, "$H"], &[]);
    });
    let picture = shoot_sender(
        "shutoff-laser-homed",
        &[
            "--machine",
            "db:longer-ray5-20w",
            "--speed",
            "1",
            "--tcp",
            "127.0.0.1:0",
            "--setup",
            "$24=300",
            "--setup",
            "$25=3000",
        ],
        Some(script),
        &[
            "--screenshot-key",
            "g",
            "--screenshot-key",
            "f",
            "--screenshot-job",
            "wait:22",
        ],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

const NC: [&str; 14] = [
    "--config",
    "tests/fixtures/nc-config",
    "--machine",
    "limits-router-nc",
    "--speed",
    "1",
    "--tcp",
    "127.0.0.1:0",
    "--setup",
    "$5=1",
    "--setup",
    "$110=3000",
    "--setup",
    "$120=100",
];

/// A machine whose X switch is normally closed, at rest: the switch is released, the firmware sees its input inactive.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs2_c11_a_normally_closed_machine_at_rest() {
    let picture = shoot_sender(
        "nc-rest",
        &NC,
        None,
        &["--screenshot-key", "g", "--screenshot-key", "f"],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

/// The same machine after a move into the X switch (hard limits off): the marker is lit, the Switches row says X−.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs2_c11_a_normally_closed_machine_pressed() {
    let script: SenderScript = Box::new(|address| {
        // The firmware counts from 0 where it was switched on (the machine stands at X 150): -152 is the machine's X -2.
        drip(&address, &["G0 X-152"], &[]);
    });
    let picture = shoot_sender(
        "nc-pressed",
        &NC,
        Some(script),
        &[
            "--screenshot-key",
            "g",
            "--screenshot-key",
            "f",
            "--screenshot-job",
            "wait:30",
        ],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}
