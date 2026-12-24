//! The state dump of a run: the firmware's replies and the event file as of now, built by `machsim_core::dump`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use machsim_core::cut::ToolTable;
use machsim_core::dose::LaserSheet;
use machsim_core::dump::{self, Dump, Input, Reads, Reason, Transport};
use machsim_core::{ClockRate, Machine, parse_events, whole_lines};
use machsim_firmware_io::{Prober, rebase_idle_marked};

/// What a dump needs besides the firmware: the files and names of the run.
pub struct Dumper {
    machine: Machine,
    sheet: Option<LaserSheet>,
    tools: ToolTable,
    events: PathBuf,
    /// The idle gap of the rebased time base, in ticks.
    gap: u64,
    scenario: Option<String>,
    job: Option<String>,
    prober: Prober,
    /// Where the front ends listen; set once they do.
    transport: Mutex<Transport>,
    /// One dump at a time: two would each take the other's state.
    one_at_a_time: Mutex<()>,
    /// The last full read of `$$`, `$#` and `$G`: a dump taken while the machine runs shows it as stale.
    memory: Mutex<Reads>,
}

impl Dumper {
    pub fn new(
        (machine, sheet, scenario, job, tools): (
            Machine,
            Option<LaserSheet>,
            Option<String>,
            Option<String>,
            ToolTable,
        ),
        (events, gap): (&Path, u64),
        prober: Prober,
    ) -> Dumper {
        Dumper {
            machine,
            sheet,
            tools,
            events: events.to_path_buf(),
            gap,
            scenario,
            job,
            prober,
            transport: Mutex::new(Transport::default()),
            memory: Mutex::new(Reads::default()),
            one_at_a_time: Mutex::new(()),
        }
    }

    /// Reads the firmware once before any sender is let in, so that a dump taken while the machine runs has settings (marked
    /// stale) to show instead of none.
    pub fn seed(&self) -> Result<()> {
        self.dump(Reason::Request).map(drop)
    }

    /// Tells the dump where the front ends listen.
    pub fn listening(&self, tcp: Option<String>, pty: Option<String>) {
        *lock(&self.transport) = Transport { tcp, pty };
    }

    /// The dump of the run as it stands: asks the firmware, then reads the event file.
    pub fn dump(&self, reason: Reason) -> Result<Dump> {
        let _alone = lock(&self.one_at_a_time);
        let replies = self.prober.read();
        let (events, cut) = self.events_and_cut()?;
        let time_ns = dump::run_time(&events);
        let mut memory = lock(&self.memory);
        if replies.settings.is_some() {
            *memory = Reads {
                status: replies.status,
                settings: replies.settings,
                offsets: replies.offsets,
                parser: replies.parser,
                read_at_ns: Some(time_ns),
                stale: false,
            };
        } else {
            memory.status = replies.status;
            memory.stale = true;
        }
        let transport = lock(&self.transport).clone();
        let dump = dump::build(&Input {
            reason,
            scenario: self.scenario.as_deref(),
            job: self.job.as_deref(),
            machine: &self.machine,
            events: &events,
            reads: &memory,
            lines: self.prober.counts(),
            transport,
            sheet: self.sheet.as_ref(),
            tools: &self.tools,
        });
        // While the run goes on a last line without its end is the firmware writing it; at the end it is where the firmware
        // was stopped.
        Ok(match cut {
            Some(line) if reason == Reason::End => dump.cut_short(line),
            _ => dump,
        })
    }

    /// The line of the shut-off switch that took the power from the motors, once one did (spec anjs part A2).
    pub fn power_cut(&self) -> Result<Option<String>> {
        Ok(dump::power_cut_text(&self.machine, &self.events_now()?))
    }

    /// The events of the run so far in the rebased time base; a line the firmware is still writing is left out.
    fn events_now(&self) -> Result<Vec<machsim_core::FirmwareEvent>> {
        self.events_and_cut().map(|(events, _)| events)
    }

    /// `events_now`, and the number of the line left out when the file ends in the middle of one.
    fn events_and_cut(&self) -> Result<(Vec<machsim_core::FirmwareEvent>, Option<usize>)> {
        let text = std::fs::read_to_string(&self.events).context("read the event file")?;
        let (whole, cut) = whole_lines(&text);
        let rebased = rebase_idle_marked(whole, self.gap).context("rebase the event file")?;
        let events =
            parse_events(&rebased, ClockRate::GRBLHAL_SIM).context("read the event file")?;
        Ok((events, cut))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // A panicked holder leaves the value as it was; reading on is better than a second panic.
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
