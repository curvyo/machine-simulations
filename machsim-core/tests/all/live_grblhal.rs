//! Criteria 16 and 17: the opt-in test against a freshly built grblHAL Simulator.
//! Ignored by default (no compiler, network or firmware in the gate); run it with
//! `bash scripts/build_grblhal.sh` and then
//! `cargo nextest run --workspace -E 'test(live)' --run-ignored only`.

use std::path::Path;
use std::process::{Command, Stdio};

use machsim_core::{AxisMask, ClockRate, FirmwareEvent, Machine, Mm, Run, parse_events};

use crate::support::fixture_dir;

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_live_stdin_min_ends_at_x_zero_with_2500_steps_each_way() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let simulator = root.join("firmware/grblhal-sim/build/grblHAL_sim");
    assert!(
        simulator.exists(),
        "run scripts/build_grblhal.sh first: {}",
        simulator.display()
    );
    let events_file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("live-stdin-min.events.txt");
    drop(std::fs::remove_file(&events_file));

    let input = std::fs::File::open(fixture_dir().join("stdin-min.input.txt")).unwrap();
    let status = Command::new(&simulator)
        .args(["-n", "-t", "0", "-E"])
        .arg(&events_file)
        .current_dir(Path::new(env!("CARGO_TARGET_TMPDIR")))
        .stdin(input)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "{status}");

    let text = std::fs::read_to_string(&events_file).unwrap();
    let events = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap();
    let (mut forward, mut backward) = (0, 0);
    for event in &events {
        if let FirmwareEvent::Step { axes, negative, .. } = event {
            assert_eq!(*axes, AxisMask(1));
            if negative.0 == 0 {
                forward += 1;
            } else {
                backward += 1;
            }
        }
    }
    assert_eq!((forward, backward), (2500, 2500));
    let run = Run::new(Machine::generic_3axis(), events).unwrap();
    assert_eq!(run.final_state().unwrap().position()[0], Mm(0.0));
}
