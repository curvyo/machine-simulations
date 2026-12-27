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
/// A message (`W`, spec zr2q part A-iii) moves like a spindle line and keeps its text byte for byte. A program line marker (`L`, spec 8s5x) belongs to the step it precedes: inside a group it is written at the
/// rebased tick of the first step after the group, so that it stays on the tick of its step. A power change (`Q`, spec
/// qrdr) is written by the stepper on the step clock and belongs to its step in the same way; moved like a spindle line
/// it would take the host's latency of the line before it (measured: 0.5 ms between two runs), which spec qrdr
/// criterion 3 forbids.
///
/// # Errors
/// A line without a numeric tick or tag, or an `I` line without 0 or 1.
pub fn rebase_idle(text: &str, gap: u64) -> Result<String, RebaseError> {
    rebase(text, gap, false)
}

/// `rebase_idle` that keeps one `I 1` line per idle group, on the tick of the event before the group (the step that
/// ends the busy stretch; tick 0 at the start of the file). The gap that follows is host time, not machine time, and
/// a consumer that counts time between steps (spec qrdr, the laser dose) must not count it: without the marker the
/// rebased file has nothing between the two steps. The other lines are as `rebase_idle` writes them.
///
/// # Errors
/// As `rebase_idle`.
pub fn rebase_idle_marked(text: &str, gap: u64) -> Result<String, RebaseError> {
    rebase(text, gap, true)
}

fn rebase(text: &str, gap: u64, keep_marker: bool) -> Result<String, RebaseError> {
    let mut out = String::with_capacity(text.len());
    let mut shift: i128 = 0;
    let mut last_step: u64 = 0;
    let mut last_out: u64 = 0;
    let mut group: Option<Group> = None;
    // `L` lines inside a group, written when the step they precede has its new tick.
    let mut markers: Vec<&str> = Vec::new();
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
        // A message's text (`W`, spec zr2q part A-iii) is kept exactly, spaces at its end included.
        let rest = if tag == "W" {
            raw.trim_start()
                .split_once(char::is_whitespace)
                .map_or(rest, |(_, after)| after.trim_start())
        } else {
            rest
        };
        let new_tick = match tag {
            "I" => {
                let opened = group.is_none();
                idle_marker(&mut group, tick, fields.next()).map_err(error)?;
                if keep_marker && opened && group.is_some() {
                    push_line(&mut out, last_out, "I 1");
                }
                continue;
            }
            "L" | "Q" if group.is_some() => {
                markers.push(rest);
                continue;
            }
            "S" => {
                let new_tick = match group.take() {
                    Some(group) => last_step + gap + group.busy,
                    None => shifted(tick, shift).ok_or(error("rebased tick is negative"))?,
                };
                shift = i128::from(tick) - i128::from(new_tick);
                last_step = new_tick;
                for marker in markers.drain(..) {
                    push_line(&mut out, new_tick, marker);
                }
                new_tick
            }
            _ if group.is_some() => last_out,
            _ => shifted(tick, shift).ok_or(error("rebased tick is negative"))?,
        };
        last_out = new_tick;
        push_line(&mut out, new_tick, rest);
    }
    // A marker with no step after it (the file ends inside a group) stays where the event before it is.
    for marker in markers {
        push_line(&mut out, last_out, marker);
    }
    Ok(out)
}

fn push_line(out: &mut String, tick: u64, rest: &str) {
    out.push_str(&tick.to_string());
    out.push(' ');
    out.push_str(rest);
    out.push('\n');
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

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::rebase_idle;

    /// Spec kthx part A, criterion 14: an alarm `A` and a fault point `F` move like `M` and `C` (spindle, coolant).
    #[test]
    fn alarm_and_fault_point_events_move_with_the_step_before_them_and_after_the_group() {
        let text = "16 S 1 0\n32 I 1\n40 A 3\n48 F 1\n48 M 1000\n1000 S 1 0\n1016 A 5\n1032 F 2\n";
        assert_eq!(
            rebase_idle(text, 16).unwrap(),
            "16 S 1 0\n16 A 3\n16 F 1\n16 M 1000\n32 S 1 0\n48 A 5\n64 F 2\n"
        );
    }

    /// Spec zr2q part A-iii: a message `W` moves with the event before it like an alarm, and its text is kept exactly (spaces at
    /// its end, words that look like tags, an empty text).
    #[test]
    fn a_message_moves_with_the_step_before_it_and_keeps_its_text() {
        let text =
            "16 S 1 0\n32 I 1\n40 W I 1  and 2 S 9  \n41 W \n1000 I 0\n1000 S 1 0\n1016 W after\n";
        assert_eq!(
            rebase_idle(text, 16).unwrap(),
            "16 S 1 0\n16 W I 1  and 2 S 9  \n16 W \n32 S 1 0\n48 W after\n"
        );
    }

    /// Spec anjs part A1, criterion 6: the state `R` and the homing result `H` of a cycle that starts after a wait move like
    /// an alarm; the input line `N` is written on the tick of its step and keeps its distance to it.
    #[test]
    fn state_input_and_homed_events_keep_their_place_around_an_idle_group() {
        let text = "16 S 4 0\n32 I 1\n40 R home\n1000 I 0\n1000 S 4 0\n1000 N Z\n1016 S 4 4\n1016 N -\n1100 H XYZ 1\n1100 R idle\n";
        assert_eq!(
            rebase_idle(text, 16).unwrap(),
            "16 S 4 0\n16 R home\n32 S 4 0\n32 N Z\n48 S 4 4\n48 N -\n132 H XYZ 1\n132 R idle\n"
        );
    }

    /// The run clock of the tap (spec kthx part D, `rc_idle` and `rc_step` in the patch) written here as it is written in C:
    /// a fault point on a time fires at the first step whose run time is at or after it, so this must give the tick that
    /// `rebase_idle` gives every step. The same marker sequences run through both.
    struct RunClock {
        gap: u64,
        last_step: u64,
        shift: i64,
        group: bool,
        busy: u64,
        busy_since: Option<u64>,
    }

    impl RunClock {
        fn new(gap: u64) -> RunClock {
            RunClock {
                gap,
                last_step: 0,
                shift: 0,
                group: true,
                busy: 0,
                busy_since: None,
            }
        }

        fn idle(&mut self, tick: u64, value: u64) {
            if value == 1 {
                if !self.group {
                    self.group = true;
                    self.busy = 0;
                    self.busy_since = None;
                } else if let Some(since) = self.busy_since.take() {
                    self.busy += tick.saturating_sub(since);
                }
            } else if self.group && self.busy_since.is_none() {
                self.busy_since = Some(tick);
            }
        }

        fn step(&mut self, tick: u64) -> u64 {
            let run = if self.group {
                self.group = false;
                self.last_step + self.gap + self.busy
            } else {
                u64::try_from(i64::try_from(tick).unwrap() - self.shift).unwrap()
            };
            self.shift = i64::try_from(tick).unwrap() - i64::try_from(run).unwrap();
            self.last_step = run;
            run
        }
    }

    /// The step ticks of `text` after `rebase_idle`, and the ticks the mirror gives the same lines in file order.
    fn both(text: &str, gap: u64) -> (Vec<u64>, Vec<u64>) {
        let rebased: Vec<u64> = rebase_idle(text, gap)
            .unwrap()
            .lines()
            .filter(|line| line.split(' ').nth(1) == Some("S"))
            .map(|line| line.split(' ').next().unwrap().parse().unwrap())
            .collect();
        let mut clock = RunClock::new(gap);
        let mut mirrored = Vec::new();
        for line in text.lines() {
            let mut words = line.split(' ');
            let tick: u64 = words.next().unwrap().parse().unwrap();
            match words.next().unwrap() {
                "I" => clock.idle(tick, words.next().unwrap().parse().unwrap()),
                "S" => mirrored.push(clock.step(tick)),
                _ => {}
            }
        }
        (rebased, mirrored)
    }

    #[test]
    fn the_tap_s_run_clock_gives_the_tick_rebase_idle_gives_every_step() {
        let sequences = [
            // The first step comes `gap` after the start, steps keep their distance, a group closes at its first step.
            "0 I 1\n900 I 0\n900 S 1 0\n1700 S 1 0\n1800 I 1\n99000 I 0\n99000 S 1 0\n99800 S 1 0\n",
            // A dwell inside a group keeps its length; a second busy stretch that never closes is dropped at the step.
            "0 I 1\n100 I 0\n100 S 1 0\n200 I 1\n300 I 0\n700 I 1\n5000 I 0\n5000 S 2 0\n6000 I 1\n6100 I 0\n9000 S 2 0\n",
            // Events that are not markers or steps do not matter.
            "0 I 1\n10 M 1 0 1000\n500 I 0\n500 S 1 0\n510 L 3\n520 F 0\n1500 S 1 0\n1600 I 1\n77777 S 4 0\n",
        ];
        for text in sequences {
            for gap in [0, 16, 16_000_000] {
                let (rebased, mirrored) = both(text, gap);
                assert_eq!(mirrored, rebased, "gap {gap}: {text}");
            }
        }
    }

    #[test]
    fn the_tap_s_run_clock_agrees_with_rebase_idle_on_many_marker_sequences() {
        // A fixed pseudo-random walk over marker sequences: the same seed gives the same lines on every host.
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move |bound: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % bound
        };
        for _ in 0..200 {
            let mut text = String::from("0 I 1\n");
            let (mut tick, mut idle) = (0_u64, true);
            for _ in 0..40 {
                tick += 1 + next(5000);
                match next(4) {
                    0 if !idle => {
                        idle = true;
                        let _ = writeln!(text, "{tick} I 1");
                    }
                    1 if idle => {
                        let _ = writeln!(text, "{tick} I 0");
                        idle = next(3) == 0;
                        if !idle {
                            let _ = writeln!(text, "{tick} S 1 0");
                        }
                    }
                    _ if !idle => {
                        let _ = writeln!(text, "{tick} S 1 0");
                    }
                    _ => {}
                }
            }
            for gap in [0, 1_000, 16_000_000] {
                let (rebased, mirrored) = both(&text, gap);
                assert_eq!(mirrored, rebased, "gap {gap}: {text}");
            }
        }
    }
}
