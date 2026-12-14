//! What the live source remembers about the holds of a run, and how the worker thread notices them (spec hzak, part C).

use std::sync::Mutex;

use anyhow::Result;
use machsim_core::changer::Intervention;
use machsim_core::job::{JobInfo, Mount};
use machsim_core::{FirmwareEvent, ToolNumber};
use machsim_firmware_io::{HoldGate, HoldInfo, Simulator};

use crate::live::{Log, lock};
use crate::live_tail::Tail;

/// What the client is told when the customer lets a hold go.
#[derive(Clone, Debug)]
pub struct Release {
    /// The mount table now.
    pub mounts: Vec<Mount>,
    /// The job and the names in `jobs/` when the mounts changed it.
    pub job: Option<(JobInfo, Vec<String>)>,
    /// The tool the customer put in by hand at an `M0`, when it is not the one in the spindle.
    pub hand: Option<u32>,
}

/// One hold: why the sender waits, how many events had come when it began, and how it ended.
#[derive(Clone, Debug)]
pub struct HoldRecord {
    pub info: HoldInfo,
    pub at_events: usize,
    pub release: Option<Release>,
}

/// What the customer decided at the holds that are over, with the index of the first event after each: the mount table, then
/// the tool put in by hand, if any.
pub fn steps_of(holds: &[HoldRecord]) -> Vec<(usize, Intervention)> {
    let mut steps = Vec::new();
    for record in holds {
        let Some(release) = &record.release else {
            continue;
        };
        steps.push((
            record.at_events,
            Intervention::Mounts(release.mounts.clone()),
        ));
        if let Some(tool) = release.hand {
            steps.push((record.at_events, Intervention::ByHand(ToolNumber(tool))));
        }
    }
    steps
}

/// Adds events the firmware wrote to the log and remembers the tool number it has.
pub(crate) fn extend(log: &Mutex<Log>, new: Vec<FirmwareEvent>) {
    let mut log = lock(log);
    for event in &new {
        if let FirmwareEvent::ToolChanged { tool, .. } = event {
            log.firmware_tool = Some(tool.0);
        }
    }
    log.events.extend(new);
}

/// Whether the last record is this hold, open or already released. The gate shows the hold until the sender wakes after the
/// release, so a hold that was just released must not be taken for a new one; a program line asks for a hold only once, so
/// the line tells holds apart.
fn is_recorded(log: &Log, info: HoldInfo) -> bool {
    log.holds.last().is_some_and(|record| record.info == info)
}

/// When the sender has begun to wait at a hold: the firmware is quiet, so what it wrote is read once more, and the hold is
/// recorded behind those events. Once per hold: a hold is told from the last recorded one by what the sender waits at (its
/// program line), not by when the poll saw it, so two holds that follow each other within one poll are both recorded, and a
/// hold the customer has just released is not recorded again while the gate still shows it.
pub(crate) fn note_hold(
    gate: &HoldGate,
    log: &Mutex<Log>,
    simulator: &Simulator,
    tail: &mut Tail,
) -> Result<()> {
    let Some(info) = gate.pending() else {
        return Ok(());
    };
    if is_recorded(&lock(log), info) {
        return Ok(());
    }
    simulator.flush_events();
    extend(log, tail.poll()?);
    let mut log = lock(log);
    let at_events = log.events.len();
    log.holds.push(HoldRecord {
        info,
        at_events,
        release: None,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use machsim_firmware_io::HoldKind;

    fn info(line: u32) -> HoldInfo {
        HoldInfo {
            kind: HoldKind::ProgramPause,
            line,
            tool: None,
        }
    }

    fn record(line: u32, released: bool) -> HoldRecord {
        HoldRecord {
            info: info(line),
            at_events: 0,
            release: released.then(|| Release {
                mounts: Vec::new(),
                job: None,
                hand: None,
            }),
        }
    }

    #[test]
    fn a_released_hold_that_the_gate_still_shows_is_not_recorded_again() {
        let mut log = Log::default();
        log.holds.push(record(2, true));
        assert!(is_recorded(&log, info(2)), "released hold taken for new");
        assert!(!is_recorded(&log, info(3)), "the next line is a new hold");
        let mut open = Log::default();
        open.holds.push(record(2, false));
        assert!(is_recorded(&open, info(2)));
        assert!(!is_recorded(&Log::default(), info(2)));
    }
}
