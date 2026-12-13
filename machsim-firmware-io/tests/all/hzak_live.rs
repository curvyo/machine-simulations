//! Spec hzak part B against the built simulator (`scripts/build_grblhal.sh`): the points of the spec that were not
//! verified before the code was written. Ignored in the gate; run once with `--run-ignored only`.

use std::time::Duration;

use machsim_firmware_io::{Config, Simulator, locate};

use crate::support::{Sender, final_position, near, scratch};

fn start(name: &str, setup: &[&str]) -> (Simulator, std::path::PathBuf) {
    let events = scratch(name).join("events.txt");
    let simulator = Simulator::start(&Config {
        executable: locate(None).unwrap(),
        events: events.clone(),
        speed: 0.0,
        setup: setup.iter().map(|line| (*line).to_owned()).collect(),
        probe_rules: None,
        program: None,
    })
    .unwrap();
    (simulator, events)
}

/// G10 L2 P1 sets the offset of G54 in machine coordinates: after it, work zero is the point given, so `G0 X0 Y0`
/// of the program moves the machine to (50, 40). The firmware answers `ok` to every setup line, `M61 Q2` included
/// (a rejected line would make `Simulator::start` fail).
#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn g10_l2_p1_moves_the_work_zero_and_m61_is_accepted() {
    let (mut simulator, events) = start(
        "hzak-g10",
        &["$341=0", "M61 Q2", "G10 L2 P1 X50.000 Y40.000 Z-2.000"],
    );
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    sender.program("G21 G90 G54\nG0 X0 Y0");
    while !sender.status().starts_with("<Idle") {}
    let status = sender.status();
    drop(sender);
    assert!(simulator.wait_idle(Duration::from_secs(10)));
    simulator.stop(Duration::from_secs(5)).unwrap();
    let text = std::fs::read_to_string(events).unwrap();
    near(&final_position(&text), [50.0, 40.0, 0.0]);
    assert!(status.contains("MPos:50.000,40.000"), "{status}");
    // Whether `M61` writes a `T` event (the spec says the implementer checks): recorded for the dated note.
    let tool_events = text
        .lines()
        .filter(|l| l.split(' ').nth(1) == Some("T"))
        .count();
    println!("M61 Q2: {tool_events} T events in the event file");
}
