//! What the live source remembers about the holds of a run, and how the worker thread notices them (spec hzak, part C).

use std::sync::Mutex;

use anyhow::Result;
use machsim_core::FirmwareEvent;
use machsim_core::job::{JobInfo, Mount};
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
}

/// One hold: why the sender waits, how many events had come when it began, and how it ended.
#[derive(Clone, Debug)]
pub struct HoldRecord {
    pub info: HoldInfo,
    pub at_events: usize,
    pub release: Option<Release>,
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
/// recorded behind those events. Once per hold.
pub(crate) fn note_hold(
    gate: &HoldGate,
    log: &Mutex<Log>,
    simulator: &Simulator,
    tail: &mut Tail,
    announced: &mut bool,
) -> Result<()> {
    let Some(info) = gate.pending() else {
        *announced = false;
        return Ok(());
    };
    if *announced {
        return Ok(());
    }
    *announced = true;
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
