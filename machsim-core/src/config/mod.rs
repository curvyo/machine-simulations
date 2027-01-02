//! The configuration files (machine, tool library, material) from TOML text to checked values (spec ed3f, ADR whf1).
//!
//! Every file starts with `format_version = 1`. Validation stops at the first error, which names the file, line and
//! column of the offending key: `<file>:<line>:<column>: <message>`. Nothing here reads a file; callers pass the text
//! and the name to report.

mod job;
mod laser;
mod limits;
mod machine;
mod machine_tools;
mod material;
mod scenario;
mod scenario_fault;
mod scenario_out;
mod switches;
mod table;
mod tool_check;
mod tool_out;
mod tools;

pub use job::{JobFile, JobKeys, job_toml, parse_job};
pub use machine::{ChangerMacro, MachineConfig, Pad, parse_machine};
pub use machine_tools::{
    BUILT_IN_KEY, MACHINE_TOOLS_DIR, MachineTools, ToolsFrom, ToolsNames, machine_of_key,
    machine_tools_toml, memory_key, memory_path, parse_machine_tools, resolve_tools,
};
pub use material::{Material, parse_material};
pub use scenario::{
    At, SETTING_MAX, Scenario, ScenarioSource, SenderKeys, parse_scenario, parse_server_scenario,
};
pub use scenario_out::{
    DEFAULT_CONFIG, DEFAULT_TCP, Effective, EffectiveSender, EffectiveSource, FlagPorts, Flags,
    Overlaid, absolute, is_bare_name, is_setting, overlay, scenario_toml, speed_in_force,
};
pub use tool_check::{
    ANGLE, DIAMETER_MAX, FLUTES, GAUGE_LENGTH, Issue, LENGTH_MAX, NAME_MAX, NUMBER, check_library,
    check_tool, free_number, new_library, new_tool, table_of,
};
pub use tool_out::{tools_toml, tools_toml_into};
pub use tools::{ToolLibrary, parse_tools, parse_tools_values};

use std::ops::Range;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use toml::Spanned;

use crate::Mm;
use crate::changer::Changer;
use crate::cut::ToolTable;
use crate::probe::Probes;
use crate::stream::{WarningCode, WarningLine};

/// The file format this build reads.
pub const CONFIG_FORMAT_VERSION: i64 = 1;

/// A configuration file that cannot be used; one line `<file>:<line>:<column>: <message>`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{file}:{line}:{column}: {message}")]
pub struct ConfigError {
    /// The file as the caller named it.
    pub file: String,
    /// 1-based line.
    pub line: usize,
    /// 1-based column (characters).
    pub column: usize,
    /// What is wrong, with the key and the allowed range.
    pub message: String,
}

/// The file being read: its name for messages and its text for line numbers.
pub(crate) struct Source<'a> {
    file: &'a str,
    text: &'a str,
}

#[derive(Deserialize)]
struct VersionProbe {
    format_version: Option<Spanned<i64>>,
}

impl<'a> Source<'a> {
    pub(crate) fn new(file: &'a str, text: &'a str) -> Source<'a> {
        Source { file, text }
    }

    /// An error at the start of `span`.
    pub(crate) fn error(&self, span: &Range<usize>, message: impl Into<String>) -> ConfigError {
        let offset = span.start.min(self.text.len());
        let before = self.text.get(..offset).unwrap_or(self.text);
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        ConfigError {
            file: self.file.to_owned(),
            line,
            column,
            message: message.into(),
        }
    }

    /// The TOML reader's error; a message without a key gets the key of its line in front.
    pub(crate) fn toml_error(&self, error: &toml::de::Error) -> ConfigError {
        let span = error.span().unwrap_or(0..0);
        let mut message = error.message().trim().replace("field", "key");
        if !message.contains('`')
            && let Some(key) = self.key_of_line(span.start)
        {
            message = format!("`{key}`: {message}");
        }
        self.error(&span, message)
    }

    /// The key of a `key = value` line holding `offset`.
    fn key_of_line(&self, offset: usize) -> Option<&str> {
        let start = self.text.get(..offset)?.rfind('\n').map_or(0, |i| i + 1);
        let line = self.text.get(start..)?.lines().next()?;
        let (key, _) = line.split_once('=')?;
        let key = key.trim();
        (!key.is_empty() && !key.starts_with('[')).then_some(key)
    }

    /// Checks `format_version`, then reads the whole file into `T`.
    fn parse<T: DeserializeOwned>(&self) -> Result<T, ConfigError> {
        let probe: VersionProbe = toml::from_str(self.text).map_err(|e| self.toml_error(&e))?;
        match probe.format_version {
            None => {
                return Err(self.error(
                    &(0..0),
                    format!("missing key `format_version` (must be {CONFIG_FORMAT_VERSION})"),
                ));
            }
            Some(version) if *version.get_ref() != CONFIG_FORMAT_VERSION => {
                return Err(self.error(
                    &version.span(),
                    format!(
                        "`format_version` {} is not supported; this build reads {CONFIG_FORMAT_VERSION}",
                        version.get_ref()
                    ),
                ));
            }
            Some(_) => {}
        }
        toml::from_str(self.text).map_err(|e| self.toml_error(&e))
    }

    /// A number in `min ..= max`.
    pub(crate) fn within(
        &self,
        value: &Spanned<f64>,
        key: &str,
        (min, max): (f64, f64),
        unit: &str,
    ) -> Result<f64, ConfigError> {
        let v = *value.get_ref();
        if v.is_finite() && v >= min && v <= max {
            Ok(v)
        } else {
            Err(self.error(
                &value.span(),
                format!("`{key}` is {v}{unit}; allowed: {min} to {max}{unit}"),
            ))
        }
    }

    /// A number above 0 and at most `max`.
    pub(crate) fn positive(
        &self,
        value: &Spanned<f64>,
        key: &str,
        max: f64,
        unit: &str,
    ) -> Result<f64, ConfigError> {
        let v = *value.get_ref();
        if v.is_finite() && v > 0.0 && v <= max {
            Ok(v)
        } else {
            Err(self.error(
                &value.span(),
                format!("`{key}` is {v}{unit}; allowed: above 0 and at most {max}{unit}"),
            ))
        }
    }

    /// A whole number in `min ..= max`.
    pub(crate) fn whole(
        &self,
        value: &Spanned<i64>,
        key: &str,
        (min, max): (u32, u32),
    ) -> Result<u32, ConfigError> {
        let v = *value.get_ref();
        u32::try_from(v)
            .ok()
            .filter(|v| (min..=max).contains(v))
            .ok_or_else(|| {
                self.error(
                    &value.span(),
                    format!("`{key}` is {v}; allowed: {min} to {max}"),
                )
            })
    }
}

/// The pads of a run: the setter, and the plate lying on a stock whose top is `stock_top`. A plate without a stock is
/// left out with one `plate_without_stock` warning.
#[must_use]
pub fn probes_of(
    machine_file: &str,
    config: &MachineConfig,
    stock_top: Option<Mm>,
) -> (Probes, Vec<WarningLine>) {
    let mut warnings = Vec::new();
    let plate = match (config.plate, stock_top) {
        (Some(plate), Some(top)) => Some(plate.on_stock(top)),
        (Some(_), None) => {
            warnings.push(WarningLine {
                code: WarningCode::PlateWithoutStock,
                text: format!(
                    "{machine_file}: the touch plate needs a stock to lie on; it is left out"
                ),
            });
            None
        }
        (None, _) => None,
    };
    (
        Probes {
            setter: config.setter,
            plate,
        },
        warnings,
    )
}

/// One `unknown_slot_tool` warning per magazine slot whose tool `tools` lacks; none for the built-in (empty) table.
#[must_use]
pub fn slot_warnings(machine_file: &str, changer: &Changer, tools: &ToolTable) -> Vec<WarningLine> {
    if tools.entries().len() == 0 {
        return Vec::new();
    }
    changer
        .slots()
        .iter()
        .filter(|slot| !tools.contains(slot.tool))
        .map(|slot| WarningLine {
            code: WarningCode::UnknownSlotTool,
            text: format!(
                "{machine_file}: slot {} holds tool {}, which the tool library does not contain",
                slot.slot, slot.tool.0
            ),
        })
        .collect()
}
