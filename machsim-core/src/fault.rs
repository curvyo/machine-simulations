//! The fault script of a scenario: the checked `[[fault]]` tables, which of them fires at which line, and what each did
//! (spec kthx part B, ADR kjrm). Pure: the broker feeds it line numbers and replies.

use serde::Serialize;
use serde_json::{Value, json};

/// The highest line number a `line` trigger may name.
pub const LINE_MAX: u64 = 1_000_000;
/// The highest byte index a `garble` may name (a reply line is a few bytes long).
pub const GARBLE_BYTE_MAX: u64 = 255;
/// The longest `id`.
pub const ID_MAX: usize = 32;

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
        }
    }

    /// The kinds a scenario may name, in the order messages list them.
    pub const NAMES: [&'static str; 5] = ["error", "drop", "garble", "stuck", "reset"];

    /// Whether the firmware sees it.
    #[must_use]
    pub fn effect(self) -> Effect {
        match self {
            FaultKind::Reset => Effect::Firmware,
            _ => Effect::Injected,
        }
    }
}

/// What makes a fault fire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// The Nth line the sender starts since the run's start or the last reset (1 to [`LINE_MAX`]).
    Line(u64),
}

/// One checked `[[fault]]` table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// `[a-z0-9-]{1,32}`, unique in the file; `fault-<index>` when the file gives none.
    pub id: String,
    /// What it does.
    pub kind: FaultKind,
    /// When.
    pub trigger: Trigger,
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
        let Trigger::Line(line) = fault.trigger;
        let _ = writeln!(out, "line = {line}");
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
            FaultKind::Stuck | FaultKind::Reset => {}
        }
    }
    out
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
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<Value>,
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
            .map(|(fault, fired)| {
                let Trigger::Line(line) = fault.trigger;
                FaultReport {
                    id: fault.id.clone(),
                    kind: fault.kind.name(),
                    effect: fault.kind.effect(),
                    trigger: json!({ "line": line }),
                    fired: fired.is_some(),
                    line: fired.as_ref().map(|fired| fired.line),
                    detail: fired.as_ref().map(|fired| fired.detail.clone()),
                }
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
