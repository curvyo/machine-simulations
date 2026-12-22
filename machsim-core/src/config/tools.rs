//! The tool library file: a name and numbered tools with shape, size and the details shown in the panel.

use std::ops::Range;

use serde::Deserialize;
use serde::de::IgnoredAny;
use toml::Spanned;

use super::tool_check::{FLUTES, Issue, NUMBER, check_library, table_of, whole_issue};
use super::{ConfigError, Source};
use crate::cut::ToolTable;
use crate::stream::{LibraryValues, ToolInfo, ToolShape};
use crate::{Degrees, Mm, ToolNumber};

/// A tool library's values.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolLibrary {
    /// The library's name.
    pub name: String,
    /// The tools with their details.
    pub tools: ToolTable,
    /// The same as plain values: what the app edits and the writer takes.
    pub values: LibraryValues,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLibrary {
    #[serde(rename = "format_version")]
    _format_version: IgnoredAny,
    name: Spanned<String>,
    #[serde(default)]
    tool: Vec<Spanned<RawTool>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTool {
    number: Spanned<i64>,
    name: Spanned<String>,
    kind: ToolShape,
    diameter: Spanned<f64>,
    angle: Option<Spanned<f64>>,
    flutes: Option<Spanned<i64>>,
    length: Option<Spanned<f64>>,
    gauge_length: Option<Spanned<f64>>,
}

impl RawTool {
    /// Where the key of `issue` is written: the key's value, else (a missing key) the whole entry.
    fn span_of(&self, key: &str, entry: &Range<usize>) -> Range<usize> {
        let at = |value: Option<&Range<usize>>| value.cloned().unwrap_or_else(|| entry.clone());
        match key {
            "number" => self.number.span(),
            "name" => self.name.span(),
            "diameter" => self.diameter.span(),
            "angle" => at(self.angle.as_ref().map(Spanned::span).as_ref()),
            "flutes" => at(self.flutes.as_ref().map(Spanned::span).as_ref()),
            "length" => at(self.length.as_ref().map(Spanned::span).as_ref()),
            "gauge_length" => at(self.gauge_length.as_ref().map(Spanned::span).as_ref()),
            _ => entry.clone(),
        }
    }
}

/// Reads a tool library; `file` is the name the errors carry.
///
/// # Errors
/// The first [`ConfigError`] in file order.
pub fn parse_tools(file: &str, text: &str) -> Result<ToolLibrary, ConfigError> {
    let values = parse_tools_values(file, text)?;
    Ok(ToolLibrary {
        name: values.name.clone(),
        tools: table_of(&values),
        values,
    })
}

/// Reads a tool library as the plain values the app edits; the checks are [`check_library`]'s.
///
/// # Errors
/// The first [`ConfigError`] in file order.
pub fn parse_tools_values(file: &str, text: &str) -> Result<LibraryValues, ConfigError> {
    let source = Source::new(file, text);
    let raw: RawLibrary = source.parse()?;
    let mut tools = Vec::with_capacity(raw.tool.len());
    for spanned in &raw.tool {
        let tool = spanned.get_ref();
        // A number that does not even fit a `u32` is refused here with the text the check gives for it.
        if u32::try_from(*tool.number.get_ref()).is_err()
            && let Some(issue) = whole_issue("number", *tool.number.get_ref(), NUMBER)
        {
            return Err(source.error(&tool.number.span(), issue.reader));
        }
        if let Some(flutes) = &tool.flutes
            && u32::try_from(*flutes.get_ref()).is_err()
            && let Some(issue) = whole_issue("flutes", *flutes.get_ref(), FLUTES)
        {
            return Err(source.error(&flutes.span(), issue.reader));
        }
        tools.push(info_of(tool));
    }
    let values = LibraryValues {
        name: raw.name.get_ref().clone(),
        tools,
    };
    check_library(&values).map_err(|issue| located(&source, &raw, &issue))?;
    Ok(values)
}

/// The values of one entry; numbers that do not fit were refused before.
fn info_of(tool: &RawTool) -> ToolInfo {
    let number = u32::try_from(*tool.number.get_ref()).unwrap_or(0);
    ToolInfo {
        number: ToolNumber(number),
        kind: tool.kind,
        diameter: Mm(*tool.diameter.get_ref()),
        angle: tool.angle.as_ref().map(|a| Degrees(*a.get_ref())),
        name: Some(tool.name.get_ref().clone()),
        flutes: tool
            .flutes
            .as_ref()
            .and_then(|f| u32::try_from(*f.get_ref()).ok()),
        length: tool.length.as_ref().map(|l| Mm(*l.get_ref())),
        gauge_length: Mm(tool.gauge_length.as_ref().map_or(0.0, |g| *g.get_ref())),
    }
}

/// The error of `issue` at the place in the file where its key stands.
fn located(source: &Source, raw: &RawLibrary, issue: &Issue) -> ConfigError {
    let span = match issue.tool.and_then(|at| raw.tool.get(at)) {
        Some(entry) => entry.get_ref().span_of(issue.key, &entry.span()),
        None if issue.key == "name" => raw.name.span(),
        None => 0..0,
    };
    source.error(&span, issue.reader.clone())
}
