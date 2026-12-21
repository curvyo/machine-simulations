//! The job file: names of the other files, the stock block, the work zero, the pads' positions and the tool settings.

use std::fmt::Write as _;

use serde::Deserialize;
use serde::de::IgnoredAny;
use toml::Spanned;

use super::{CONFIG_FORMAT_VERSION, ConfigError, Source};
use crate::Mm;
use crate::job::{
    Anchor, COORDINATE, JobValues, Mount, Point, SIZE_MAX, StockValues, THICKNESS_MAX, TOOL,
};
use crate::stock::StockBox;

/// Where a key stands in the file: 1-based line and column.
pub type KeyAt = (usize, usize);

/// The keys the server must be able to point at once it knows the machine file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JobKeys {
    /// `machine`.
    pub machine: Option<KeyAt>,
    /// `tools`.
    pub tools: Option<KeyAt>,
    /// `material`.
    pub material: Option<KeyAt>,
    /// `[touch_plate]`.
    pub touch_plate: Option<KeyAt>,
    /// `[tool_setter]`.
    pub tool_setter: Option<KeyAt>,
}

/// A job file as read: the values, and what only the material can complete.
#[derive(Clone, Debug, PartialEq)]
pub struct JobFile {
    /// The values; a stock without `top_z` holds a placeholder until [`JobFile::fill`].
    pub values: JobValues,
    /// Positions of keys.
    pub keys: JobKeys,
    top_given: bool,
}

impl JobFile {
    /// Whether the file's `[stock]` gives `top_z` itself.
    #[must_use]
    pub fn top_given(&self) -> bool {
        self.top_given
    }

    /// The values with the default stock height filled in: without `top_z` the stock's bottom stays where the
    /// material's `blank` has it and the thickness moves only the top.
    #[must_use]
    pub fn fill(self, blank: &StockBox) -> JobValues {
        let mut values = self.values;
        if let (Some(stock), false) = (&mut values.stock, self.top_given) {
            stock.top_z = Mm(blank.bottom_z.0 + stock.thickness.0);
        }
        values
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawJob {
    #[serde(rename = "format_version")]
    _format_version: IgnoredAny,
    machine: Option<Spanned<String>>,
    tools: Option<Spanned<String>>,
    material: Option<Spanned<String>>,
    stock: Option<RawStock>,
    origin: Option<RawOrigin>,
    touch_plate: Option<Spanned<RawPoint>>,
    tool_setter: Option<Spanned<RawPoint>>,
    tool_change: Option<RawToolChange>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStock {
    x: Spanned<f64>,
    y: Spanned<f64>,
    length: Spanned<f64>,
    width: Spanned<f64>,
    thickness: Spanned<f64>,
    top_z: Option<Spanned<f64>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOrigin {
    anchor: Option<Spanned<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPoint {
    x: Spanned<f64>,
    y: Spanned<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawToolChange {
    start_tool: Option<Spanned<i64>>,
    confirm: Option<bool>,
    #[serde(default)]
    mount: Vec<RawMount>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMount {
    program: Spanned<i64>,
    tool: Spanned<i64>,
}

/// Reads a job; `file` is the name the errors carry. Names of other files are not looked up here.
///
/// # Errors
/// The first [`ConfigError`] in file order.
pub fn parse_job(file: &str, text: &str) -> Result<JobFile, ConfigError> {
    let source = Source::new(file, text);
    let raw: RawJob = source.parse()?;
    let key_at = |span: &std::ops::Range<usize>| {
        let error = source.error(span, "");
        (error.line, error.column)
    };
    // The span of a value starts after its key; the key starts the line (a table's span starts at its header).
    let key_of = |spanned: &Option<Spanned<String>>| {
        spanned.as_ref().map(|value| {
            let (line, _) = key_at(&value.span());
            (line, 1)
        })
    };
    let keys = JobKeys {
        machine: key_of(&raw.machine),
        tools: key_of(&raw.tools),
        material: key_of(&raw.material),
        touch_plate: raw.touch_plate.as_ref().map(|plate| key_at(&plate.span())),
        tool_setter: raw
            .tool_setter
            .as_ref()
            .map(|setter| key_at(&setter.span())),
    };
    let name = |value: Option<Spanned<String>>| value.map(Spanned::into_inner);
    let top_given = raw
        .stock
        .as_ref()
        .is_some_and(|stock| stock.top_z.is_some());
    let stock = raw
        .stock
        .as_ref()
        .map(|stock| stock_of(&source, stock))
        .transpose()?;
    let anchor = match raw.origin.and_then(|origin| origin.anchor) {
        None => Anchor::Machine,
        Some(anchor) => Anchor::from_name(anchor.get_ref()).ok_or_else(|| {
            source.error(
                &anchor.span(),
                format!(
                    "`anchor` \"{}\" is not one of {}",
                    anchor.get_ref(),
                    Anchor::NAMES.join(", ")
                ),
            )
        })?,
    };
    let point = |raw: &Option<Spanned<RawPoint>>| {
        raw.as_ref()
            .map(|raw| point_of(&source, raw.get_ref()))
            .transpose()
    };
    let (plate, setter) = (point(&raw.touch_plate)?, point(&raw.tool_setter)?);
    let (start_tool, confirm, mounts) = match &raw.tool_change {
        None => (None, false, Vec::new()),
        Some(change) => tool_change_of(&source, change)?,
    };
    Ok(JobFile {
        values: JobValues {
            machine: name(raw.machine),
            tools: name(raw.tools),
            material: name(raw.material),
            stock,
            anchor,
            plate,
            setter,
            start_tool,
            confirm,
            mounts,
        },
        keys,
        top_given,
    })
}

fn stock_of(source: &Source<'_>, raw: &RawStock) -> Result<StockValues, ConfigError> {
    let top_z = match &raw.top_z {
        Some(top) => source.within(top, "top_z", COORDINATE, " mm")?,
        None => 0.0,
    };
    Ok(StockValues {
        x: Mm(source.within(&raw.x, "x", COORDINATE, " mm")?),
        y: Mm(source.within(&raw.y, "y", COORDINATE, " mm")?),
        length: Mm(source.positive(&raw.length, "length", SIZE_MAX, " mm")?),
        width: Mm(source.positive(&raw.width, "width", SIZE_MAX, " mm")?),
        thickness: Mm(source.positive(&raw.thickness, "thickness", THICKNESS_MAX, " mm")?),
        top_z: Mm(top_z),
    })
}

fn point_of(source: &Source<'_>, raw: &RawPoint) -> Result<Point, ConfigError> {
    Ok(Point {
        x: Mm(source.within(&raw.x, "x", COORDINATE, " mm")?),
        y: Mm(source.within(&raw.y, "y", COORDINATE, " mm")?),
    })
}

fn tool_change_of(
    source: &Source<'_>,
    raw: &RawToolChange,
) -> Result<(Option<u32>, bool, Vec<Mount>), ConfigError> {
    let start_tool = raw
        .start_tool
        .as_ref()
        .map(|tool| source.whole(tool, "start_tool", TOOL))
        .transpose()?;
    let mut mounts: Vec<Mount> = Vec::with_capacity(raw.mount.len());
    for entry in &raw.mount {
        let program = source.whole(&entry.program, "program", TOOL)?;
        let tool = source.whole(&entry.tool, "tool", TOOL)?;
        if mounts.iter().any(|other| other.program == program) {
            return Err(source.error(
                &entry.program.span(),
                format!("`program` {program} appears twice; every program tool once"),
            ));
        }
        mounts.push(Mount { program, tool });
    }
    Ok((start_tool, raw.confirm.unwrap_or(false), mounts))
}

/// A basic TOML string.
fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The text of a job file for `values`: every value is written, so the file reads back to the same values.
#[must_use]
pub fn job_toml(values: &JobValues) -> String {
    let mut out = format!("format_version = {CONFIG_FORMAT_VERSION}\n");
    // Writing to a `String` cannot fail.
    for (key, name) in [
        ("machine", &values.machine),
        ("tools", &values.tools),
        ("material", &values.material),
    ] {
        if let Some(name) = name {
            let _ = writeln!(out, "{key} = {}", quote(name));
        }
    }
    if let Some(stock) = &values.stock {
        let _ = write!(
            out,
            "\n[stock]\nx = {}\ny = {}\nlength = {}\nwidth = {}\nthickness = {}\ntop_z = {}\n",
            stock.x.0, stock.y.0, stock.length.0, stock.width.0, stock.thickness.0, stock.top_z.0
        );
    }
    let _ = write!(out, "\n[origin]\nanchor = \"{}\"\n", values.anchor.name());
    for (table, point) in [
        ("touch_plate", values.plate),
        ("tool_setter", values.setter),
    ] {
        if let Some(point) = point {
            let _ = write!(out, "\n[{table}]\nx = {}\ny = {}\n", point.x.0, point.y.0);
        }
    }
    out.push_str("\n[tool_change]\n");
    if let Some(tool) = values.start_tool {
        let _ = writeln!(out, "start_tool = {tool}");
    }
    let _ = writeln!(out, "confirm = {}", values.confirm);
    for mount in &values.mounts {
        let _ = write!(
            out,
            "\n[[tool_change.mount]]\nprogram = {}\ntool = {}\n",
            mount.program, mount.tool
        );
    }
    out
}
