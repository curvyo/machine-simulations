//! The fault points of the inputs file the tap reads: the idle gap that fixes the run clock, and one `at` line per fault that
//! fires on the simulated clock (spec kthx part D, ADR kjrm decision 3).
//!
//! The file is the one of spec anjs (`machsim-inputs 1` and `2`, the probe and switch lines): part D keeps every line of it
//! and gives the whole file the next header, `machsim-inputs 3`, which also tells the tap to read commands on its stdin. A run
//! with an `input` fault (spec anjs part B) has header 4: the same lines, and the tap presses control inputs on command.

use std::fmt::Write;

use crate::fault::{Fault, FaultReport, Region, Trigger};
use crate::{Axis, FirmwareEvent, Machine, MachineState, Mm, Ns};

/// The first line of an inputs file with fault points and a command pipe (spec kthx part D).
pub const INPUTS_HEADER_POINTS: &str = "machsim-inputs 3";
/// The first line of an inputs file of a run whose scenario presses control inputs (spec anjs part B): header 3 and the
/// `input` command, and the tap writes the firmware's every state change and treats a machine that stands in a hold, behind its
/// door or in an alarm as waiting.
pub const INPUTS_HEADER_INPUTS: &str = "machsim-inputs 4";
/// Whether `text` is the inputs file of a run that has fault points and a command pipe (header 3 or 4).
#[must_use]
pub fn has_command_pipe(text: &str) -> bool {
    text.starts_with(INPUTS_HEADER_POINTS) || text.starts_with(INPUTS_HEADER_INPUTS)
}
/// A box edge of an axis the fault leaves out: further out than any step count a run reaches (the tap's own bound).
pub const UNBOUNDED_STEPS: i64 = 1 << 40;
/// Slack (in steps) of the rounding of a range to whole steps: `50 mm` at 250 steps per mm must not become step 12 501 by
/// a float error.
const STEP_SLACK: f64 = 1e-6;

/// A `position` range that lies outside the travel of its axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutsideTravel {
    /// The fault in file order.
    pub fault: usize,
    /// The axis: 0, 1 or 2.
    pub axis: usize,
    /// The range as written.
    pub range: (Mm, Mm),
    /// The travel of the axis.
    pub travel: (Mm, Mm),
}

/// The first `position` range of `faults` that is not inside the travel of its axis on `machine` (an axis the machine lacks
/// has no travel).
#[must_use]
pub fn outside_travel(machine: &Machine, faults: &[Fault]) -> Option<OutsideTravel> {
    for (index, fault) in faults.iter().enumerate() {
        let Trigger::Position(region) = fault.trigger else {
            continue;
        };
        for (axis, range) in region.axes.iter().enumerate() {
            let Some((lo, hi)) = *range else { continue };
            let travel = u8::try_from(axis)
                .ok()
                .and_then(|axis| machine.axis(Axis(axis)))
                .map_or((Mm(0.0), Mm(0.0)), |config| {
                    (config.travel_min, config.travel_max)
                });
            if lo.0 < travel.0.0 || hi.0 > travel.1.0 {
                return Some(OutsideTravel {
                    fault: index,
                    axis,
                    range: (lo, hi),
                    travel,
                });
            }
        }
    }
    None
}

/// The inputs file of a run: `rules` (the text of `probe::Rules::text`, or none) unchanged but for its header, then
/// `gap <ticks>` and one `at` line per fault with a `time` or `position` trigger. An `input` fault at a line needs no line of
/// its own, only the header 4 and the pipe. Without a fault that needs the tap the
/// text is `rules` as it is, byte for byte, so that runs without fault points keep their file.
///
/// `at <n> time <ticks>` fires at the first step whose run time is at or above `ticks`; `at <n> box <x0> <y0> <z0> <x1> <y1> <z1>`
/// at the first step that leaves the counters inside the box (steps from the power-on position, inclusive). `n` is the
/// fault's index in the file, the number of its `F` events.
#[must_use]
pub fn inputs_text(
    rules: Option<&str>,
    machine: &Machine,
    faults: &[Fault],
    gap_ticks: u64,
) -> Option<String> {
    if !faults.iter().any(Fault::needs_tap) {
        return rules.map(str::to_owned);
    }
    let header = if faults.iter().any(Fault::presses_input) {
        INPUTS_HEADER_INPUTS
    } else {
        INPUTS_HEADER_POINTS
    };
    let mut out = format!("{header}\n");
    for line in rules.unwrap_or_default().lines().skip(1) {
        out.push_str(line);
        out.push('\n');
    }
    let _ = writeln!(out, "gap {gap_ticks}");
    for (index, fault) in faults.iter().enumerate() {
        match fault.trigger {
            Trigger::Line(_) => {}
            Trigger::Time(ticks) => {
                let _ = writeln!(out, "at {index} time {ticks}");
            }
            Trigger::Position(region) => {
                let [x0, y0, z0, x1, y1, z1] = box_steps(machine, region);
                let _ = writeln!(out, "at {index} box {x0} {y0} {z0} {x1} {y1} {z1}");
            }
        }
    }
    Some(out)
}

/// Where the machine was when each fault point was first reached: the run time of its first `F` event and the position
/// then (mm, rounded to 0.001 as the dump writes positions). Index `n` is the fault's number.
#[must_use]
pub fn reached(machine: &Machine, events: &[FirmwareEvent]) -> Vec<Option<(Ns, [f64; 3])>> {
    let mut state = MachineState::new(machine);
    let mut found: Vec<Option<(Ns, [f64; 3])>> = Vec::new();
    for event in events {
        // A step on an axis the machine lacks is left out, as the dump leaves it out.
        let _ = state.apply(event);
        let FirmwareEvent::FaultPoint { at, n } = *event else {
            continue;
        };
        let n = n as usize;
        if found.len() <= n {
            found.resize(n + 1, None);
        }
        if found[n].is_none() {
            let position = state.commanded();
            let at_axis = |index: usize| {
                let mm = position.get(index).map_or(0.0, |mm| mm.0);
                (mm * 1000.0).round() / 1000.0 + 0.0
            };
            found[n] = Some((at, [at_axis(0), at_axis(1), at_axis(2)]));
        }
    }
    found
}

/// The report of the fault script with the moment each fired fault point was reached.
#[must_use]
pub fn placed(
    reports: Vec<FaultReport>,
    machine: &Machine,
    events: &[FirmwareEvent],
) -> Vec<FaultReport> {
    let found = reached(machine, events);
    reports
        .into_iter()
        .enumerate()
        .map(
            |(index, report)| match found.get(index).copied().flatten() {
                Some((at, position)) if report.fired() => report.reached(at, position),
                _ => report,
            },
        )
        .collect()
}

/// The box as `[x0, y0, z0, x1, y1, z1]` in steps from the power-on position.
fn box_steps(machine: &Machine, region: Region) -> [i64; 6] {
    let mut low = [-UNBOUNDED_STEPS; 3];
    let mut high = [UNBOUNDED_STEPS; 3];
    for (index, range) in region.axes.iter().enumerate() {
        let Some((lo, hi)) = *range else { continue };
        let Some(axis) = u8::try_from(index).ok().map(Axis) else {
            continue;
        };
        let Some(config) = machine.axis(axis) else {
            continue;
        };
        let (start, per_mm) = (machine.start(axis).0, config.steps_per_mm.0);
        // Step counts stay far inside the i64 range; `as` saturates.
        #[allow(clippy::cast_possible_truncation)]
        {
            low[index] = ((lo.0 - start) * per_mm - STEP_SLACK).ceil() as i64;
            high[index] = ((hi.0 - start) * per_mm + STEP_SLACK).floor() as i64;
        }
    }
    [low[0], low[1], low[2], high[0], high[1], high[2]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fault::{FaultKind, ticks_of};
    use crate::pin::Pin;

    fn fault(kind: FaultKind, trigger: Trigger) -> Fault {
        Fault {
            id: "f".to_owned(),
            kind,
            trigger,
        }
    }

    fn x_range(lo: f64, hi: f64) -> Trigger {
        Trigger::Position(Region {
            axes: [Some((Mm(lo), Mm(hi))), None, None],
        })
    }

    const ROUTER: &str = "machsim-probe 1\nbox 1 16250 6250 23750 13750 -2500\n";

    #[test]
    fn a_run_without_fault_points_keeps_its_file_byte_for_byte() {
        let machine = Machine::generic_3axis();
        let faults = [fault(FaultKind::Stuck, Trigger::Line(3))];
        assert_eq!(
            inputs_text(Some(ROUTER), &machine, &faults, 16_000_000).as_deref(),
            Some(ROUTER)
        );
        assert_eq!(inputs_text(None, &machine, &faults, 16_000_000), None);
    }

    #[test]
    fn fault_points_take_header_3_keep_the_probe_lines_and_add_gap_and_at_lines() {
        let machine = Machine::generic_3axis();
        let faults = [
            fault(FaultKind::Reset, x_range(50.0, 300.0)),
            fault(FaultKind::Stuck, Trigger::Line(3)),
            fault(FaultKind::Stuck, Trigger::Time(ticks_of(2.0))),
        ];
        let text = inputs_text(Some(ROUTER), &machine, &faults, 16_000_000).unwrap();
        // 250 steps per mm and a power-on position of 0 (the generic machine): 50 mm is step 12 500, 300 mm step 75 000.
        let unbounded = 1_i64 << 40;
        assert_eq!(
            text,
            format!(
                "machsim-inputs 3\nbox 1 16250 6250 23750 13750 -2500\ngap 16000000\nat 0 box 12500 -{unbounded} -{unbounded} 75000 {unbounded} {unbounded}\nat 2 time 32000000\n"
            )
        );
    }

    #[test]
    fn a_delay_on_a_line_needs_the_file_but_no_at_line() {
        let machine = Machine::generic_3axis();
        let faults = [fault(
            FaultKind::Delay { ticks: 24_000_000 },
            Trigger::Line(3),
        )];
        assert_eq!(
            inputs_text(None, &machine, &faults, 16_000_000).as_deref(),
            Some("machsim-inputs 3\ngap 16000000\n")
        );
    }

    fn press(pin: Pin, trigger: Trigger) -> Fault {
        fault(
            FaultKind::Input {
                pin,
                level: crate::fault::Level::On,
                duration: Some(32_000_000),
            },
            trigger,
        )
    }

    #[test]
    fn an_input_fault_takes_header_4_and_its_at_line_is_that_of_any_point() {
        let machine = Machine::generic_3axis();
        let faults = [press(Pin::Door, x_range(50.0, 300.0))];
        let text = inputs_text(None, &machine, &faults, 16_000_000).unwrap();
        let unbounded = 1_i64 << 40;
        assert_eq!(
            text,
            format!(
                "machsim-inputs 4\ngap 16000000\nat 0 box 12500 -{unbounded} -{unbounded} 75000 {unbounded} {unbounded}\n"
            )
        );
        assert!(has_command_pipe(&text));
    }

    #[test]
    fn an_input_fault_at_a_line_needs_the_file_and_no_at_line() {
        let machine = Machine::generic_3axis();
        let faults = [press(Pin::Estop, Trigger::Line(3))];
        assert_eq!(
            inputs_text(Some(ROUTER), &machine, &faults, 16_000_000).as_deref(),
            Some("machsim-inputs 4\nbox 1 16250 6250 23750 13750 -2500\ngap 16000000\n")
        );
    }

    #[test]
    fn only_a_run_that_presses_inputs_has_header_4() {
        let machine = Machine::generic_3axis();
        let faults = [
            fault(FaultKind::Reset, x_range(50.0, 300.0)),
            press(Pin::Hold, Trigger::Line(2)),
        ];
        assert!(
            inputs_text(None, &machine, &faults, 1)
                .unwrap()
                .starts_with("machsim-inputs 4\n")
        );
        assert!(
            inputs_text(None, &machine, &faults[..1], 1)
                .unwrap()
                .starts_with("machsim-inputs 3\n")
        );
        assert!(!has_command_pipe("machsim-inputs 2\nstop x max 1\n"));
    }

    #[test]
    fn a_limit_line_survives_the_new_header() {
        let machine = Machine::generic_3axis();
        let rules = "machsim-inputs 2\nlimit x min -250 no\nstop x max 7000\n";
        let faults = [fault(FaultKind::Stuck, Trigger::Time(1))];
        let text = inputs_text(Some(rules), &machine, &faults, 1).unwrap();
        assert!(
            text.starts_with("machsim-inputs 3\nlimit x min -250 no\nstop x max 7000\ngap 1\n")
        );
    }

    #[test]
    fn a_range_is_rounded_inwards_to_whole_steps_with_a_tolerance() {
        let machine = Machine::generic_3axis();
        // 50.2 * 250 is 12550.000000000002 in floating point: the lower edge is step 12 550, not 12 551.
        let faults = [fault(FaultKind::Stuck, x_range(50.2, 50.402))];
        let text = inputs_text(None, &machine, &faults, 1).unwrap();
        assert!(text.contains("at 0 box 12550 "), "{text}");
        assert!(text.contains(" 12600 "), "{text}");
    }

    #[test]
    fn a_range_outside_the_travel_is_found_with_its_axis_and_travel() {
        let machine = Machine::generic_3axis();
        let (min, max) = {
            let x = machine.axis(Axis(0)).unwrap();
            (x.travel_min, x.travel_max)
        };
        let inside = [fault(FaultKind::Reset, x_range(min.0, max.0))];
        assert_eq!(outside_travel(&machine, &inside), None);
        let beyond = [
            fault(FaultKind::Reset, x_range(min.0, max.0)),
            fault(FaultKind::Reset, x_range(min.0, max.0 + 1.0)),
        ];
        let found = outside_travel(&machine, &beyond).unwrap();
        assert_eq!((found.fault, found.axis), (1, 0));
        assert_eq!(found.travel, (min, max));
    }
}
