//! The program line over time: which line a firmware event list is at, and where a line starts.

use crate::{FirmwareEvent, Ns};

/// The line after every `Line` event with `at <= t`; 0 (no line) before the first.
#[must_use]
pub(crate) fn line_at(events: &[FirmwareEvent], t: Ns) -> u32 {
    events
        .iter()
        .take_while(|event| event.at() <= t)
        .filter_map(|event| match *event {
            FirmwareEvent::Line { line, .. } => Some(line),
            _ => None,
        })
        .last()
        .unwrap_or(0)
}

/// The first `Line` event for `line`, else the first one for a larger number: its time and the line it is for.
/// `None` for line 0 and when no such event exists.
#[must_use]
pub(crate) fn first_event_of(events: &[FirmwareEvent], line: u32) -> Option<(Ns, u32)> {
    if line == 0 {
        return None;
    }
    let lines = || {
        events.iter().filter_map(|event| match *event {
            FirmwareEvent::Line { at, line } if line > 0 => Some((at, line)),
            _ => None,
        })
    };
    lines()
        .find(|&(_, found)| found == line)
        .or_else(|| lines().find(|&(_, found)| found > line))
}

/// Whether any event is a `Line`.
#[must_use]
pub(crate) fn has_lines(events: &[FirmwareEvent]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, FirmwareEvent::Line { .. }))
}
