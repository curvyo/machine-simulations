//! The fields of the Tools tab's form as plain functions of the library's values: the text a field shows, what a typed text
//! means, and the edits the buttons make (spec a9j7). The limits are `machsim_core::config`'s: the form never judges alone.

use machsim_core::config::{
    ANGLE, DIAMETER_MAX, FLUTES, GAUGE_LENGTH, LENGTH_MAX, NAME_MAX, NUMBER, check_library,
    check_tool, free_number, new_tool,
};
use machsim_core::stream::{LibraryValues, ToolInfo, ToolShape};
use machsim_core::{Degrees, Mm, ToolNumber};

use crate::job_edit::format_mm;

/// The angle a tool gets when its kind becomes V (spec a9j7 criterion 14).
pub const NEW_V_ANGLE: f64 = 60.0;
/// The most characters a copy's name may have; the longer name is cut.
const COPY_SUFFIX: &str = " copy";

/// A field of the form or the library's title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolField {
    /// The library's own name.
    Title,
    /// The tool number.
    Number,
    /// The tool's name.
    Name,
    /// The diameter.
    Diameter,
    /// The V angle.
    Angle,
    /// The number of flutes.
    Flutes,
    /// The flute (cutting) length.
    Length,
    /// The gauge length.
    Gauge,
}

impl ToolField {
    /// The fields of the form, in the order they are shown (the title is the header's).
    pub const FORM: [ToolField; 7] = [
        ToolField::Number,
        ToolField::Name,
        ToolField::Diameter,
        ToolField::Angle,
        ToolField::Flutes,
        ToolField::Length,
        ToolField::Gauge,
    ];

    /// Every field, the index into the state's field list.
    pub const ALL: [ToolField; 8] = [
        ToolField::Title,
        ToolField::Number,
        ToolField::Name,
        ToolField::Diameter,
        ToolField::Angle,
        ToolField::Flutes,
        ToolField::Length,
        ToolField::Gauge,
    ];

    /// The field a screenshot step names: `title`, `number`, `name`, `diameter`, `angle`, `flutes`, `length` or `gauge`.
    #[must_use]
    pub fn named(text: &str) -> Option<ToolField> {
        ToolField::ALL
            .into_iter()
            .find(|field| field.label().eq_ignore_ascii_case(text) || field.step_name() == text)
    }

    fn step_name(self) -> &'static str {
        match self {
            ToolField::Title => "title",
            ToolField::Number => "number",
            ToolField::Name => "name",
            ToolField::Diameter => "diameter",
            ToolField::Angle => "angle",
            ToolField::Flutes => "flutes",
            ToolField::Length => "length",
            ToolField::Gauge => "gauge",
        }
    }

    /// The index into [`ToolField::ALL`].
    #[must_use]
    pub fn index(self) -> usize {
        ToolField::ALL.iter().position(|f| *f == self).unwrap_or(0)
    }

    /// The label of the form.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            ToolField::Title => "Library",
            ToolField::Number => "Number",
            ToolField::Name => "Name",
            ToolField::Diameter => "Diameter",
            ToolField::Angle => "Angle",
            ToolField::Flutes => "Flutes",
            ToolField::Length => "Flute length",
            ToolField::Gauge => "Gauge length",
        }
    }

    /// The unit after the field.
    #[must_use]
    pub fn unit(self) -> Option<&'static str> {
        match self {
            ToolField::Diameter | ToolField::Length | ToolField::Gauge => Some("mm"),
            ToolField::Angle => Some("degrees"),
            _ => None,
        }
    }

    /// The key of the file this field is, as `Issue::key` names it.
    fn key(self) -> &'static str {
        match self {
            ToolField::Title | ToolField::Name => "name",
            ToolField::Number => "number",
            ToolField::Diameter => "diameter",
            ToolField::Angle => "angle",
            ToolField::Flutes => "flutes",
            ToolField::Length => "length",
            ToolField::Gauge => "gauge_length",
        }
    }

    /// The limit, shown under a field that holds something else.
    #[must_use]
    pub fn limit(self) -> String {
        match self {
            ToolField::Title | ToolField::Name => format!("1 to {NAME_MAX} characters"),
            ToolField::Number => format!("{} to {}", NUMBER.0, NUMBER.1),
            ToolField::Diameter => format!("above 0, at most {DIAMETER_MAX} mm"),
            ToolField::Angle => format!("{} to {} degrees", ANGLE.0, ANGLE.1),
            ToolField::Flutes => format!("{} to {}, or empty", FLUTES.0, FLUTES.1),
            ToolField::Length => format!("above 0, at most {LENGTH_MAX} mm, or empty"),
            ToolField::Gauge => format!("{} to {} mm", GAUGE_LENGTH.0, GAUGE_LENGTH.1),
        }
    }

    /// The text under an invalid field.
    #[must_use]
    pub fn error(self) -> String {
        format!("{}: {}", self.label(), self.limit())
    }
}

fn tool_of(library: &LibraryValues, number: u32) -> Option<&ToolInfo> {
    library
        .tools
        .iter()
        .find(|tool| tool.number == ToolNumber(number))
}

/// The text `field` shows for tool `number`: a number in its shortest form with at most three decimals, an unset optional field
/// empty, the angle of a tool that is not a V empty.
#[must_use]
pub fn shown(library: &LibraryValues, number: u32, field: ToolField) -> String {
    if field == ToolField::Title {
        return library.name.clone();
    }
    let Some(tool) = tool_of(library, number) else {
        return String::new();
    };
    match field {
        ToolField::Title => library.name.clone(),
        ToolField::Number => tool.number.0.to_string(),
        ToolField::Name => tool.name.clone().unwrap_or_default(),
        ToolField::Diameter => format_mm(tool.diameter.0),
        ToolField::Angle => tool.angle.map_or_else(String::new, |a| format_mm(a.0)),
        ToolField::Flutes => tool.flutes.map_or_else(String::new, |f| f.to_string()),
        ToolField::Length => tool.length.map_or_else(String::new, |l| format_mm(l.0)),
        ToolField::Gauge => format_mm(tool.gauge_length.0),
    }
}

/// What a typed text means.
#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    /// The text is the value already there.
    Unchanged,
    /// The library with the new value, and the number the tool has now (it changes with the Number field).
    Send(LibraryValues, u32),
    /// Not a value of this field; the text under the field.
    Invalid(String),
}

/// The number in `text` with its unit and spaces removed.
fn number_of(text: &str, unit: Option<&str>) -> Option<f64> {
    let text = text.trim();
    let text = unit.map_or(text, |unit| text.trim_end_matches(unit).trim());
    text.parse::<f64>().ok().filter(|value| value.is_finite())
}

/// The tool with `field` set from `text`; `Err` is the text under the field.
fn with_text(tool: &ToolInfo, field: ToolField, text: &str) -> Result<ToolInfo, String> {
    let bad = || Err(field.error());
    let mut out = tool.clone();
    let value = number_of(text, field.unit());
    let empty = text.trim().is_empty();
    match field {
        ToolField::Title => return bad(),
        ToolField::Number => match text.trim().parse::<u32>() {
            Ok(number) => out.number = ToolNumber(number),
            Err(_) => return bad(),
        },
        ToolField::Name => out.name = Some(text.to_owned()),
        ToolField::Diameter => out.diameter = Mm(value.ok_or_else(|| field.error())?),
        ToolField::Angle => out.angle = Some(Degrees(value.ok_or_else(|| field.error())?)),
        ToolField::Flutes if empty => out.flutes = None,
        ToolField::Flutes => match text.trim().parse::<u32>() {
            Ok(flutes) => out.flutes = Some(flutes),
            Err(_) => return bad(),
        },
        ToolField::Length if empty => out.length = None,
        ToolField::Length => out.length = Some(Mm(value.ok_or_else(|| field.error())?)),
        ToolField::Gauge if empty => out.gauge_length = Mm(0.0),
        ToolField::Gauge => out.gauge_length = Mm(value.ok_or_else(|| field.error())?),
    }
    Ok(out)
}

/// `text` typed into `field` of tool `number`: what it means for the library.
#[must_use]
pub fn commit_text(library: &LibraryValues, number: u32, field: ToolField, text: &str) -> Typed {
    if field == ToolField::Title {
        let mut out = library.clone();
        text.clone_into(&mut out.name);
        if let Err(issue) = check_library(&out)
            && issue.tool.is_none()
            && issue.key == "name"
        {
            return Typed::Invalid(field.error());
        }
        return if out == *library {
            Typed::Unchanged
        } else {
            Typed::Send(out, number)
        };
    }
    let Some(tool) = tool_of(library, number) else {
        return Typed::Unchanged;
    };
    // The field shows at most three decimals: the text it showed is no edit, whatever lies behind the rounding.
    if text == shown(library, number, field) {
        return Typed::Unchanged;
    }
    let edited = match with_text(tool, field, text) {
        Ok(edited) => edited,
        Err(text) => return Typed::Invalid(text),
    };
    if field == ToolField::Number
        && edited.number != tool.number
        && tool_of(library, edited.number.0).is_some()
    {
        return Typed::Invalid(format!("T{} exists", edited.number.0));
    }
    if let Err(issue) = check_tool(&edited)
        && issue.key == field.key()
    {
        return Typed::Invalid(field.error());
    }
    let mut out = library.clone();
    for slot in &mut out.tools {
        if slot.number == tool.number {
            *slot = edited.clone();
        }
    }
    if out == *library {
        Typed::Unchanged
    } else {
        Typed::Send(out, edited.number.0)
    }
}

/// The tool with the typed text applied where it is valid (the preview follows each keystroke, spec a9j7 criterion 16): a
/// text that is not valid leaves that field as it is.
#[must_use]
pub fn drafted(tool: &ToolInfo, field: ToolField, text: &str) -> ToolInfo {
    match with_text(tool, field, text) {
        Ok(edited)
            if check_tool(&edited).map_or_else(|issue| issue.key != field.key(), |()| true) =>
        {
            edited
        }
        _ => tool.clone(),
    }
}

/// The tool with another kind: a V gets [`NEW_V_ANGLE`], a flat or ball tool has no angle.
#[must_use]
pub fn with_kind(library: &LibraryValues, number: u32, kind: ToolShape) -> LibraryValues {
    let mut out = library.clone();
    for tool in &mut out.tools {
        if tool.number == ToolNumber(number) {
            tool.kind = kind;
            tool.angle = match kind {
                ToolShape::V => tool.angle.or(Some(Degrees(NEW_V_ANGLE))),
                _ => None,
            };
        }
    }
    out
}

/// Why Add and Copy cannot be used, if they cannot.
#[must_use]
pub fn full(library: &LibraryValues) -> Option<&'static str> {
    free_number(library)
        .is_none()
        .then_some("all 99 numbers are used")
}

/// Why Remove cannot be used, if it cannot.
#[must_use]
pub fn last_tool(library: &LibraryValues) -> Option<&'static str> {
    (library.tools.len() <= 1).then_some("a library needs a tool")
}

/// The library with a new tool at the lowest free number; the number is returned too.
#[must_use]
pub fn added(library: &LibraryValues) -> Option<(LibraryValues, u32)> {
    let number = free_number(library)?;
    let mut out = library.clone();
    out.tools.push(new_tool(number));
    Some((out, number.0))
}

/// The library with a copy of tool `number` at the lowest free number, " copy" appended to its name (cut to 64 characters).
#[must_use]
pub fn copied(library: &LibraryValues, number: u32) -> Option<(LibraryValues, u32)> {
    let new_number = free_number(library)?;
    let mut tool = tool_of(library, number)?.clone();
    tool.number = new_number;
    let name = tool.name.clone().unwrap_or_default();
    let keep = NAME_MAX.saturating_sub(COPY_SUFFIX.chars().count());
    let cut: String = name.chars().take(keep).collect();
    tool.name = Some(format!("{cut}{COPY_SUFFIX}"));
    let mut out = library.clone();
    out.tools.push(tool);
    Some((out, new_number.0))
}

/// The library without tool `number`, and the number of the neighbour that is selected then (the next, else the previous).
#[must_use]
pub fn removed(library: &LibraryValues, number: u32) -> Option<(LibraryValues, u32)> {
    if library.tools.len() <= 1 {
        return None;
    }
    let mut numbers: Vec<u32> = library.tools.iter().map(|tool| tool.number.0).collect();
    numbers.sort_unstable();
    let at = numbers.iter().position(|n| *n == number)?;
    let neighbour = numbers
        .get(at + 1)
        .or_else(|| at.checked_sub(1).and_then(|before| numbers.get(before)))
        .copied()?;
    let mut out = library.clone();
    out.tools.retain(|tool| tool.number != ToolNumber(number));
    Some((out, neighbour))
}
