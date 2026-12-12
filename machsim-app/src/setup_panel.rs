//! The texts of the Setup panel (choices, status, tool table, magazine, warnings) as plain functions of the folded state.

use machsim_core::stream::{ToolInfo, ToolShape};

use crate::controls::ConfigKind;
use crate::model::{Connection, Sim};
use crate::readout::clock;

/// The tooltip of the configuration controls of a live run.
pub const LIVE_ONLY: &str = "live run: not available";

/// What the status line says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The files loaded without warnings (green).
    Loaded,
    /// The last `Configure` or `Reload` failed (red).
    Error,
    /// The files loaded with warnings (yellow).
    Warnings,
}

/// One row of the tool table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolRow {
    /// `T1`.
    pub number: String,
    /// The library's name, `-` without one.
    pub name: String,
    /// `flat 6 mm`, `ball 3 mm`, `V 60 deg 10 mm`.
    pub kind_and_size: String,
    /// Flutes, `-` if not given.
    pub flutes: String,
    /// Cutting length, `-` if not given.
    pub length: String,
    /// Gauge length with 3 decimals (mm), `0.000 mm` for a tool without one.
    pub gauge: String,
    /// The tool in the spindle.
    pub current: bool,
}

/// The heading, marked while the server is away (the panels keep their last content).
#[must_use]
pub fn heading(sim: &Sim) -> String {
    if sim.connection == Connection::Disconnected {
        "Setup (Disconnected)".to_owned()
    } else {
        "Setup".to_owned()
    }
}

fn built_in(kind: ConfigKind) -> &'static str {
    match kind {
        ConfigKind::Machine => "generic-3axis (built-in)",
        ConfigKind::Tools => "default tools (built-in)",
        ConfigKind::Material => "default stock (built-in)",
    }
}

/// The entry in use of a drop-down.
#[must_use]
pub fn choice(sim: &Sim, kind: ConfigKind) -> String {
    sim.info
        .as_ref()
        .and_then(|info| kind.current(&info.config))
        .map_or_else(|| built_in(kind).to_owned(), str::to_owned)
}

/// The entries of a drop-down from `Hello.available`, the one in use marked `true`.
#[must_use]
pub fn entries(sim: &Sim, kind: ConfigKind) -> Vec<(String, bool)> {
    let Some(info) = &sim.info else {
        return Vec::new();
    };
    let current = kind.current(&info.config);
    kind.available(&info.available)
        .iter()
        .map(|name| (name.clone(), current == Some(name.as_str())))
        .collect()
}

/// The status line: the configuration error with file and line, the warning count, or `loaded`.
#[must_use]
pub fn status(sim: &Sim) -> (Status, String) {
    if let Some(error) = &sim.config_error {
        return (Status::Error, error.clone());
    }
    match sim.warnings.len() {
        0 => (Status::Loaded, "loaded".to_owned()),
        1 => (Status::Warnings, "loaded, 1 warning".to_owned()),
        n => (Status::Warnings, format!("loaded, {n} warnings")),
    }
}

fn millimetres(value: f64) -> String {
    format!("{value} mm")
}

/// The tip shape and size of an entry.
#[must_use]
pub fn kind_and_size(tool: &ToolInfo) -> String {
    let size = millimetres(tool.diameter.0);
    match (tool.kind, tool.angle) {
        (ToolShape::Flat, _) => format!("flat {size}"),
        (ToolShape::Ball, _) => format!("ball {size}"),
        (ToolShape::V, Some(angle)) => format!("V {} deg {size}", angle.0),
        (ToolShape::V, None) => format!("V {size}"),
    }
}

/// The tool table in the order of the number.
#[must_use]
pub fn tool_rows(sim: &Sim) -> Vec<ToolRow> {
    let Some(info) = &sim.info else {
        return Vec::new();
    };
    let mut tools: Vec<&ToolInfo> = info.tools.iter().collect();
    tools.sort_by_key(|tool| tool.number);
    tools
        .into_iter()
        .map(|tool| ToolRow {
            number: format!("T{}", tool.number.0),
            name: tool.name.clone().unwrap_or_else(|| "-".to_owned()),
            kind_and_size: kind_and_size(tool),
            flutes: tool
                .flutes
                .map_or_else(|| "-".to_owned(), |f| f.to_string()),
            length: tool
                .length
                .map_or_else(|| "-".to_owned(), |l| millimetres(l.0)),
            gauge: format!("{:.3} mm", tool.gauge_length.0),
            current: sim.tool == Some(tool.number.0),
        })
        .collect()
}

/// The magazine as `1: T1 6 mm flat`, the slot of a running change marked `true`; empty for a manual changer.
#[must_use]
pub fn magazine_rows(sim: &Sim) -> Vec<(String, bool)> {
    let Some(info) = &sim.info else {
        return Vec::new();
    };
    let active = sim.change.and_then(|change| change.slot);
    info.changer
        .slots
        .iter()
        .map(|slot| {
            let shape = info
                .tools
                .iter()
                .find(|tool| tool.number == slot.tool)
                .map_or_else(
                    || "6 mm flat (default)".to_owned(),
                    |tool| {
                        let text = kind_and_size(tool);
                        let (kind, size) = text.split_once(' ').unwrap_or((&text, ""));
                        format!("{size} {kind}")
                    },
                );
            (
                format!("{}: T{} {shape}", slot.slot, slot.tool.0),
                active == Some(slot.slot),
            )
        })
        .collect()
}

/// `Tool change T1 -> T3, 8.0 s` with the time left, while the machine waits for a change.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn change_line(sim: &Sim) -> Option<String> {
    let change = sim.change?;
    let from = change
        .from
        .map_or_else(|| "-".to_owned(), |tool| format!("T{}", tool.0));
    let left = change.until.0.saturating_sub(sim.at.0);
    // Tenths of a second: a wait of at most 600 s is far inside f64's exact range.
    let seconds = (left / 100_000_000) as f64 / 10.0;
    Some(format!(
        "Tool change {from} -> T{}, {seconds:.1} s",
        change.to.0
    ))
}

/// The warnings, newest first, each with its simulated time.
#[must_use]
pub fn warning_lines(sim: &Sim) -> Vec<String> {
    sim.warnings
        .iter()
        .map(|warning| format!("{} {}", clock(warning.at), warning.text))
        .collect()
}
