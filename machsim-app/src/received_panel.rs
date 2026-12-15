//! What the Received log shows of a row (spec 2vw2 criterion 21): the text of a realtime entry and the number column, as
//! plain functions; `ui::received` only draws them.

use crate::model::ReceivedRow;

/// Height of a row in points (the log's own: the G-code panel's rows are lower).
pub const ROW_HEIGHT: f32 = 20.0;

/// The text of a row: a line as it was sent, a realtime entry with its name (`~ cycle start`, `! feed hold`, `0x18 reset`;
/// any other byte as `0x85`).
#[must_use]
pub fn row_text(row: &ReceivedRow) -> String {
    match row.text.as_str() {
        "~" => "~ cycle start".to_owned(),
        "!" => "! feed hold".to_owned(),
        "0x18" => "0x18 reset".to_owned(),
        other => other.to_owned(),
    }
}

/// Whether the row is a realtime entry: shown in the secondary colour.
#[must_use]
pub fn is_realtime(row: &ReceivedRow) -> bool {
    matches!(row.text.as_str(), "~" | "!") || is_hex_byte(&row.text)
}

fn is_hex_byte(text: &str) -> bool {
    text.strip_prefix("0x")
        .is_some_and(|digits| digits.len() == 2 && digits.chars().all(|c| c.is_ascii_hexdigit()))
}

/// How many digits the number column needs for `total` rows (at least four: the log holds up to 1000 rows, and the numbers
/// of a long run go beyond that).
#[must_use]
pub fn number_digits(rows: &[ReceivedRow]) -> usize {
    rows.iter()
        .map(|row| row.n.to_string().len())
        .max()
        .unwrap_or(1)
        .max(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(text: &str) -> ReceivedRow {
        ReceivedRow {
            n: 1,
            text: text.to_owned(),
            answer: None,
        }
    }

    #[test]
    fn realtime_entries_are_named_and_lines_stay_as_they_are() {
        assert_eq!(row_text(&row("~")), "~ cycle start");
        assert_eq!(row_text(&row("!")), "! feed hold");
        assert_eq!(row_text(&row("0x18")), "0x18 reset");
        assert_eq!(row_text(&row("0x85")), "0x85");
        assert_eq!(row_text(&row("G0 X10")), "G0 X10");
        assert!(is_realtime(&row("~")) && is_realtime(&row("0x85")) && !is_realtime(&row("G0")));
    }
}
