//! What an outside sender does, as the broker sees it: who is connected, the lines it sends and what the firmware answers.

use std::collections::{BTreeMap, VecDeque};

/// How many items are kept; older ones are dropped in blocks of [`DROP_BLOCK`].
const KEEP: usize = 4000;
const DROP_BLOCK: usize = 1000;
/// The longest line text kept (the firmware takes 240 bytes; this is only a guard against a sender that never ends a line).
const MAX_TEXT: usize = 4096;

/// How a sender is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    /// A TCP connection.
    Tcp,
    /// The pty.
    Pty,
}

/// A connected sender.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connected {
    /// Over what.
    pub via: Via,
    /// The peer's address for TCP, the device path for a pty.
    pub peer: String,
}

/// One thing the sender or the firmware did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// The sender shown as connected is now this one.
    Connected(Connected),
    /// Nobody is connected any more.
    Left,
    /// A line, or a realtime byte (`~`, `!`, `0x18`, `0xNN`), numbered from 1 per power-on.
    Line {
        /// Its number.
        n: u32,
        /// Its text.
        text: String,
    },
    /// The firmware answered line `n` with something other than `ok`.
    Answer {
        /// The number of the line.
        n: u32,
        /// The answer, for example `error:22`.
        answer: String,
    },
}

/// The log of one power-on.
#[derive(Default)]
pub(crate) struct Activity {
    items: Vec<Item>,
    /// How many items were dropped from the front.
    base: usize,
    last_n: u32,
    /// The numbers of the owner's lines the firmware has not answered, in order; `None` for a blank line.
    pending: VecDeque<Option<u32>>,
    /// The text of the owner's line so far.
    text: Vec<u8>,
    connected: BTreeMap<u64, Connected>,
}

impl Activity {
    fn push(&mut self, item: Item) {
        self.items.push(item);
        if self.items.len() > KEEP {
            self.items.drain(..DROP_BLOCK);
            self.base += DROP_BLOCK;
        }
    }

    /// The sender shown as connected: the first of those that are.
    pub(crate) fn shown(&self) -> Option<&Connected> {
        self.connected.values().next()
    }

    fn shown_changed(&mut self, before: Option<&Connected>) {
        let now = self.shown().cloned();
        if now.as_ref() != before {
            self.push(now.map_or(Item::Left, Item::Connected));
        }
    }

    pub(crate) fn joined(&mut self, id: u64, who: Connected) {
        let before = self.shown().cloned();
        self.connected.insert(id, who);
        self.shown_changed(before.as_ref());
    }

    pub(crate) fn left(&mut self, id: u64) {
        let before = self.shown().cloned();
        self.connected.remove(&id);
        self.shown_changed(before.as_ref());
    }

    /// A byte of the owner that is not realtime.
    pub(crate) fn text_byte(&mut self, byte: u8) {
        if self.text.len() < MAX_TEXT {
            self.text.push(byte);
        }
    }

    /// The owner ended a line (every line end counts, blank lines are answered too).
    pub(crate) fn line_end(&mut self) {
        let text = String::from_utf8_lossy(&self.text).trim().to_owned();
        self.text.clear();
        if text.is_empty() {
            self.pending.push_back(None);
            return;
        }
        self.last_n += 1;
        self.pending.push_back(Some(self.last_n));
        self.push(Item::Line {
            n: self.last_n,
            text,
        });
    }

    /// A realtime byte of the owner. Status requests are not logged: `?` and grblHAL's own `0x80` and `0x87`. A byte from
    /// `0x80` on in the middle of a line is part of the line (the UTF-8 of a comment), not an entry of its own; the
    /// firmware gets it either way.
    pub(crate) fn realtime(&mut self, byte: u8) {
        let text = match byte {
            b'?' | 0x80 | 0x87 => return,
            b'~' | b'!' => char::from(byte).to_string(),
            0x18 => "0x18".to_owned(),
            other if other >= 0x80 && !self.text.is_empty() => {
                self.text_byte(other);
                return;
            }
            other => format!("0x{other:02X}"),
        };
        self.last_n += 1;
        self.push(Item::Line {
            n: self.last_n,
            text,
        });
    }

    /// A soft reset: the firmware drops what it has not answered, and the line half written.
    pub(crate) fn reset(&mut self) {
        self.pending.clear();
        self.text.clear();
    }

    /// The owner left: what it wrote earlier is answered to nobody.
    pub(crate) fn forget_pending(&mut self) {
        self.pending.clear();
        self.text.clear();
    }

    /// The firmware answered the owner's oldest line with `text` (`ok...` or `error:...`).
    pub(crate) fn answered(&mut self, text: &str) {
        if let Some(Some(n)) = self.pending.pop_front()
            && !text.starts_with("ok")
        {
            self.push(Item::Answer {
                n,
                answer: text.to_owned(),
            });
        }
    }

    /// Whether the owner has written a line or a realtime byte since power-on.
    pub(crate) fn wrote(&self) -> bool {
        self.last_n > 0
    }

    /// The items from index `from` on (an index counts from the power-on; dropped ones are skipped) and the next index.
    pub(crate) fn since(&self, from: usize) -> (Vec<Item>, usize) {
        let start = from.max(self.base) - self.base;
        (
            self.items.get(start..).unwrap_or_default().to_vec(),
            self.base + self.items.len(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(activity: &Activity) -> Vec<String> {
        activity
            .since(0)
            .0
            .into_iter()
            .map(|item| match item {
                Item::Line { n, text } => format!("{n} {text}"),
                Item::Answer { n, answer } => format!("{n}! {answer}"),
                Item::Connected(who) => format!("+{}", who.peer),
                Item::Left => "-".to_owned(),
            })
            .collect()
    }

    fn feed(activity: &mut Activity, text: &str) {
        for byte in text.bytes() {
            if byte == b'\n' {
                activity.line_end();
            } else {
                activity.text_byte(byte);
            }
        }
    }

    #[test]
    fn lines_and_realtime_bytes_share_one_numbering_and_status_requests_are_not_logged() {
        let mut activity = Activity::default();
        feed(&mut activity, "G21\n");
        activity.realtime(b'?');
        activity.realtime(0x87);
        feed(&mut activity, "G0 X10\n");
        activity.realtime(b'~');
        activity.realtime(b'!');
        activity.realtime(0x18);
        activity.realtime(0x85);
        assert_eq!(
            lines(&activity),
            ["1 G21", "2 G0 X10", "3 ~", "4 !", "5 0x18", "6 0x85"]
        );
    }

    #[test]
    fn grblhals_own_status_request_is_not_logged_and_the_utf8_of_a_comment_stays_in_its_line() {
        let mut activity = Activity::default();
        activity.realtime(0x80);
        feed(&mut activity, "G0 X1 (caf");
        activity.realtime(0xC3);
        activity.realtime(0xA9);
        feed(&mut activity, ")\n");
        activity.realtime(0x80);
        assert_eq!(lines(&activity), ["1 G0 X1 (caf\u{e9})"]);
    }

    #[test]
    fn an_answer_that_is_not_ok_names_its_line_and_blank_lines_take_an_answer_without_a_number() {
        let mut activity = Activity::default();
        feed(&mut activity, "\nG1 X5\nG0 X1\n");
        activity.answered("ok");
        activity.answered("error:22");
        activity.answered("ok");
        assert_eq!(lines(&activity), ["1 G1 X5", "2 G0 X1", "1! error:22"]);
    }

    #[test]
    fn a_reset_forgets_the_unanswered_lines() {
        let mut activity = Activity::default();
        feed(&mut activity, "G1 X5\n");
        activity.reset();
        activity.answered("error:8");
        assert_eq!(lines(&activity), ["1 G1 X5"]);
    }

    #[test]
    fn the_connected_sender_is_the_first_that_is_still_there() {
        let mut activity = Activity::default();
        let who = |peer: &str| Connected {
            via: Via::Tcp,
            peer: peer.to_owned(),
        };
        activity.joined(1, who("a"));
        activity.joined(2, who("b"));
        activity.left(1);
        activity.left(2);
        assert_eq!(lines(&activity), ["+a", "+b", "-"]);
    }

    #[test]
    fn old_items_are_dropped_in_blocks_and_indexes_stay_absolute() {
        let mut activity = Activity::default();
        for _ in 0..=KEEP {
            activity.realtime(b'~');
        }
        let (items, next) = activity.since(0);
        assert_eq!(next, KEEP + 1);
        assert_eq!(items.len(), KEEP + 1 - DROP_BLOCK);
        assert_eq!(activity.since(next).0.len(), 0);
    }
}
