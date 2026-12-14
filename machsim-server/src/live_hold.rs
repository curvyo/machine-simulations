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

/// When the sender has begun to wait at a hold: the firmware is quiet, so what it wrote is read once more, and the hold is
/// recorded behind those events. Once per hold: a hold is told from the last recorded one by what the sender waits at, not by
/// when the poll saw it, so two holds that follow each other within one poll are both recorded.
pub(crate) fn note_hold(
    gate: &HoldGate,
    log: &Mutex<Log>,
    simulator: &Simulator,
    tail: &mut Tail,
) -> Result<()> {
    let Some(info) = gate.pending() else {
        return Ok(());
    };
    let recorded = |log: &Log| {
        log.holds
            .last()
            .is_some_and(|record| record.release.is_none() && record.info == info)
    };
    if recorded(&lock(log)) {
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
