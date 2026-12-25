//! The files a run names (machine, tools, material, scenario, job), each read and checked; an error carries the file's own
//! name as `<file>:<line>:<column>: <message>`.

use std::path::Path;

use anyhow::{Result, bail};
use machsim_core::Machine;
use machsim_core::catalog::{Catalog, ControllerName, db_id};
use machsim_core::config::{
    ConfigError, JobFile, MachineConfig, Scenario, parse_job, parse_machine, parse_material,
    parse_scenario, parse_tools,
};
use machsim_core::cut::ToolTable;
use machsim_core::job::JobValues;
use machsim_core::stock::StockBox;

use crate::args::Run;

/// The scenario file of `run` and the job it names, both read and checked.
pub(super) type Inputs = (Option<(String, Scenario)>, Option<(String, JobFile)>);

pub(super) fn scenario_and_job(run: &Run) -> Result<Inputs> {
    let scenario = run.scenario.as_deref().map(read_scenario).transpose()?;
    let job = match scenario
        .as_ref()
        .and_then(|(file, s)| Some((file, s.job.as_ref()?)))
    {
        Some((file, (name, at))) => Some(read_job(&run.config, file, name, *at)?),
        None => None,
    };
    Ok((scenario, job))
}

/// The config files the names point to, or the built-ins.
pub(super) struct Files {
    /// The machine with the name errors carry for its file.
    pub(super) config: Option<(String, MachineConfig)>,
    /// A machine of the database: its name, controller and setup lines.
    pub(super) db: Option<(String, ControllerName, Vec<String>)>,
    pub(super) tools: ToolTable,
    pub(super) blank: StockBox,
    pub(super) material: Option<machsim_core::config::Material>,
}

pub(super) fn read_files(
    run: &Run,
    (machine, tools, material): (&Option<String>, &Option<String>, &Option<String>),
) -> Result<Files> {
    let mut db = None;
    let config = match machine {
        Some(name) if db_id(name).is_some() => {
            let id = db_id(name).unwrap_or_default();
            let mapped = Catalog::load()?.resolve(id)?;
            let full = format!("{}{}", machsim_core::catalog::PREFIX, mapped.id);
            db = Some((
                full.clone(),
                mapped.controller.clone(),
                mapped.setup_lines(),
            ));
            Some((full, mapped.config))
        }
        Some(name) => {
            let (file, text) = read(&run.config, "machines", "machine", name)?;
            Some((file.clone(), parse_machine(&file, &text)?))
        }
        None => None,
    };
    let tools = match tools {
        Some(name) => {
            let (file, text) = read(&run.config, "tools", "tool library", name)?;
            parse_tools(&file, &text)?.tools
        }
        None => ToolTable::new(),
    };
    // A mill's blank without `top_z` lies on its table (spec mr92 part B); the built-in machine's table is the default's.
    let table_top = config.as_ref().map_or_else(
        || Machine::generic_3axis().table().top_z,
        |(_, config)| config.machine.table().top_z,
    );
    let (blank, material) = match material {
        Some(name) => {
            let (file, text) = read(&run.config, "materials", "material", name)?;
            let parsed = parse_material(&file, &text)?;
            (parsed.blank_on(table_top), Some(parsed))
        }
        None => (
            table_top.map_or(StockBox::default_box(), |top| {
                StockBox::default_box().resting_on(top)
            }),
            None,
        ),
    };
    Ok(Files {
        config,
        db,
        tools,
        blank,
        material,
    })
}

/// The scenario file `path` as the name errors carry it, and its values.
fn read_scenario(path: &Path) -> Result<(String, Scenario)> {
    let file = path.display().to_string();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => bail!("{file}: cannot read the scenario: {error}"),
    };
    Ok((file.clone(), parse_scenario(&file, &text)?))
}

/// The job `name` of the scenario `file`; a job that does not exist is reported at the scenario's `job`.
fn read_job(
    config: &Path,
    file: &str,
    name: &str,
    (line, column): (usize, usize),
) -> Result<(String, JobFile)> {
    match read(config, "jobs", "job", name) {
        Ok((job_file, text)) => Ok((job_file.clone(), parse_job(&job_file, &text)?)),
        Err(error) => Err(ConfigError {
            file: file.to_owned(),
            line,
            column,
            message: format!("`job`: {error}"),
        }
        .into()),
    }
}

/// Moves the plate and the setter to the job's positions; a pad the machine lacks is reported at the job's table.
pub(super) fn place_pads(
    config: Option<&mut MachineConfig>,
    values: Option<&JobValues>,
    job_file: &str,
    job: &JobFile,
) -> Result<()> {
    let Some(values) = values else {
        return Ok(());
    };
    let Some(config) = config else {
        if values.plate.is_none() && values.setter.is_none() {
            return Ok(());
        }
        let (table, what, at) = if values.plate.is_some() {
            ("touch_plate", "touch plate", job.keys.touch_plate)
        } else {
            ("tool_setter", "tool setter", job.keys.tool_setter)
        };
        return Err(pad_error(job_file, table, what, at));
    };
    config
        .place_pads(values.plate, values.setter)
        .map_err(|pad| match pad {
            machsim_core::config::Pad::TouchPlate => {
                pad_error(job_file, "touch_plate", "touch plate", job.keys.touch_plate)
            }
            machsim_core::config::Pad::ToolSetter => {
                pad_error(job_file, "tool_setter", "tool setter", job.keys.tool_setter)
            }
        })
}

fn pad_error(file: &str, table: &str, what: &str, at: Option<(usize, usize)>) -> anyhow::Error {
    let (line, column) = at.unwrap_or((1, 1));
    ConfigError {
        file: file.to_owned(),
        line,
        column,
        message: format!("`[{table}]`: the machine has no {what}"),
    }
    .into()
}

/// The text of `<dir>/<folder>/<name>.toml` and the name errors carry.
pub(super) fn read(dir: &Path, folder: &str, what: &str, name: &str) -> Result<(String, String)> {
    let path = dir.join(folder).join(format!("{name}.toml"));
    if name.contains(['/', '\\']) || !path.is_file() {
        bail!(
            "{what} `{name}`: there is no {name}.toml in {}",
            dir.join(folder).display()
        );
    }
    let file = path.display().to_string();
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok((file, text)),
        Err(error) => bail!("{file}: cannot read: {error}"),
    }
}
