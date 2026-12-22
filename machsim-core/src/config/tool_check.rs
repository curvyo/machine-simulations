//! The one check of a tool library's values: the file reader, the server (`SetTools`) and the app's fields all call it
//! (spec a9j7 criterion 3, spec ed3f for the limits).

use crate::cut::{ToolDetails, ToolTable};
use crate::stream::{LibraryValues, ToolInfo, ToolShape};
use crate::{Mm, ToolNumber};

/// The tool numbers a library may have, each once.
pub const NUMBER: (u32, u32) = (1, 99);
/// The largest diameter (mm); a diameter is above 0.
pub const DIAMETER_MAX: f64 = 100.0;
/// The included angle of a V-bit (degrees).
pub const ANGLE: (f64, f64) = (10.0, 170.0);
/// The number of flutes.
pub const FLUTES: (u32, u32) = (1, 20);
/// The largest flute length (mm); a flute length is above 0.
pub const LENGTH_MAX: f64 = 500.0;
/// The gauge length (mm).
pub const GAUGE_LENGTH: (f64, f64) = (0.0, 500.0);
/// The longest name of a tool or a library, in characters (spec a9j7: stricter than ed3f for what the app writes).
pub const NAME_MAX: usize = 64;

/// What is wrong with a value of a library: which key, and the text for the file reader and for the stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    /// The index of the tool in [`LibraryValues::tools`]; `None` for the library itself.
    pub tool: Option<usize>,
    /// The key in the file: `number`, `name`, `kind`, `diameter`, `angle`, `flutes`, `length`, `gauge_length`; `name` without a
    /// tool is the library's title, `tool` is the list of tools.
    pub key: &'static str,
    /// The text the file reader gives after `file:line:column: `.
    pub reader: String,
    /// What follows `T<n> <key>: ` in `Error tools`.
    pub detail: String,
    /// The limit alone, the text under a field of the app.
    pub rule: String,
}

impl Issue {
    fn ranged(key: &'static str, got: &str, rule: String) -> Issue {
        Issue {
            tool: None,
            key,
            reader: format!("`{key}` is {got}; allowed: {rule}"),
            detail: format!("is {got}; allowed: {rule}"),
            rule,
        }
    }

    /// The text of `Error tools`: `T<n> <key>: ...`, `name: ...` for the title.
    #[must_use]
    pub fn text(&self, library: &LibraryValues) -> String {
        match (self.tool.and_then(|at| library.tools.get(at)), self.key) {
            (Some(tool), key) => format!("T{} {key}: {}", tool.number.0, self.detail),
            (None, "tool") => self.detail.clone(),
            (None, key) => format!("{key}: {}", self.detail),
        }
    }
}

/// A whole number in `min ..= max`, for the reader's keys that are read as integers.
#[must_use]
pub fn whole_issue(key: &'static str, value: i64, (min, max): (u32, u32)) -> Option<Issue> {
    u32::try_from(value)
        .ok()
        .filter(|v| (min..=max).contains(v))
        .is_none()
        .then(|| Issue::ranged(key, &value.to_string(), format!("{min} to {max}")))
}

fn within(key: &'static str, value: f64, (min, max): (f64, f64), unit: &str) -> Option<Issue> {
    (!(value.is_finite() && value >= min && value <= max)).then(|| {
        Issue::ranged(
            key,
            &format!("{value}{unit}"),
            format!("{min} to {max}{unit}"),
        )
    })
}

fn positive(key: &'static str, value: f64, max: f64, unit: &str) -> Option<Issue> {
    (!(value.is_finite() && value > 0.0 && value <= max)).then(|| {
        Issue::ranged(
            key,
            &format!("{value}{unit}"),
            format!("above 0 and at most {max}{unit}"),
        )
    })
}

/// A tool or library name: 1 to [`NAME_MAX`] characters without control characters.
fn name_issue(key: &'static str, name: &str) -> Option<Issue> {
    let rule = format!("1 to {NAME_MAX} characters without control characters");
    let count = name.chars().count();
    let got = if count == 0 {
        "empty".to_owned()
    } else if count > NAME_MAX {
        format!("{count} characters")
    } else if name.chars().any(char::is_control) {
        "a name with a control character".to_owned()
    } else {
        return None;
    };
    Some(Issue::ranged(key, &got, rule))
}

fn angle_issue(tool: &ToolInfo) -> Option<Issue> {
    match (tool.kind, tool.angle) {
        (ToolShape::V, Some(angle)) => within("angle", angle.0, ANGLE, " degrees"),
        (ToolShape::V, None) => Some(Issue {
            tool: None,
            key: "angle",
            reader: "missing key `angle` (10 to 170 degrees) for kind = \"v\"".to_owned(),
            detail: "is missing; a V bit needs 10 to 170 degrees".to_owned(),
            rule: "a V bit needs 10 to 170 degrees".to_owned(),
        }),
        (_, Some(_)) => Some(Issue {
            tool: None,
            key: "angle",
            reader: "`angle` is only for kind = \"v\"".to_owned(),
            detail: "is only for kind = \"v\"".to_owned(),
            rule: "only for a V bit".to_owned(),
        }),
        (_, None) => None,
    }
}

/// The first thing wrong with one tool, in the order of the file: number, diameter, angle, flutes, length, gauge length, name.
/// Whether the number is taken by another tool is [`check_library`]'s.
///
/// # Errors
/// The [`Issue`], with `tool` unset.
pub fn check_tool(tool: &ToolInfo) -> Result<(), Issue> {
    let number = whole_issue("number", i64::from(tool.number.0), NUMBER);
    let diameter = positive("diameter", tool.diameter.0, DIAMETER_MAX, " mm");
    let flutes = tool
        .flutes
        .and_then(|f| whole_issue("flutes", i64::from(f), FLUTES));
    let length = tool
        .length
        .and_then(|l| positive("length", l.0, LENGTH_MAX, " mm"));
    let gauge = within("gauge_length", tool.gauge_length.0, GAUGE_LENGTH, " mm");
    let name = name_issue("name", tool.name.as_deref().unwrap_or(""));
    number
        .or(diameter)
        .or_else(|| angle_issue(tool))
        .or(flutes)
        .or(length)
        .or(gauge)
        .or(name)
        .map_or(Ok(()), Err)
}

/// The first thing wrong with a library: the title, no tool, then each tool in order, a number used twice.
///
/// # Errors
/// The [`Issue`].
pub fn check_library(library: &LibraryValues) -> Result<(), Issue> {
    if let Some(issue) = name_issue("name", &library.name) {
        return Err(issue);
    }
    if library.tools.is_empty() {
        let mut issue = Issue::ranged("tool", "", "at least one tool".to_owned());
        issue.detail = "a library needs at least one tool".to_owned();
        issue.reader = "a tool library needs at least one [[tool]]".to_owned();
        return Err(issue);
    }
    for (at, tool) in library.tools.iter().enumerate() {
        if let Some(issue) = whole_issue("number", i64::from(tool.number.0), NUMBER) {
            return Err(Issue {
                tool: Some(at),
                ..issue
            });
        }
        if library.tools[..at]
            .iter()
            .any(|other| other.number == tool.number)
        {
            let number = tool.number.0;
            return Err(Issue {
                tool: Some(at),
                key: "number",
                reader: format!("`number` {number} appears twice; every tool number once"),
                detail: format!("{number} appears twice; every tool number once"),
                rule: format!("T{number} exists"),
            });
        }
        check_tool(tool).map_err(|issue| Issue {
            tool: Some(at),
            ..issue
        })?;
    }
    Ok(())
}

/// The table a checked library makes: its tools with their details. A tool that cannot be built is left out (the library
/// was not checked).
#[must_use]
pub fn table_of(library: &LibraryValues) -> ToolTable {
    let mut table = ToolTable::new();
    for info in &library.tools {
        if let Some(tool) = info.tool() {
            table.insert_described(
                info.number,
                tool,
                ToolDetails {
                    name: info.name.clone().unwrap_or_default(),
                    flutes: info.flutes,
                    length: info.length,
                    gauge_length: info.gauge_length,
                },
            );
        }
    }
    table
}

/// The lowest tool number from 1 that no tool of `library` has; `None` when all 99 are used.
#[must_use]
pub fn free_number(library: &LibraryValues) -> Option<ToolNumber> {
    (NUMBER.0..=NUMBER.1)
        .map(ToolNumber)
        .find(|number| library.tools.iter().all(|tool| tool.number != *number))
}

/// The tool a new library starts with and `Add` makes: T`number`, flat 6 mm.
#[must_use]
pub fn new_tool(number: ToolNumber) -> ToolInfo {
    ToolInfo {
        number,
        kind: ToolShape::Flat,
        diameter: Mm(6.0),
        angle: None,
        name: Some("Flat end mill 6 mm".to_owned()),
        flutes: None,
        length: None,
        gauge_length: Mm(0.0),
    }
}

/// The library of `NewTools`.
#[must_use]
pub fn new_library() -> LibraryValues {
    LibraryValues {
        name: "New library".to_owned(),
        tools: vec![new_tool(ToolNumber(1))],
    }
}
