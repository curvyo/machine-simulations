//! The dump's view of lost steps: the keys `commanded` and `lost_steps` and the warnings `near_limit` and `lost_steps` (spec ds2m).

use serde::Serialize;

use super::{Axes, WarningOut, axis_name, mm3};
use crate::slip::{Slip, SlipKind};
use crate::{Machine, MachineState, Mm};

/// The rest of a `lost_steps` warning, after `kind`, `axis` and `time_ns`.
#[derive(Serialize)]
pub(super) struct LostFields {
    steps: i64,
    mm: f64,
    cause: &'static str,
    value: f64,
    limit: f64,
    position: Axes<f64>,
}

/// The rest of a `near_limit` warning.
#[derive(Serialize)]
pub(super) struct NearFields {
    cause: &'static str,
    value: f64,
    limit: f64,
}

/// What a warning holds beyond `kind`, `axis` and `time_ns`.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum SlipFields {
    Lost(LostFields),
    Near(NearFields),
}

/// A length in mm rounded to 0.001.
fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0 + 0.0
}

/// `commanded` and `lost_steps`: only for a machine with a stall limit.
pub(super) fn keys(machine: &Machine, state: &MachineState) -> Option<(Axes<f64>, Axes<i64>)> {
    if !machine.has_stall_limits() {
        return None;
    }
    let commanded = state.commanded();
    let at = |index: usize| mm3(commanded.get(index).copied().unwrap_or(Mm(0.0)));
    let lost = |index: usize| state.lost().get(index).copied().unwrap_or(0);
    Some((
        Axes {
            x: at(0),
            y: at(1),
            z: at(2),
        },
        Axes {
            x: lost(0),
            y: lost(1),
            z: lost(2),
        },
    ))
}

/// The warnings of one applied event, in the order they were found; `state` is the state after the event.
pub(super) fn warnings(
    machine: &Machine,
    state: &MachineState,
) -> impl Iterator<Item = WarningOut> {
    state
        .slips()
        .iter()
        .map(|slip| warning(machine, state, slip))
}

fn warning(machine: &Machine, state: &MachineState, slip: &Slip) -> WarningOut {
    let fields = match slip.kind {
        SlipKind::Near => SlipFields::Near(NearFields {
            cause: slip.cause.name(),
            value: round3(slip.value),
            limit: round3(slip.limit),
        }),
        SlipKind::Lost(steps) => {
            let per_mm = machine
                .axis(slip.axis)
                .map_or(1.0, |axis| axis.steps_per_mm.0);
            let position = state.position();
            let at = |index: usize| mm3(position.get(index).copied().unwrap_or(Mm(0.0)));
            #[allow(clippy::cast_precision_loss)]
            let mm = steps as f64 / per_mm;
            SlipFields::Lost(LostFields {
                steps,
                mm: round3(mm),
                cause: slip.cause.name(),
                value: round3(slip.value),
                limit: round3(slip.limit),
                position: Axes {
                    x: at(0),
                    y: at(1),
                    z: at(2),
                },
            })
        }
    };
    WarningOut {
        kind: match slip.kind {
            SlipKind::Near => "near_limit",
            SlipKind::Lost(_) => "lost_steps",
        },
        axis: Some(axis_name(slip.axis)),
        time_ns: slip.at.0,
        position: None,
        s: None,
        line: None,
        slip: Some(fields),
    }
}
