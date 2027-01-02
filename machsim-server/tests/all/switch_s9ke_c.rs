//! Spec s9ke part C, server side: a machine switch over a live run (`Configure`) respects the rules of the controller, so the
//! refusal comes at the switch and not at `Start`; the run before stays as it was.

use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage};

use crate::acceptance_s9ke_b::config_copy;
use crate::support::{Client, Server, scratch, stand_in};

pub(super) fn configure(machine: &str) -> ClientMessage {
    ClientMessage::Configure {
        machine: Some(machine.to_owned()),
        tools: None,
        material: None,
        job: None,
    }
}

/// The answer of the server to a request: the first `Hello` or `Error` that follows.
pub(super) fn answer(client: &mut Client) -> ServerMessage {
    loop {
        let message = client.read();
        if matches!(
            message,
            ServerMessage::Hello { .. } | ServerMessage::Error { .. }
        ) {
            return message;
        }
    }
}

/// A live run of `hobby-router` on FluidNC (the stand-in stands for the firmware; the CI runner has none built), waiting in Setup.
pub(super) fn fluidnc_run(name: &str) -> (Server, Client) {
    let dir = scratch(name);
    let config = config_copy(&dir);
    let program = dir.join("program.nc");
    std::fs::write(&program, "G21\nG0 X1\n").unwrap();
    let mut server = Server::start(
        &dir,
        &[
            "--config",
            config.to_str().unwrap(),
            "--live",
            "--gcode",
            program.to_str().unwrap(),
            "--controller",
            "fluidnc",
            "--machine",
            "hobby-router",
            "--speed",
            "0",
            "--firmware",
            stand_in().to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    assert!(matches!(answer(&mut client), ServerMessage::Hello { .. }));
    (server, client)
}

#[test]
fn c38_a_machine_with_a_setter_is_refused_at_the_switch_on_a_controller_that_is_not_grblhal() {
    let (_server, mut client) = fluidnc_run("s9c-rules");
    client.send(&configure("probe-router"));
    let ServerMessage::Error { code, text } = answer(&mut client) else {
        panic!("a Hello followed: the switch was not refused")
    };
    assert_eq!(code, ErrorCode::Config);
    assert!(text.contains("needs --controller grblhal"), "{text}");
    assert!(text.contains("fluidnc"), "{text}");
    // The run before is the one in force: another machine that FluidNC can run is accepted.
    // (`atc-router` has a setter since spec zr2q part B, so it is refused here like `probe-router`.)
    client.send(&configure("hobby-router"));
    let ServerMessage::Hello { config, .. } = answer(&mut client) else {
        panic!("hobby-router was refused")
    };
    assert_eq!(config.machine.as_deref(), Some("hobby-router"));
}

#[test]
fn c38_the_refused_switch_leaves_the_machine_in_force() {
    let (_server, mut client) = fluidnc_run("s9c-keeps");
    client.send(&configure("probe-router"));
    assert!(matches!(answer(&mut client), ServerMessage::Error { .. }));
    // A reload reads the files of the machine in force: it is still hobby-router.
    client.send(&ClientMessage::Reload);
    let ServerMessage::Hello { config, .. } = answer(&mut client) else {
        panic!("Reload gave no Hello")
    };
    assert_eq!(config.machine.as_deref(), Some("hobby-router"));
}

/// Criterion 42, the server's half (nightly: LinuxCNC and grblHAL built): a live run of `hobby-router` in Setup on grblHAL is
/// switched to LinuxCNC by one `Open`; the new `Hello` names the controller and `Start` runs the program on LinuxCNC.
#[test]
#[ignore = "s9ke criterion 42: needs grblHAL and LinuxCNC from scripts/build_grblhal.sh and scripts/build_linuxcnc.sh, about 45 s"]
fn c42_a_live_run_in_setup_is_switched_from_grblhal_to_linuxcnc_and_start_runs_on_linuxcnc() {
    let dir = scratch("s9c-c42");
    let config = config_copy(&dir);
    let mut server = Server::start(&dir, &["--config", config.to_str().unwrap()]);
    let mut client = server.connect();
    assert!(matches!(answer(&mut client), ServerMessage::Hello { .. }));
    let open = |controller| ClientMessage::Open {
        machine: "hobby-router".to_owned(),
        controller: Some(controller),
        program: Some("grblhal-3axis.nc".to_owned()),
        recording: None,
        sender: None,
        pace: None,
        job: None,
        tools: None,
    };
    client.send(&open(machsim_core::stream::ControllerId::Grblhal));
    let ServerMessage::Hello { run, .. } = answer(&mut client) else {
        panic!("grblHAL was refused")
    };
    assert_eq!(
        run.and_then(|run| run.controller),
        Some(machsim_core::stream::ControllerId::Grblhal)
    );
    client.send(&open(machsim_core::stream::ControllerId::Linuxcnc));
    let ServerMessage::Hello { run, .. } = answer(&mut client) else {
        panic!("LinuxCNC was refused")
    };
    let run = run.unwrap();
    assert_eq!(
        run.controller,
        Some(machsim_core::stream::ControllerId::Linuxcnc)
    );
    assert_eq!(run.program.as_deref(), Some("grblhal-3axis.nc"));
    client.send(&ClientMessage::Start);
    let out = client.until_ended();
    let shown = crate::support::positions(&out);
    let (_, last) = shown.last().expect("the run moved");
    assert!((last[2] - 5.0).abs() <= 0.004, "{last:?}");
}
