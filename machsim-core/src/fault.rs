//! The fault script of a scenario: the checked `[[fault]]` tables, which of them fires at which line, and what each did
//! (spec kthx part B, ADR kjrm). Pure: the broker feeds it line numbers and replies.

use serde::Serialize;
use serde_json::{Value, json};

use crate::{ClockRate, Mm, Ns};

/// The highest line number a `line` trigger may name.
pub const LINE_MAX: u64 = 1_000_000;
/// The highest byte index a `garble` may name (a reply line is a few bytes long).
pub const GARBLE_BYTE_MAX: u64 = 255;
/// The longest `id`.
pub const ID_MAX: usize = 32;
/// The latest simulated time a `time` trigger may name, in seconds (spec kthx part D).
pub const TIME_MAX_S: f64 = 1_000_000.0;
/// The longest `delay`, in seconds.
pub const DELAY_MAX_S: f64 = 600.0;
/// How many faults may stop the simulated clock in one run: the tap's table of fault points holds this many.
pub const POINTS_MAX: usize = 256;

/// Ticks of the firmware's own clock in `seconds`, rounded to the nearest tick.
#[must_use]
pub fn ticks_of(seconds: f64) -> u64 {
    // A checked, non-negative number of seconds below `TIME_MAX_S` times 16 million stays far inside the u64 range.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let ticks = (seconds * f64::from(ClockRate::GRBLHAL_SIM.hz())).round() as u64;
    ticks
}

/// Seconds of the firmware's clock in `ticks`.
#[must_use]
pub fn seconds_of(ticks: u64) -> f64 {
    // Below 2^53 ticks (a month of simulated time) the conversion is exact.
    #[allow(clippy::cast_precision_loss)]
    let ticks = ticks as f64;
    ticks / f64::from(ClockRate::GRBLHAL_SIM.hz())
}

/// The longest `duration` of an `input` fault, in seconds (spec anjs part B).
pub const DURATION_MAX_S: f64 = 600.0;

/// A control input of the firmware that a scenario presses (spec anjs part B, ADR f8dh).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pin {
    /// The safety door (`D` in `Pn:`).
    Door,
    /// The emergency stop (`E`).
    Estop,
    /// The reset input (`R`).
    Reset,
    /// The feed hold input (`H`).
    Hold,
    /// The cycle start input (`S`).
    Start,
}

impl Pin {
    /// The words a scenario may use, and the order messages list them in.
    pub const NAMES: [&'static str; 5] = ["door", "estop", "reset", "hold", "start"];

    /// The pins in the order of [`Pin::NAMES`].
    pub const ALL: [Pin; 5] = [Pin::Door, Pin::Estop, Pin::Reset, Pin::Hold, Pin::Start];

    /// The word of the pin, as the scenario and the tap's `input` command write it.
    #[must_use]
    pub fn name(self) -> &'static str {
        Pin::NAMES[Pin::ALL.iter().position(|pin| *pin == self).unwrap_or(0)]
    }

    /// The pin of a word.
    #[must_use]
    pub fn parse(name: &str) -> Option<Pin> {
        Pin::ALL.into_iter().find(|pin| pin.name() == name)
    }

    /// The letter grblHAL prints for the input in `Pn:`.
    #[must_use]
    pub fn letter(self) -> char {
        match self {
            Pin::Door => 'D',
            Pin::Estop => 'E',
            Pin::Reset => 'R',
            Pin::Hold => 'H',
            Pin::Start => 'S',
        }
    }

    /// Whether the firmware handles the input at once, in the tick it changes (a reset and an e-stop stop the machine).
    #[must_use]
    pub fn is_critical(self) -> bool {
        matches!(self, Pin::Reset | Pin::Estop)
    }

    /// The bit of the pin in a [`PinMask`]: the order of grblHAL's control signals, which is the order of `Pn:` (R H S D E).
    #[must_use]
    pub fn bit(self) -> u8 {
        match self {
            Pin::Reset => 0,
            Pin::Hold => 1,
            Pin::Start => 2,
            Pin::Door => 3,
            Pin::Estop => 4,
        }
    }
}

/// A set of control inputs, one bit per pin in the order `Pn:` prints them (R H S D E).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PinMask(pub u8);

impl PinMask {
    /// The mask of the pins whose letters are `letters` (R H S D E, in that order), or none when something else is there.
    #[must_use]
    pub fn from_letters(letters: &str) -> Option<PinMask> {
        let order = "RHSDE";
        let mut mask = 0_u8;
        let mut last = None;
        for letter in letters.chars() {
            let bit = u8::try_from(order.find(letter)?).ok()?;
            if last.is_some_and(|last| last >= bit) {
                return None;
            }
            last = Some(bit);
            mask |= 1 << bit;
        }
        Some(PinMask(mask))
    }

    /// The pins in the set, in the order of [`Pin::ALL`].
    pub fn pins(self) -> impl Iterator<Item = Pin> {
        Pin::ALL
            .into_iter()
            .filter(move |pin| self.0 >> pin.bit() & 1 == 1)
    }
}

/// What a fault does to the reply of its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Garble {
    /// One bit of one byte of the reply line (its line end included) is turned over.
    Flip {
        /// 0-based index into the reply line.
        byte: usize,
        /// 0 to 7.
        bit: u8,
    },
    /// Only the first `byte` bytes of the reply line (its line end included) reach the sender.
    Truncate {
        /// How many bytes stay.
        byte: usize,
    },
}

impl Garble {
    /// The reply line (with its line end) as the sender receives it, and the change for the dump's `detail`.
    #[must_use]
    pub fn apply(self, reply: &[u8]) -> (Vec<u8>, Value) {
        let shown = |bytes: &[u8]| {
            String::from_utf8_lossy(bytes)
                .trim_end()
                .escape_debug()
                .to_string()
        };
        match self {
            Garble::Flip { byte, bit } => {
                let mut out = reply.to_vec();
                if let Some(target) = out.get_mut(byte) {
                    *target ^= 1 << bit;
                }
                let detail = json!({
                    "mode": "flip",
                    "before": shown(reply),
                    "after": shown(&out),
                });
                (out, detail)
            }
            Garble::Truncate { byte } => {
                let kept = reply.get(..byte).unwrap_or(reply);
                let detail = json!({
                    "mode": "truncate",
                    "before": shown(reply),
                    "after": shown(kept),
                });
                (kept.to_vec(), detail)
            }
        }
    }
}

/// What a fault does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultKind {
    /// The line is not forwarded; the sender gets `error:<code>`.
    Error {
        /// 0 to 255.
        code: u8,
    },
    /// The first `bytes` bytes of the line reach the firmware, then the sender's connection is closed.
    Drop {
        /// How many bytes of the line are forwarded.
        bytes: usize,
    },
    /// The reply to the line is changed on its way to the sender.
    Garble(Garble),
    /// The line and every later one are neither forwarded nor answered until the sender sends 0x18.
    Stuck,
    /// The broker sends a soft reset to the firmware before the line.
    Reset,
    /// The reply to the line, and every byte behind it, reaches the sender `ticks` of the firmware's own clock late
    /// (spec kthx part D).
    Delay {
        /// The delay in ticks of the 16 MHz clock (above 0).
        ticks: u64,
    },
    /// A control input of the firmware is set (spec anjs part B); with a `duration` it goes back after that long on the
    /// firmware's own clock, the clock of a `delay`.
    Input {
        /// Which input.
        pin: Pin,
        /// Active (`level = "on"`) or not.
        on: bool,
        /// The time the input keeps the level, in ticks of the 16 MHz clock (above 0), or none.
        duration: Option<u64>,
    },
}

/// Whether the firmware ever sees the fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    /// Only the wire changes; the firmware's state is never touched.
    Injected,
    /// The harness presses something and the firmware reacts as on a machine.
    Firmware,
}

impl FaultKind {
    /// The word of `kind`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            FaultKind::Error { .. } => "error",
            FaultKind::Drop { .. } => "drop",
            FaultKind::Garble(_) => "garble",
            FaultKind::Stuck => "stuck",
            FaultKind::Reset => "reset",
            FaultKind::Delay { .. } => "delay",
            FaultKind::Input { .. } => "input",
        }
    }

    /// The kinds a scenario may name, in the order messages list them.
    pub const NAMES: [&'static str; 7] = [
        "error", "drop", "garble", "stuck", "delay", "reset", "input",
    ];

    /// Whether the firmware sees it.
    #[must_use]
    pub fn effect(self) -> Effect {
        match self {
            FaultKind::Reset | FaultKind::Input { .. } => Effect::Firmware,
            _ => Effect::Injected,
        }
    }
}

/// A box in machine mm, each axis optional (an omitted axis is unbounded), bounds inclusive (spec kthx part D).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Region {
    /// The range of X, Y and Z, `(lo, hi)`.
    pub axes: [Option<(Mm, Mm)>; 3],
}

/// What makes a fault fire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trigger {
    /// The Nth line the sender starts since the run's start or the last reset (1 to [`LINE_MAX`]).
    Line(u64),
    /// The first step at or after this many ticks of the run clock, the time base of the rebased event stream (part D).
    Time(u64),
    /// The first step at which the machine's position lies inside the box (part D).
    Position(Region),
}

impl Trigger {
    /// Whether the tap's fault point fires it: the simulated clock stops at the moment (part D).
    #[must_use]
    pub fn is_point(self) -> bool {
        !matches!(self, Trigger::Line(_))
    }

    /// The trigger as the dump's `trigger` writes it, as the scenario file wrote it.
    #[must_use]
    pub fn json(self) -> Value {
        match self {
            Trigger::Line(line) => json!({ "line": line }),
            Trigger::Time(ticks) => json!({ "time": seconds_of(ticks) }),
            Trigger::Position(region) => {
                let mut axes = serde_json::Map::new();
                for (letter, range) in ["x", "y", "z"].into_iter().zip(region.axes) {
                    if let Some((lo, hi)) = range {
                        axes.insert(letter.to_owned(), json!([lo.0, hi.0]));
                    }
                }
                json!({ "position": axes })
            }
        }
    }
}

/// One checked `[[fault]]` table.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    /// `[a-z0-9-]{1,32}`, unique in the file; `fault-<index>` when the file gives none.
    pub id: String,
    /// What it does.
    pub kind: FaultKind,
    /// When.
    pub trigger: Trigger,
}

impl Fault {
    /// Whether the tap takes part in it: a trigger on the simulated clock, a delay (spec kthx part D) or an input (spec anjs
    /// part B). Such a run has the command pipe and the `machsim-inputs 3` or `4` file.
    #[must_use]
    pub fn needs_tap(&self) -> bool {
        self.trigger.is_point()
            || matches!(self.kind, FaultKind::Delay { .. } | FaultKind::Input { .. })
    }

    /// Whether the run needs the inputs file with the header of spec anjs part B (`machsim-inputs 4`): the tap presses inputs.
    #[must_use]
    pub fn presses_input(&self) -> bool {
        matches!(self.kind, FaultKind::Input { .. })
    }
}

/// Whether `id` is a fault id.
#[must_use]
pub fn valid_id(id: &str) -> bool {
    (1..=ID_MAX).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The scenario text of `faults`: one `[[fault]]` table each, with every key written, so that printing a printed file
/// gives the same text.
#[must_use]
pub fn faults_toml(faults: &[Fault]) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for fault in faults {
        let _ = writeln!(out, "\n[[fault]]\nid = \"{}\"", fault.id);
        let _ = writeln!(out, "kind = \"{}\"", fault.kind.name());
        match fault.trigger {
            Trigger::Line(line) => {
                let _ = writeln!(out, "line = {line}");
            }
            Trigger::Time(ticks) => {
                let _ = writeln!(out, "time = {}", float(seconds_of(ticks)));
            }
            Trigger::Position(region) => {
                let parts: Vec<String> = ["x", "y", "z"]
                    .into_iter()
                    .zip(region.axes)
                    .filter_map(|(letter, range)| {
                        let (lo, hi) = range?;
                        Some(format!("{letter} = [{}, {}]", float(lo.0), float(hi.0)))
                    })
                    .collect();
                let _ = writeln!(out, "position = {{ {} }}", parts.join(", "));
            }
        }
        match fault.kind {
            FaultKind::Error { code } => {
                let _ = writeln!(out, "code = {code}");
            }
            FaultKind::Drop { bytes } => {
                let _ = writeln!(out, "bytes = {bytes}");
            }
            FaultKind::Garble(Garble::Flip { byte, bit }) => {
                let _ = writeln!(out, "mode = \"flip\"\nbyte = {byte}\nbit = {bit}");
            }
            FaultKind::Garble(Garble::Truncate { byte }) => {
                let _ = writeln!(out, "mode = \"truncate\"\nbyte = {byte}");
            }
            FaultKind::Delay { ticks } => {
                let _ = writeln!(out, "delay = {}", float(seconds_of(ticks)));
            }
            FaultKind::Input { pin, on, duration } => {
                let _ = writeln!(
                    out,
                    "pin = \"{}\"\nlevel = \"{}\"",
                    pin.name(),
                    if on { "on" } else { "off" }
                );
                if let Some(ticks) = duration {
                    let _ = writeln!(out, "duration = {}", float(seconds_of(ticks)));
                }
            }
            FaultKind::Stuck | FaultKind::Reset => {}
        }
    }
    out
}

/// A number as TOML reads it back to the same value: a whole one keeps a `.0`.
fn float(value: f64) -> String {
    let text = format!("{value}");
    if text.contains('.') {
        text
    } else {
        format!("{text}.0")
    }
}

/// A fault that fired.
#[derive(Clone, Debug, PartialEq)]
struct Fired {
    line: u64,
    detail: Value,
}

/// One entry of the dump's `faults`, in file order.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FaultReport {
    id: String,
    kind: &'static str,
    effect: Effect,
    trigger: Value,
    fired: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<u64>,
    /// The run time of the fault's `F` event (fault points only, part D).
    #[serde(skip_serializing_if = "Option::is_none")]
    time_ns: Option<u64>,
    /// The machine's position at that event, mm rounded to 0.001 (part D).
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<Value>,
}

impl FaultReport {
    /// The report with the moment the fault point was reached (the rebased time of its first `F` event) and the machine's
    /// position then.
    #[must_use]
    pub fn reached(mut self, at: Ns, position: [f64; 3]) -> FaultReport {
        self.time_ns = Some(at.0);
        self.position = Some(json!({ "x": position[0], "y": position[1], "z": position[2] }));
        self
    }

    /// Whether it fired.
    #[must_use]
    pub fn fired(&self) -> bool {
        self.fired
    }
}

/// The fault script of a run: each fault fires at most once, until the schedule is made again (a reset).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Schedule {
    entries: Vec<(Fault, Option<Fired>)>,
}

impl Schedule {
    /// A schedule in which nothing has fired.
    #[must_use]
    pub fn new(faults: Vec<Fault>) -> Schedule {
        Schedule {
            entries: faults.into_iter().map(|fault| (fault, None)).collect(),
        }
    }

    /// The fault that waits for line `line`: its index and kind. A fault that fired is not due again.
    #[must_use]
    pub fn due_at_line(&self, line: u64) -> Option<(usize, FaultKind)> {
        self.entries
            .iter()
            .enumerate()
            .find(|(_, (fault, fired))| fired.is_none() && fault.trigger == Trigger::Line(line))
            .map(|(index, (fault, _))| (index, fault.kind))
    }

    /// Fault `index` of the file and whether it has fired.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<(&Fault, bool)> {
        self.entries
            .get(index)
            .map(|(fault, fired)| (fault, fired.is_some()))
    }

    /// The faults in file order.
    pub fn faults(&self) -> impl Iterator<Item = &Fault> {
        self.entries.iter().map(|(fault, _)| fault)
    }

    /// Marks fault `index` as fired at line `line`.
    pub fn fire(&mut self, index: usize, line: u64, detail: Value) {
        if let Some((_, fired)) = self.entries.get_mut(index) {
            *fired = Some(Fired { line, detail });
        }
    }

    /// Replaces the detail of a fault that fired (a `stuck` counts the lines it swallows).
    pub fn set_detail(&mut self, index: usize, detail: Value) {
        if let Some((_, Some(fired))) = self.entries.get_mut(index) {
            fired.detail = detail;
        }
    }

    /// The entries of the dump's `faults`.
    #[must_use]
    pub fn report(&self) -> Vec<FaultReport> {
        self.entries
            .iter()
            .map(|(fault, fired)| FaultReport {
                id: fault.id.clone(),
                kind: fault.kind.name(),
                effect: fault.kind.effect(),
                trigger: fault.trigger.json(),
                fired: fired.is_some(),
                line: fired.as_ref().map(|fired| fired.line),
                time_ns: None,
                position: None,
                detail: fired.as_ref().map(|fired| fired.detail.clone()),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fault(id: &str, kind: FaultKind, line: u64) -> Fault {
        Fault {
            id: id.to_owned(),
            kind,
            trigger: Trigger::Line(line),
        }
    }

    #[test]
    fn flipping_bit_0_of_byte_0_turns_ok_into_nk() {
        let (out, detail) = Garble::Flip { byte: 0, bit: 0 }.apply(b"ok\r\n");
        assert_eq!(out, b"nk\r\n");
        assert_eq!(detail["before"], "ok");
        assert_eq!(detail["after"], "nk");
    }

    #[test]
    fn truncating_to_one_byte_keeps_the_o_and_no_line_end() {
        let (out, _) = Garble::Truncate { byte: 1 }.apply(b"ok\r\n");
        assert_eq!(out, b"o");
    }

    #[test]
    fn a_byte_beyond_the_reply_changes_nothing() {
        let (flipped, _) = Garble::Flip { byte: 40, bit: 3 }.apply(b"ok\r\n");
        assert_eq!(flipped, b"ok\r\n");
        let (kept, _) = Garble::Truncate { byte: 40 }.apply(b"ok\r\n");
        assert_eq!(kept, b"ok\r\n");
    }

    #[test]
    fn a_fault_is_due_at_its_line_once() {
        let mut schedule = Schedule::new(vec![
            fault("a", FaultKind::Stuck, 4),
            fault("b", FaultKind::Error { code: 3 }, 3),
        ]);
        assert_eq!(schedule.due_at_line(2), None);
        assert_eq!(
            schedule.due_at_line(3),
            Some((1, FaultKind::Error { code: 3 }))
        );
        schedule.fire(1, 3, json!({}));
        assert_eq!(schedule.due_at_line(3), None, "a fault fires at most once");
        assert_eq!(schedule.due_at_line(4), Some((0, FaultKind::Stuck)));
    }

    #[test]
    fn the_report_follows_file_order_and_names_effect_and_line() {
        let mut schedule = Schedule::new(vec![
            fault("late", FaultKind::Reset, 50),
            fault("early", FaultKind::Error { code: 3 }, 3),
        ]);
        schedule.fire(1, 3, json!({ "replied": "error:3" }));
        let report = serde_json::to_value(schedule.report()).unwrap();
        assert_eq!(
            report,
            json!([
                {"id": "late", "kind": "reset", "effect": "firmware", "trigger": {"line": 50}, "fired": false},
                {"id": "early", "kind": "error", "effect": "injected", "trigger": {"line": 3}, "fired": true,
                 "line": 3, "detail": {"replied": "error:3"}},
            ])
        );
    }

    #[test]
    fn ids_are_lowercase_digits_and_dashes_up_to_32() {
        assert!(valid_id("a-1"));
        assert!(valid_id(&"a".repeat(32)));
        assert!(!valid_id(""));
        assert!(!valid_id(&"a".repeat(33)));
        assert!(!valid_id("A"));
        assert!(!valid_id("a_b"));
    }

    #[test]
    fn the_scenario_text_names_every_key_of_the_kind() {
        let text = faults_toml(&[
            fault("e", FaultKind::Error { code: 3 }, 3),
            fault("g", FaultKind::Garble(Garble::Truncate { byte: 1 }), 2),
        ]);
        assert_eq!(
            text,
            "\n[[fault]]\nid = \"e\"\nkind = \"error\"\nline = 3\ncode = 3\n\n[[fault]]\nid = \"g\"\nkind = \"garble\"\nline = 2\nmode = \"truncate\"\nbyte = 1\n"
        );
    }
}
