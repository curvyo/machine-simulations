//! Review findings of anjs part A1 (core side). Expected values are written by hand from the spec.

use machsim_core::config::parse_machine;
use machsim_core::dose::LaserRun;

use crate::support::step;

/// The head of a laser machine file with `[axis.x] start = 100` powers on at X 100, so the travel box of the run
/// (spec A1: `start` is the power-on position of every machine file) begins there, as the stream's Position does.
#[test]
fn the_laser_run_starts_at_the_machine_files_power_on_position() {
    let file = "config/machines/diode-laser-10w.toml";
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(file),
    )
    .unwrap()
    .replace("[axis.x]\n", "[axis.x]\nstart = 100\n");
    let machine = parse_machine(file, &text).unwrap().machine;
    let mut run = LaserRun::new(&machine, None).unwrap();
    // 250 steps at 250 steps/mm: one millimetre in +X, beam off.
    for n in 1..=250 {
        run.apply(&step(n * 1000, 0b001, 0));
    }
    let travel = run
        .meter()
        .travel
        .expect("the head moved with the beam off");
    assert!((travel.x1.0 - 101.0).abs() < 1e-6, "x1 is {}", travel.x1.0);
    assert!((travel.y1.0 - 0.0).abs() < 1e-6);
}

/// A failed `$H` after a successful one leaves the snapshot as the folded stream and the dump have it: the axes of the
/// last successful cycle (spec A1, dump `homed`).
#[test]
fn a_failed_home_keeps_the_last_successful_axes_in_the_snapshot() {
    use machsim_core::homing::HomingRun;
    use machsim_core::stream::ServerMessage;
    use machsim_core::{AxisMask, FirmwareEvent, Ns};
    let file = "config/machines/limits-router.toml";
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(file),
    )
    .unwrap();
    let machine = parse_machine(file, &text).unwrap().machine;
    let mut run = HomingRun::new(&machine);
    run.apply(&FirmwareEvent::Homed {
        at: Ns(1),
        axes: AxisMask(0b111),
        ok: true,
    });
    run.apply(&FirmwareEvent::Homed {
        at: Ns(2),
        axes: AxisMask(0b100),
        ok: false,
    });
    let snapshot = run.snapshot(Ns(3));
    assert!(
        snapshot
            .iter()
            .any(|m| matches!(m, ServerMessage::Homed { ok: true, axes, .. } if axes.len() == 3)),
        "{snapshot:?}"
    );
}
