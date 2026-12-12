//! The tool library file: a name and numbered tools with shape, size and the details shown in the panel.

use std::ops::Range;

use serde::Deserialize;
use serde::de::IgnoredAny;
use toml::Spanned;

use super::{ConfigError, Source};
use crate::cut::{ToolDetails, ToolTable};
use crate::stock::Tool;
use crate::stream::ToolShape;
use crate::{Degrees, Mm, ToolNumber};

/// Limits of the tool library (Proposal, spec ed3f).
const NUMBER: (u32, u32) = (1, 99);
const DIAMETER_MAX: f64 = 100.0;
const ANGLE: (f64, f64) = (10.0, 170.0);
const FLUTES: (u32, u32) = (1, 20);
const LENGTH_MAX: f64 = 500.0;
const GAUGE_LENGTH: (f64, f64) = (0.0, 500.0);

/// A tool library's values.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolLibrary {
    /// The library's name.
    pub name: String,
    /// The tools with their details.
    pub tools: ToolTable,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLibrary {
    #[serde(rename = "format_version")]
    _format_version: IgnoredAny,
    name: String,
    #[serde(default)]
    tool: Vec<Spanned<RawTool>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTool {
    number: Spanned<i64>,
    name: String,
    kind: ToolShape,
    diameter: Spanned<f64>,
    angle: Option<Spanned<f64>>,
    flutes: Option<Spanned<i64>>,
    length: Option<Spanned<f64>>,
    gauge_length: Option<Spanned<f64>>,
}

/// Reads a tool library; `file` is the name the errors carry.
///
/// # Errors
/// The first [`ConfigError`] in file order.
pub fn parse_tools(file: &str, text: &str) -> Result<ToolLibrary, ConfigError> {
    let source = Source::new(file, text);
    let raw: RawLibrary = source.parse()?;
    if raw.tool.is_empty() {
        return Err(source.error(&(0..0), "a tool library needs at least one [[tool]]"));
    }
    let mut tools = ToolTable::new();
    for spanned in raw.tool {
        let span = spanned.span();
        let entry = spanned.into_inner();
        let number = ToolNumber(source.whole(&entry.number, "number", NUMBER)?);
        if tools.contains(number) {
            return Err(source.error(
                &entry.number.span(),
                format!(
                    "`number` {} appears twice; every tool number once",
                    number.0
                ),
            ));
        }
        let (tool, details) = tool_entry(&source, &span, entry)?;
        tools.insert_described(number, tool, details);
    }
    Ok(ToolLibrary {
        name: raw.name,
        tools,
    })
}

/// The tool and its details from one `[[tool]]` entry; `span` is the entry, for errors about its shape.
fn tool_entry(
    source: &Source,
    span: &Range<usize>,
    entry: RawTool,
) -> Result<(Tool, ToolDetails), ConfigError> {
    let diameter = Mm(source.positive(&entry.diameter, "diameter", DIAMETER_MAX, " mm")?);
    let tool = match (entry.kind, &entry.angle) {
        (ToolShape::V, Some(angle)) => Tool::v(
            diameter,
            Degrees(source.within(angle, "angle", ANGLE, " degrees")?),
        ),
        (ToolShape::V, None) => {
            return Err(source.error(
                span,
                "missing key `angle` (10 to 170 degrees) for kind = \"v\"",
            ));
        }
        (_, Some(angle)) => {
            return Err(source.error(&angle.span(), "`angle` is only for kind = \"v\""));
        }
        (ToolShape::Flat, None) => Tool::flat(diameter),
        (ToolShape::Ball, None) => Tool::ball(diameter),
    }
    // invariant: the diameter and angle were checked against the same limits as `Tool`'s.
    .map_err(|error| source.error(span, error.to_string()))?;
    let flutes = entry
        .flutes
        .as_ref()
        .map(|flutes| source.whole(flutes, "flutes", FLUTES))
        .transpose()?;
    let length = entry
        .length
        .as_ref()
        .map(|length| source.positive(length, "length", LENGTH_MAX, " mm").map(Mm))
        .transpose()?;
    let gauge_length = entry
        .gauge_length
        .as_ref()
        .map(|gauge| {
            source
                .within(gauge, "gauge_length", GAUGE_LENGTH, " mm")
                .map(Mm)
        })
        .transpose()?
        .unwrap_or(Mm(0.0));
    Ok((
        tool,
        ToolDetails {
            name: entry.name,
            flutes,
            length,
            gauge_length,
        },
    ))
}
