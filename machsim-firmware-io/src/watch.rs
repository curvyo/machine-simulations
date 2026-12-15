//! What the sender source follows: the sender's lines, the firmware's state word, and the holds that come out of both.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::activity::{Connected, Item};
use crate::broker::Shared;
use crate::hold::{HoldInfo, HoldKind};
use crate::query::Prober;

/// How long the broker waits for a status report of the sender's own before it asks for one itself.
const SILENCE: Duration = Duration::from_millis(500);
/// How long the broker's own status request may take.
const ASK_WAIT: Duration = Duration::from_secs(1);

/// What `M0` or `M1` and `!` last said about why the firmware may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    Pause(u32),
    Feed,
}

/// A hold begins or ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldChange {
    /// The firmware holds.
    Started(HoldInfo),
    /// The firmware left the hold.
    Ended,
}

/// Finds the holds of an outside sender from its lines and the firmware's state word: a pure state machine.
#[derive(Debug, Default)]
pub struct HoldDetector {
    /// The tool the last `T` word selected.
    selected: Option<u32>,
    /// The last `M6`: its line and the tool it changes to.
    change: Option<(u32, Option<u32>)>,
    cause: Option<Cause>,
    held: bool,
}

impl HoldDetector {
    /// A sender line `text` with the number `n`, or a realtime entry (`~`, `!`, `0x18`).
    pub fn line(&mut self, n: u32, text: &str) {
        match text {
            "!" => self.cause = Some(Cause::Feed),
            "0x18" => self.cause = None,
            "~" => {}
            _ => self.words(n, text),
        }
    }

    fn words(&mut self, n: u32, text: &str) {
        let mut tool_in_line = None;
        let (mut changes, mut pauses) = (false, false);
        for (letter, number) in words_of(text) {
            match letter {
                'T' => tool_in_line = Some(number),
                'M' if number == 6 => changes = true,
                'M' if number == 0 || number == 1 => pauses = true,
                _ => {}
            }
        }
        if tool_in_line.is_some() {
            self.selected = tool_in_line;
        }
        if changes {
            self.change = Some((n, self.selected));
        }
        if pauses {
            self.cause = Some(Cause::Pause(n));
        }
    }

    /// The firmware's state word (`Idle`, `Tool`, `Hold:0`, ...); the change of hold it makes, if any.
    pub fn state(&mut self, word: &str) -> Option<HoldChange> {
        let kind = if word == "Tool" {
            Some(HoldKind::ToolChange)
        } else if word.starts_with("Hold") {
            Some(match self.cause {
                Some(Cause::Pause(_)) => HoldKind::ProgramPause,
                _ => HoldKind::FeedHold,
            })
        } else {
            None
        };
        match (kind, self.held) {
            (Some(kind), false) => {
                self.held = true;
                let (line, tool) = match (kind, self.cause, self.change) {
                    (HoldKind::ToolChange, _, Some((line, tool))) => (line, tool),
                    (HoldKind::ProgramPause, Some(Cause::Pause(line)), _) => (line, None),
                    _ => (0, None),
                };
                Some(HoldChange::Started(HoldInfo { kind, line, tool }))
            }
            (None, true) => {
                self.held = false;
                self.cause = None;
                Some(HoldChange::Ended)
            }
            _ => None,
        }
    }
}

/// The letter-and-number words of a G-code line, comments left out (`T2M6` is `T2` and `M6`).
fn words_of(text: &str) -> Vec<(char, u32)> {
    let mut clean = String::new();
    let (mut depth, mut skip) = (0_u32, false);
    for c in text.chars() {
        match c {
            ';' if depth == 0 => skip = true,
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 && !skip => clean.push(c.to_ascii_uppercase()),
            _ => {}
        }
    }
    let chars: Vec<char> = clean.chars().filter(|c| !c.is_whitespace()).collect();
    let mut words = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let letter = chars[i];
        i += 1;
        if !letter.is_ascii_alphabetic() {
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || matches!(chars[i], '.' | '-' | '+'))
        {
            i += 1;
        }
        let digits: String = chars[start..i].iter().collect();
        if let Ok(value) = digits.parse::<f64>()
            && value >= 0.0
            && value.fract() == 0.0
            && value < f64::from(u32::MAX)
        {
            // invariant: a whole, non-negative number below u32::MAX.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            words.push((letter, value as u32));
        }
    }
    words
}

/// Something the sender did, or a hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A sender connected (the one shown now).
    Connected(Connected),
    /// Nobody is connected.
    Left,
    /// A line or realtime byte.
    Line {
        /// Its number.
        n: u32,
        /// Its text.
        text: String,
    },
    /// The firmware answered line `n` with something other than `ok`.
    Answer {
        /// The line.
        n: u32,
        /// The answer.
        answer: String,
    },
    /// The firmware holds, and why.
    HoldStarted(HoldInfo),
    /// The firmware left the hold.
    HoldEnded,
}

/// The follower of one power-on: call [`Watch::poll`] every few milliseconds.
pub struct Watch {
    shared: Arc<Shared>,
    prober: Prober,
    cursor: usize,
    detector: HoldDetector,
    /// Whether the broker asks for the firmware's state itself when the sender does not.
    asks: bool,
}

impl Watch {
    pub(crate) fn new(shared: Arc<Shared>) -> Watch {
        Watch {
            prober: Prober::new(Arc::clone(&shared)),
            shared,
            cursor: 0,
            detector: HoldDetector::default(),
            asks: true,
        }
    }

    /// The broker no longer asks for the firmware's state on its own (FluidNC has no `Tool` state to find).
    pub fn passive(&mut self) {
        self.asks = false;
    }

    /// The sender shown as connected.
    #[must_use]
    pub fn connected(&self) -> Option<Connected> {
        self.shared.lock().activity.shown().cloned()
    }

    /// What happened since the last call, in order. When the sender has not reported the firmware's state for 500 ms, the
    /// broker asks for it itself; the reply never reaches the sender.
    pub fn poll(&mut self) -> Vec<Event> {
        let (items, next) = self.shared.lock().activity.since(self.cursor);
        self.cursor = next;
        let mut events = Vec::new();
        for item in items {
            events.push(match item {
                Item::Connected(who) => Event::Connected(who),
                Item::Left => Event::Left,
                Item::Line { n, text } => {
                    self.detector.line(n, &text);
                    Event::Line { n, text }
                }
                Item::Answer { n, answer } => Event::Answer { n, answer },
            });
        }
        let quiet = self
            .shared
            .lock()
            .last_status
            .is_none_or(|at| at.elapsed() >= SILENCE);
        if quiet && self.asks {
            self.prober.ask_status(ASK_WAIT);
        }
        let word = self.shared.lock().machine.clone();
        if let Some(word) = word
            && let Some(change) = self.detector.state(&word)
        {
            events.push(match change {
                HoldChange::Started(info) => Event::HoldStarted(info),
                HoldChange::Ended => Event::HoldEnded,
            });
        }
        events
    }

    /// Whether the sender has written a line or a realtime byte since power-on.
    #[must_use]
    pub fn wrote(&self) -> bool {
        self.shared.lock().activity.wrote()
    }

    /// When the broker last saw a status report; used by tests.
    #[must_use]
    pub fn last_status(&self) -> Option<Instant> {
        self.shared.lock().last_status
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(change: Option<HoldChange>) -> HoldInfo {
        match change {
            Some(HoldChange::Started(info)) => info,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_tool_state_after_t2_m6_holds_for_tool_2_at_that_line() {
        let mut detector = HoldDetector::default();
        detector.line(1, "G21");
        detector.line(2, "T2 M6");
        assert_eq!(detector.state("Idle"), None);
        let info = started(detector.state("Tool"));
        assert_eq!(
            info,
            HoldInfo {
                kind: HoldKind::ToolChange,
                line: 2,
                tool: Some(2)
            }
        );
        assert_eq!(detector.state("Tool"), None, "one hold, announced once");
        detector.line(3, "~");
        assert_eq!(detector.state("Run"), Some(HoldChange::Ended));
    }

    #[test]
    fn t_and_m6_on_two_lines_and_glued_words_are_read() {
        let mut detector = HoldDetector::default();
        detector.line(1, "T3 (next tool)");
        detector.line(2, "m6 ; change");
        assert_eq!(started(detector.state("Tool")).tool, Some(3));
        detector.state("Idle");
        detector.line(3, "T1M6");
        assert_eq!(started(detector.state("Tool")).tool, Some(1));
    }

    #[test]
    fn a_hold_after_m0_is_a_program_pause_at_its_line_and_m1_too() {
        let mut detector = HoldDetector::default();
        detector.line(4, "G1 X5 F100");
        detector.line(5, "M0 (check the clamp)");
        let info = started(detector.state("Hold:0"));
        assert_eq!((info.kind, info.line), (HoldKind::ProgramPause, 5));
        assert_eq!(detector.state("Hold:1"), None);
        assert_eq!(detector.state("Idle"), Some(HoldChange::Ended));
        detector.line(6, "M01");
        let info = started(detector.state("Hold:0"));
        assert_eq!((info.kind, info.line), (HoldKind::ProgramPause, 6));
    }

    #[test]
    fn a_hold_after_the_senders_bang_is_a_feed_hold_without_a_line() {
        let mut detector = HoldDetector::default();
        detector.line(1, "G1 X50 F100");
        detector.line(2, "!");
        let info = started(detector.state("Hold:0"));
        assert_eq!(
            (info.kind, info.line, info.tool),
            (HoldKind::FeedHold, 0, None)
        );
        assert_eq!(detector.state("Run"), Some(HoldChange::Ended));
    }

    #[test]
    fn a_bang_after_an_m0_line_makes_a_feed_hold_and_an_m0_after_it_a_pause() {
        let mut detector = HoldDetector::default();
        detector.line(1, "M0");
        detector.line(2, "!");
        assert_eq!(started(detector.state("Hold:0")).kind, HoldKind::FeedHold);
        detector.state("Idle");
        detector.line(3, "!");
        detector.line(4, "M0");
        assert_eq!(
            started(detector.state("Hold:0")).kind,
            HoldKind::ProgramPause
        );
    }

    #[test]
    fn a_reset_forgets_the_cause() {
        let mut detector = HoldDetector::default();
        detector.line(1, "M0");
        detector.line(2, "0x18");
        assert_eq!(started(detector.state("Hold:0")).kind, HoldKind::FeedHold);
    }
}
