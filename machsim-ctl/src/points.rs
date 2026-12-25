//! The fault points of a run: the inputs file the simulator reads for them, and the check of their ranges against the machine
//! (spec kthx part D).

use anyhow::{Result, bail};
use machsim_core::config::Scenario;
use machsim_core::fault::Fault;
use machsim_core::points::{inputs_text, outside_travel};
use machsim_core::{ClockRate, Machine};

use crate::args::Run;

/// The idle gap of the run in ticks of the grblHAL clock.
pub fn idle_gap_ticks(run: &Run) -> u64 {
    let gap = (run.idle_gap * f64::from(ClockRate::GRBLHAL_SIM.hz())).round();
    // invariant: the gap is a non-negative number of seconds checked by the argument parser.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let gap = gap as u64;
    gap
}

/// The inputs file of `run`: `rules` and, when a fault acts on the simulated clock, its fault points and the gap.
pub fn inputs(
    run: &Run,
    machine: &Machine,
    faults: &[Fault],
    rules: Option<&str>,
) -> Option<String> {
    inputs_text(rules, machine, faults, idle_gap_ticks(run))
}

/// A `position` range that is not inside the travel of its axis is named at its place in the scenario file:
/// `<file>:<line>:<column>: <message>`.
///
/// # Errors
/// The first range outside the travel.
pub fn check_ranges(run: &Run, scenario: &Scenario, machine: &Machine) -> Result<()> {
    let Some(found) = outside_travel(machine, &scenario.faults) else {
        return Ok(());
    };
    let letter = ["x", "y", "z"].get(found.axis).copied().unwrap_or("?");
    let file = run
        .scenario
        .as_ref()
        .map_or_else(String::new, |path| path.display().to_string());
    let (line, column) = scenario
        .fault_places
        .get(found.fault)
        .and_then(|places| places.get(found.axis).copied().flatten())
        .unwrap_or((1, 1));
    bail!(
        "{file}:{line}:{column}: `position.{letter}` is [{}, {}], outside the travel of axis {letter} on this machine ([{}, {}] mm)",
        found.range.0.0,
        found.range.1.0,
        found.travel.0.0,
        found.travel.1.0
    );
}
