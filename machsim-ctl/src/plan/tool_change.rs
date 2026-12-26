//! The setup of the core's own tool change (`$341` 1 to 3, spec zr2q) of a run: the mode in force, what the machine file
//! must say for it, and the line that gives the firmware G59.3.

use anyhow::{Result, bail};
use machsim_core::config::{MachineConfig, Scenario};
use machsim_core::tool_change::{mode_of, setup_line};

use crate::args::{Controller, Run};

/// The effective `$341` of a run and the line for G59.3 (`None` when the mode does not go to the setter).
pub(super) struct ToolChange {
    pub(super) mode: u8,
    pub(super) line: Option<String>,
}

/// Where the setting that chose the mode stands: `<scenario>:<line>:<column>` for a scenario's `settings`, `--setup <line>` for
/// the flag, the machine's own name for a database machine's lines.
fn origin(run: &Run, scenario: Option<&Scenario>, db: Option<(&str, &[String])>) -> String {
    if let Some((_, index)) = mode_of(run.setup.iter().map(String::as_str)) {
        return format!("--setup {}", run.setup[index]);
    }
    if let (Some(scenario), Some(path)) = (scenario, &run.scenario)
        && let Some((_, index)) = mode_of(scenario.settings.iter().map(|(line, _)| line.as_str()))
    {
        let (row, column) = scenario.settings[index].1;
        return format!("{}:{row}:{column}", path.display());
    }
    db.map_or_else(|| "the setup".to_owned(), |(name, _)| name.to_owned())
}

/// The mode the lines of the run select (the last `$341=` among `lines`, the order they are sent in) and what the machine
/// file needs for it.
///
/// # Errors
/// `<where>: <what is missing>`, where the setting that chose the mode stands.
pub(super) fn of(
    run: &Run,
    scenario: Option<&Scenario>,
    config: Option<&MachineConfig>,
    db: Option<(&str, &[String])>,
    lines: &[String],
) -> Result<ToolChange> {
    // `$341` is grblHAL's setting; the other firmwares take no such line.
    if run.controller != Controller::Grblhal {
        return Ok(ToolChange {
            mode: 0,
            line: None,
        });
    }
    let mode = mode_of(lines.iter().map(String::as_str)).map_or(0, |(mode, _)| mode);
    match setup_line(config, mode) {
        Ok(line) => Ok(ToolChange { mode, line }),
        Err(refusal) => bail!("{}: {refusal}", origin(run, scenario, db)),
    }
}
