//! Reads the JSON lines of a `g2core-sim --out` recording: only the record kinds the adapter uses.

use super::ConvertError;

/// What the adapter keeps of one recording line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Record {
    /// An output pin changed to level or duty `value` at DDA tick `tick`.
    Out { tick: u64, pin: u64, value: f64 },
    /// A synchronous command (an M code, a tool change) reached the steppers; `line` is the program's `N` word.
    Cmd { tick: u64, line: u64 },
    /// A dwell of `ms` milliseconds started.
    Dwell { tick: u64, ms: f64 },
    /// g2core answered one input line with this status (0 is ok); `startup` for its two start-up messages.
    Reply { status: u8, startup: bool },
    /// Anything else (segments, motor power, status reports, the header, the end).
    Other,
}

/// The value after `"key":` up to the next `,` or `}`.
fn raw<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let pattern = format!("\"{key}\":");
    let start = line.find(&pattern)? + pattern.len();
    let rest = &line[start..];
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    Some(&rest[..end])
}

fn number<T: std::str::FromStr>(line: &str, key: &str, number: usize) -> Result<T, ConvertError> {
    raw(line, key)
        .and_then(|text| text.trim().parse().ok())
        .ok_or(ConvertError::recording(
            number,
            "a field is missing or not a number",
        ))
}

/// The status in the `"f":[<version>,<status>,<bytes>]` footer of a reply line.
fn footer_status(text: &str) -> Option<u8> {
    let start = text.find("\\\"f\\\":[")? + "\\\"f\\\":[".len();
    text[start..].split(',').nth(1)?.parse().ok()
}

/// Parses line `index` (1-based `number`) of the recording.
pub(super) fn parse(line: &str, number_of_line: usize) -> Result<Record, ConvertError> {
    let Some(kind) = raw(line, "t") else {
        return Ok(Record::Other);
    };
    let tick = |line: &str| number::<u64>(line, "k", number_of_line);
    Ok(match kind {
        "\"out\"" => Record::Out {
            tick: tick(line)?,
            pin: number(line, "pin", number_of_line)?,
            value: number(line, "v", number_of_line)?,
        },
        "\"cmd\"" => Record::Cmd {
            tick: tick(line)?,
            line: number(line, "line", number_of_line)?,
        },
        "\"dwell\"" => Record::Dwell {
            tick: tick(line)?,
            ms: number(line, "ms", number_of_line)?,
        },
        "\"tx\"" => match footer_status(line) {
            Some(status) => Record::Reply {
                status,
                startup: line.contains("\\\"fv\\\""),
            },
            None => Record::Other,
        },
        _ => Record::Other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pins_commands_dwells_and_reply_footers() {
        assert_eq!(
            parse(r#"{"t":"out","k":173205,"pin":6,"v":0.5}"#, 1).unwrap(),
            Record::Out {
                tick: 173_205,
                pin: 6,
                value: 0.5
            }
        );
        assert_eq!(
            parse(r#"{"t":"cmd","k":9,"type":2,"line":7}"#, 1).unwrap(),
            Record::Cmd { tick: 9, line: 7 }
        );
        assert_eq!(
            parse(r#"{"t":"dwell","k":1219170,"ms":2000}"#, 1).unwrap(),
            Record::Dwell {
                tick: 1_219_170,
                ms: 2000.0
            }
        );
        // g2core-sim writes the milliseconds as a single-precision float (`G4 P0.05`).
        assert_eq!(
            parse(r#"{"t":"dwell","k":493200,"ms":49.9999962}"#, 1).unwrap(),
            Record::Dwell {
                tick: 493_200,
                ms: 49.999_996_2
            }
        );
        assert_eq!(
            parse(
                r#"{"t":"tx","k":160864,"s":"{\"r\":{},\"f\":[1,131,30]}"}"#,
                1
            )
            .unwrap(),
            Record::Reply {
                status: 131,
                startup: false
            }
        );
        assert_eq!(
            parse(
                r#"{"t":"tx","k":1,"s":"{\"r\":{\"fv\":0.99},\"f\":[1,15,1]}"}"#,
                1
            )
            .unwrap(),
            Record::Reply {
                status: 15,
                startup: true
            }
        );
    }

    #[test]
    fn status_reports_segments_and_unknown_lines_are_other() {
        for line in [
            r#"{"t":"tx","k":261200,"s":"{\"sr\":{\"posx\":1}}"}"#,
            r#"{"t":"seg","k":1,"st":[0,0,1]}"#,
            r#"{"t":"end","k":9,"steps":[1]}"#,
            "not json",
        ] {
            assert_eq!(parse(line, 1).unwrap(), Record::Other, "{line}");
        }
    }

    #[test]
    fn a_pin_record_without_its_fields_names_its_line() {
        let error = parse(r#"{"t":"out","k":5}"#, 12).unwrap_err();
        assert!(error.to_string().contains("line 12"), "{error}");
    }
}
