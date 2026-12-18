//! A mill's tool going into its table: the warnings follow the events (spec mr92 part B).

use crate::stream::{ServerMessage, WarningCode};
use crate::table_run::TableRun;
use crate::{FirmwareEvent, Ns};

use super::Playback;

impl Playback {
    /// The table check from the machine, the tool table and the start tool as they are now (a laser has none).
    pub(super) fn reset_table_run(&mut self) {
        self.table_run = TableRun::new(&self.machine, self.tools.clone(), self.plan.start);
        self.table_start.clone_from(&self.table_run);
        self.table_next = 0;
    }

    /// Feeds one event to the table check and sends the warning it raised.
    pub(super) fn feed_table(&mut self, out: &mut Vec<ServerMessage>) {
        let Some(run) = &mut self.table_run else {
            return;
        };
        if self.next <= self.table_next {
            return;
        }
        if let Some(event) = self.events.get(self.next - 1) {
            run.apply(event);
        }
        self.table_next = self.next;
        self.send_table_warnings(out);
    }

    fn send_table_warnings(&mut self, out: &mut Vec<ServerMessage>) {
        let Some(run) = &self.table_run else { return };
        let found = run.warnings();
        out.extend(
            found
                .iter()
                .skip(self.table_warned)
                .map(|warning| ServerMessage::Warning {
                    at_ns: warning.at,
                    code: WarningCode::ToolInTable,
                    text: warning.text(),
                }),
        );
        self.table_warned = self.table_warned.max(found.len());
    }

    /// A seek: the check is replayed from the start to `target`.
    pub(super) fn seek_table(&mut self, target: Ns) -> Vec<ServerMessage> {
        let Some(start) = &self.table_start else {
            return Vec::new();
        };
        let mut run = start.clone();
        let count = self.events.partition_point(|event| event.at() <= target);
        for event in &self.events[..count] {
            run.apply(event);
        }
        self.table_run = Some(run);
        self.table_next = count;
        // The replay starts over: a warning the client was sent before the seek comes again when the run passes it.
        self.table_warned = 0;
        let mut out = Vec::new();
        self.send_table_warnings(&mut out);
        out
    }

    /// A late live client: `history` goes into the check at once.
    pub(super) fn catch_up_table(&mut self, history: &[FirmwareEvent]) -> Vec<ServerMessage> {
        let Some(run) = &mut self.table_run else {
            return Vec::new();
        };
        for event in history {
            run.apply(event);
        }
        self.table_next = self.events.len() + history.len();
        let mut out = Vec::new();
        self.send_table_warnings(&mut out);
        out
    }
}
