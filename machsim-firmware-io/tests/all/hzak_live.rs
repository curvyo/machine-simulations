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
        macros: None,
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

/// The Z (mm) the tool is at when the probe input first triggers in the event text.
fn contact_z(text: &str) -> Option<f64> {
    use machsim_core::{ClockRate, FirmwareEvent, Machine, MachineState, parse_events};
    let events = parse_events(text, ClockRate::GRBLHAL_SIM).unwrap();
    let mut state = MachineState::new(&Machine::generic_3axis());
    for event in &events {
        state.apply(event).unwrap();
        if matches!(
            event,
            FirmwareEvent::Probe {
                triggered: true,
                ..
            }
        ) {
            return Some(state.position()[2].0);
        }
    }
    None
}

/// Runs `program` held by a gate on the real firmware with `M61 Q2` and the rules below, rewrites the rule file at the
/// first hold with `after` (or not), lets the sender go, and returns the contact height.
fn probe_after_hold(name: &str, after: Option<&str>) -> (Option<f64>, u32) {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use machsim_firmware_io::{HoldGate, HoldKind, send_program_held};

    let events = scratch(name).join("events.txt");
    let rules = "machsim-probe 1\nbox 1 0 0 2500 2500 -7500\nbox 2 0 0 2500 2500 -9375\n";
    let program = "G21 G90\nG0 X5 Y5\nM0\nG91 G38.2 Z-60 F600\n";
    let mut simulator = Simulator::start(&Config {
        executable: locate(None).unwrap(),
        events: events.clone(),
        speed: 0.0,
        setup: vec!["$341=0".to_owned(), "M61 Q2".to_owned()],
        probe_rules: Some(rules.to_owned()),
        macros: None,
        program: Some(program.to_owned()),
    })
    .unwrap();
    let address = simulator.listen_tcp(0).unwrap();
    let gate = Arc::new(HoldGate::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    let sender = {
        let (gate, cancel) = (Arc::clone(&gate), Arc::clone(&cancel));
        std::thread::spawn(move || send_program_held(address, program, &cancel, &gate))
    };
    let end = std::time::Instant::now() + Duration::from_secs(30);
    let info = loop {
        if let Some(info) = gate.pending() {
            break info;
        }
        assert!(std::time::Instant::now() < end, "the sender never held");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!((info.kind, info.line), (HoldKind::ProgramPause, 3));
    if let Some(text) = after {
        let path = simulator.probe_rules_path();
        let temporary = path.with_extension("new");
        std::fs::write(&temporary, text).unwrap();
        std::fs::rename(&temporary, &path).unwrap();
    }
    assert!(gate.release());
    // The probe ends in an alarm when nothing is touched, which the sender sees as the `ok` of its last line or not at all.
    drop(sender.join().unwrap());
    let _ = simulator.wait_idle(Duration::from_secs(10));
    simulator.stop(Duration::from_secs(5)).unwrap();
    let text = std::fs::read_to_string(events).unwrap();
    (contact_z(&text), info.line)
}

/// Criterion 37 (nightly): the firmware holds T2 (contact at -37.5), the customer mounts the tool whose rules are T1's
/// (contact at -30) at an `M0`; the server rewrites the rule file before the `~`, and the patched simulator reads it
/// again when it leaves the hold.
#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c37_the_rule_file_is_read_again_when_the_firmware_leaves_a_hold() {
    let (kept, _) = probe_after_hold("hzak-c37-kept", None);
    assert!((kept.unwrap() + 37.5).abs() < 0.01, "{kept:?}");
    let swapped = "machsim-probe 1\nbox 1 0 0 2500 2500 -7500\nbox 2 0 0 2500 2500 -7500\n";
    let (mounted, _) = probe_after_hold("hzak-c37-mounted", Some(swapped));
    assert!((mounted.unwrap() + 30.0).abs() < 0.01, "{mounted:?}");
}
