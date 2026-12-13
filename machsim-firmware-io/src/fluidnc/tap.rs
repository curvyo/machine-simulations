//! Turns the tap file of the FluidNC build (`firmware-patches/fluidnc-tap-*.patch`) into the event file.

use std::fmt::Write as _;

/// The tap's clock, ticks per second (the sum of FluidNC's step-timer periods, microseconds).
const TAP_HZ: u64 = 1_000_000;
/// The event file's clock, ticks per second (`ClockRate::GRBLHAL_SIM`, which every reader of event files uses).
const EVENT_HZ: u64 = 16_000_000;
/// Event ticks per tap tick; both rates are whole, so the conversion is exact.
const SCALE: u64 = EVENT_HZ / TAP_HZ;

/// The pins of `firmware-configs/fluidnc/machsim-3axis/config.yaml`: the spindle PWM output, its enable, flood and mist.
const SPINDLE_PWM: u32 = 6;
const SPINDLE_ENABLE: u32 = 7;
const FLOOD: u32 = 8;
const MIST: u32 = 9;
/// The PWM period of that config (`PwmPin::period`, 5 kHz in microseconds) and the rpm that duty 100 % stands for
/// (`speed_map: 0=0% 24000=100%`).
const PWM_PERIOD: u64 = 200;
const MAX_RPM: u64 = 24_000;

/// A line of the tap file that [`TapConverter`] could not read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("tap file line {line}: {reason}")]
pub struct TapError {
    /// 1-based line number.
    pub line: usize,
    /// What is wrong.
    pub reason: &'static str,
}

/// Converts the tap file line by line, so that a run does not have to hold its text in memory.
///
/// The tap's lines are `<tick> S <step_bits> <dir_bits>`, `<tick> I <0|1>` (step timer started, stopped),
/// `<tick> G <pin> <level>` and `<tick> P <pin> <duty>` (pin writes), `<tick> D <ms>` (a dwell starts) and
/// `<tick> T <tool>`. The event file gets the same step lines on its 16 MHz clock, spindle (`M`), coolant (`C`) and tool
/// (`T`) lines where the pins or the tool changed, and the idle marker `0 I 1` at its start, as the grblHAL tap writes it.
///
/// The tap's clock stands still whenever the step timer is stopped, so the time a sender takes is not in it, and a
/// stream does not depend on it, as long as the sender follows up within the engine's settle time (40 ms of wall time,
/// `firmware-patches/fluidnc-tap-engine.patch`) while a move is pending; a sender that stalls longer lets the machine
/// decelerate to a stop, as a real one would, and the stream shows it. A dwell (`G4`, spindle delays) takes no ticks either, so its `D` line moves every later
/// event by its length: the dwell stays firmware time. The tap's `I` pairs bracket one drained segment buffer (FluidNC
/// starts a cycle after every program line), not an idle period, so they make no idle groups: only the first `I 0`
/// counts, as tick 0.
pub struct TapConverter {
    line: usize,
    /// The tap tick of the first `I 0`, tick 0 of the event file.
    origin: Option<u64>,
    /// Tap ticks that dwells have added so far.
    dwelled: u64,
    last_tick: u64,
    enabled: bool,
    duty: u64,
    flood: bool,
    mist: bool,
    /// The last `M` line's state: on, rpm.
    spindle: (bool, u64),
}

impl TapConverter {
    /// A converter at the start of a run (everything off); `out` gets the start marker.
    #[must_use]
    pub fn new(out: &mut String) -> TapConverter {
        out.push_str("0 I 1\n");
        TapConverter {
            line: 0,
            origin: None,
            dwelled: 0,
            last_tick: 0,
            enabled: false,
            duty: 0,
            flood: false,
            mist: false,
            spindle: (false, 0),
        }
    }

    /// Appends the events of one tap line (none for a blank line or a pin that is not one of the machine's) to `out`.
    ///
    /// # Errors
    /// A line without a numeric tick, a known tag with a missing or bad field, or an unknown tag.
    pub fn push_line(&mut self, line: &str, out: &mut String) -> Result<(), TapError> {
        self.line += 1;
        let number_of_line = self.line;
        let error = |reason| TapError {
            line: number_of_line,
            reason,
        };
        let line = line.trim();
        if line.is_empty() {
            return Ok(());
        }
        let mut fields = line.split_whitespace();
        let tap_tick: u64 = number(fields.next(), error("tick is not a number"))?;
        let tag = fields.next().ok_or(error("missing tag"))?;
        let mut arg = |reason| number(fields.next(), error(reason));
        let first = arg("first field is missing or not a number")?;
        let second = arg("second field is missing or not a number")?;
        let tick = self.tick_of(tap_tick);
        match tag {
            "S" => {
                if first == 0 || first > 7 || second > 7 {
                    return Err(error("step or direction bits out of range"));
                }
                let _ = writeln!(out, "{tick} S {first} {second}");
            }
            "I" => {
                if first > 1 {
                    return Err(error("idle marker is not 0 or 1"));
                }
                if first == 0 && self.origin.is_none() {
                    self.origin = Some(tap_tick);
                }
            }
            "G" => self.pin_level(tick, first, second != 0, out),
            "P" if first == u64::from(SPINDLE_PWM) => {
                if second > PWM_PERIOD {
                    return Err(error("PWM duty is above the PWM period"));
                }
                self.duty = second;
                self.spindle_line(tick, out);
            }
            "P" => {}
            "D" => {
                self.dwelled = first
                    .checked_mul(TAP_HZ / 1000)
                    .and_then(|ticks| self.dwelled.checked_add(ticks))
                    .ok_or(error("dwell is too long"))?;
            }
            "T" => {
                let _ = writeln!(out, "{tick} T {first}");
            }
            _ => return Err(error("unknown tag")),
        }
        Ok(())
    }

    /// The event tick of a tap line: from the first `I 0` on, plus the dwells before it, on the event clock. Never
    /// smaller than the one before (the tap's clock only moves forward, and a dwell's shift only grows).
    fn tick_of(&mut self, tap_tick: u64) -> u64 {
        let since = tap_tick.saturating_sub(self.origin.unwrap_or(tap_tick));
        let tick = since
            .saturating_add(self.dwelled)
            .saturating_mul(SCALE)
            .max(self.last_tick);
        self.last_tick = tick;
        tick
    }

    fn pin_level(&mut self, tick: u64, pin: u64, level: bool, out: &mut String) {
        match u32::try_from(pin) {
            Ok(SPINDLE_ENABLE) => {
                self.enabled = level;
                self.spindle_line(tick, out);
            }
            Ok(FLOOD | MIST) => {
                let (flood, mist) = if pin == u64::from(FLOOD) {
                    (level, self.mist)
                } else {
                    (self.flood, level)
                };
                if (flood, mist) != (self.flood, self.mist) {
                    (self.flood, self.mist) = (flood, mist);
                    let _ = writeln!(out, "{tick} C {} {}", u8::from(flood), u8::from(mist));
                }
            }
            _ => {}
        }
    }

    /// An `M` line when the spindle's state (on, rpm) is not the one written last. The rpm is the duty's share of the
    /// PWM period times the rpm of 100 %, rounded, and 0 while the spindle is off.
    fn spindle_line(&mut self, tick: u64, out: &mut String) {
        let rpm = if self.enabled {
            (self.duty * MAX_RPM + PWM_PERIOD / 2) / PWM_PERIOD
        } else {
            0
        };
        if (self.enabled, rpm) != self.spindle {
            self.spindle = (self.enabled, rpm);
            let _ = writeln!(out, "{tick} M {} 0 {rpm}", u8::from(self.enabled));
        }
    }
}

fn number(text: Option<&str>, error: TapError) -> Result<u64, TapError> {
    text.and_then(|text| text.parse().ok()).ok_or(error)
}

/// Converts the whole tap file text to the event file text (the start marker `0 I 1` included).
///
/// # Errors
/// The first line [`TapConverter::push_line`] cannot read.
pub fn fluidnc_tap_to_events(text: &str) -> Result<String, TapError> {
    let mut out = String::new();
    let mut converter = TapConverter::new(&mut out);
    for line in text.lines() {
        converter.push_line(line, &mut out)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn convert(tap: &str) -> String {
        fluidnc_tap_to_events(tap).unwrap()
    }

    #[test]
    fn steps_move_to_the_16_mhz_clock_and_the_file_starts_idle() {
        assert_eq!(
            convert("0 I 0 0\n1000 S 1 0\n2000 S 3 2\n2000 I 1 0\n"),
            "0 I 1\n16000 S 1 0\n32000 S 3 2\n"
        );
    }

    #[test]
    fn the_first_start_of_the_timer_is_tick_zero() {
        assert_eq!(
            convert("500 G 7 0\n700 I 0 0\n1700 S 1 0\n"),
            "0 I 1\n16000 S 1 0\n"
        );
    }

    #[test]
    fn spindle_coolant_and_tool_lines_come_from_the_pins_and_the_tool_hook() {
        let tap = "0 G 7 0\n0 I 0 0\n10 T 1 0\n10 P 6 99\n10 G 7 1\n10 G 8 1\n20 P 6 50\n30 G 8 0\n30 G 9 1\n40 G 7 0\n40 P 6 0\n";
        assert_eq!(
            convert(tap),
            "0 I 1\n160 T 1\n160 M 1 0 11880\n160 C 1 0\n320 M 1 0 6000\n480 C 0 0\n480 C 0 1\n640 M 0 0 0\n"
        );
    }

    #[test]
    fn a_dwell_moves_everything_after_it_by_its_length() {
        let tap = "0 I 0 0\n100 S 1 0\n100 I 1 0\n100 D 2000 0\n100 G 8 1\n100 I 0 0\n150 S 1 0\n";
        // 100 ticks of steps, 2 s of dwell, 50 more ticks.
        assert_eq!(
            convert(tap),
            format!(
                "0 I 1\n1600 S 1 0\n{} C 1 0\n{} S 1 0\n",
                (100 + 2_000_000) * 16,
                (150 + 2_000_000) * 16
            )
        );
    }

    #[test]
    fn marker_pairs_between_lines_make_no_gap() {
        let tap = "0 I 0 0\n100 S 1 0\n100 I 1 0\n100 I 0 0\n200 S 1 0\n200 I 1 0\n";
        assert_eq!(convert(tap), "0 I 1\n1600 S 1 0\n3200 S 1 0\n");
    }

    #[test]
    fn bad_lines_name_their_number() {
        for (tap, line) in [
            ("x S 1 0\n", 1),
            ("0 I 0 0\n5 Q 1 0\n", 2),
            ("0 S 0 0\n", 1),
            ("1 I 2 0\n", 1),
            ("1 S 1\n", 1),
        ] {
            assert_eq!(
                fluidnc_tap_to_events(tap).unwrap_err().line,
                line,
                "{tap:?}"
            );
        }
    }

    #[test]
    fn numbers_that_would_overflow_are_errors_not_panics() {
        for (tap, line) in [
            ("0 D 18446744073709551615 0\n", 1),
            ("0 D 18446744073709551 0\n0 D 18446744073709551 0\n", 2),
            ("0 G 7 1\n0 P 6 18446744073709551615\n", 2),
            ("0 P 6 201\n", 1),
        ] {
            assert_eq!(
                fluidnc_tap_to_events(tap).unwrap_err().line,
                line,
                "{tap:?}"
            );
        }
        // A dwell that fits, followed by a later tick: the sum saturates instead of overflowing.
        assert!(fluidnc_tap_to_events("0 I 0 0\n0 D 18446744073709551 0\n9999999 S 1 0\n").is_ok());
    }

    #[test]
    fn blank_lines_count_but_make_nothing() {
        assert_eq!(convert("\n\n0 I 0 0\n\n"), "0 I 1\n");
        assert_eq!(fluidnc_tap_to_events("\n0 S 0 0\n").unwrap_err().line, 2);
    }
}
