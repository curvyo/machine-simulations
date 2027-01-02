//! The setup of a tool change of a run (spec zr2q): the core's own `$341` mode in force, what the machine file must say for it,
//! and the lines that follow the settings (the setter's G59.3, or the parameters a macro changer reads).

use anyhow::Result;
use machsim_core::config::{MachineConfig, Scenario};
use machsim_core::tool_change::{Refusal, macro_setup, mode_of, setup_line};

use crate::args::{Controller, Run};

/// The effective `$341` of a run and the lines that follow the settings: the one for G59.3 when the mode goes to the setter, or
/// the parameters of a macro changer.
pub(super) struct ToolChange {
    pub(super) mode: u8,
    pub(super) lines: Vec<String>,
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
            lines: Vec::new(),
        });
    }
    let found = mode_of(lines.iter().map(String::as_str)).map(|(mode, _)| mode);
    let refused = |refusal: Refusal| anyhow::anyhow!("{}: {refusal}", origin(run, scenario, db));
    // A machine with a macro never selects a mode: the firmware refuses `$341` there (`error:53`).
    if let Some(lines) = macro_setup(config, found).map_err(refused)? {
        return Ok(ToolChange { mode: 0, lines });
    }
    let mode = found.unwrap_or(0);
    match setup_line(config, mode) {
        Ok(line) => Ok(ToolChange {
            mode,
            lines: line.into_iter().collect(),
        }),
        Err(refusal) => Err(refused(refusal)),
    }
}
