//! Replaces the host-dependent idle time of an event file by a fixed gap between two steps.

/// A line of the event file that `rebase_idle` could not read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("event file line {line}: {reason}")]
pub struct RebaseError {
    /// 1-based line number.
    pub line: usize,
    /// What is wrong.
    pub reason: &'static str,
}

/// An idle group: from an `I 1` until the next step.
struct Group {
    /// Ticks spent busy without stepping inside the group (a dwell), so a dwell keeps its length.
    busy: u64,
    /// The tick of the `I 0` that began a busy stretch not yet closed by an `I 1`.
    busy_since: Option<u64>,
}

/// Rewrites an event file so that between the last step before an idle group (or tick 0 at the start of the file) and
/// the first step after it lie exactly `gap` ticks plus the time the firmware itself spent busy without stepping
/// inside the group (a dwell). The marker lines (`<tick> I <0|1>`, see the tap patch) are dropped; every other
/// event in the group (spindle, coolant, tool) is moved to the tick of the event before it (the step, or an event after the step), in file order; everything
/// after the group moves with its first step. Time spent waiting for the sender or a tool change, and the host's
/// delay before the first step, is what the gap replaces. A group still open at the end of the file ends there.
///
/// # Errors
/// A line without a numeric tick or tag, or an `I` line without 0 or 1.
pub fn rebase_idle(text: &str, gap: u64) -> Result<String, RebaseError> {
    let mut out = String::with_capacity(text.len());
    let mut shift: i128 = 0;
    let mut last_step: u64 = 0;
    let mut last_out: u64 = 0;
    let mut group: Option<Group> = None;
    for (index, raw) in text.lines().enumerate() {
        let error = |reason| RebaseError {
            line: index + 1,
            reason,
        };
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let (tick_text, rest) = line
            .split_once(char::is_whitespace)
            .ok_or(error("missing tag"))?;
        let tick: u64 = tick_text
            .parse()
            .map_err(|_| error("tick is not a number"))?;
        let rest = rest.trim_start();
        let mut fields = rest.split_whitespace();
        let tag = fields.next().ok_or(error("missing tag"))?;
        let new_tick = match tag {
            "I" => {
                idle_marker(&mut group, tick, fields.next()).map_err(error)?;
                continue;
            }
            "S" => {
                let new_tick = match group.take() {
                    Some(group) => last_step + gap + group.busy,
                    None => shifted(tick, shift).ok_or(error("rebased tick is negative"))?,
                };
                shift = i128::from(tick) - i128::from(new_tick);
                last_step = new_tick;
                new_tick
            }
            _ if group.is_some() => last_out,
            _ => shifted(tick, shift).ok_or(error("rebased tick is negative"))?,
        };
        last_out = new_tick;
        out.push_str(&new_tick.to_string());
        out.push(' ');
        out.push_str(rest);
        out.push('\n');
    }
    Ok(out)
}

/// Applies one `I` line: `1` opens a group or ends a busy stretch, `0` starts one.
fn idle_marker(
    group: &mut Option<Group>,
    tick: u64,
    marker: Option<&str>,
) -> Result<(), &'static str> {
    match marker {
        Some("1") => match group.as_mut() {
            None => {
                *group = Some(Group {
                    busy: 0,
                    busy_since: None,
                });
            }
            Some(group) => {
                if let Some(since) = group.busy_since.take() {
                    group.busy += tick.saturating_sub(since);
                }
            }
        },
        Some("0") => {
            if let Some(group) = group.as_mut() {
                group.busy_since.get_or_insert(tick);
            }
        }
        _ => return Err("idle marker is not 0 or 1"),
    }
    Ok(())
}

fn shifted(tick: u64, shift: i128) -> Option<u64> {
    u64::try_from(i128::from(tick) - shift).ok()
}
