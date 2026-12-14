//! The setup of a run: the files and the scenario the flags name, as the rule text, the lines sent first and the machine.
//!
//! Precedence (spec kthx): flags, then the scenario's job, then the files, then the built-ins. The lines sent before a
//! sender can connect are the scenario's settings, the job's start lines, then `--setup`.

use std::path::Path;

use anyhow::{Result, bail};
use machsim_core::Machine;
use machsim_core::config::{
    ConfigError, JobFile, MachineConfig, Scenario, parse_job, parse_machine, parse_material,
    parse_scenario, parse_tools, probes_of,
};
use machsim_core::cut::ToolTable;
use machsim_core::job::{JobValues, origin_point, start_lines};
use machsim_core::probe::ContactModel;
use machsim_core::stock::StockBox;

use crate::args::Run;

/// What the files and the scenario of a run come to.
pub struct Plan {
    /// The contact rules (`-P`), if the machine has a tool setter or a touch plate.
    pub rules: Option<String>,
    /// The lines the firmware gets before any sender connects, each to be answered `ok`.
    pub setup: Vec<String>,
    /// The scenario's settings with their place in the file, to name the one the firmware rejects.
    pub settings: Vec<(String, (usize, usize))>,
    /// The machine the events run on.
    pub machine: Machine,
    /// The scenario path as given.
    pub scenario: Option<String>,
    /// The job's name.
    pub job: Option<String>,
}

/// The plan of `run`. An unknown name or an invalid file is an error (`<file>:<line>:<column>: <message>` for the latter).
pub fn plan_of(run: &Run) -> Result<Plan> {
    let scenario = run.scenario.as_deref().map(read_scenario).transpose()?;
    let job = match scenario
        .as_ref()
        .and_then(|(file, s)| Some((file, s.job.as_ref()?)))
    {
        Some((file, (name, at))) => Some(read_job(&run.config, file, name, *at)?),
        None => None,
    };
    let (machine_name, tools_name, material_name) =
        pick_names(run, job.as_ref().map(|(_, job)| &job.values));
    let mut files = read_files(run, (&machine_name, &tools_name, &material_name))?;
    let values = job.as_ref().map(|(_, job)| job.clone().fill(&files.blank));
    if let Some((job_file, job)) = &job {
        place_pads(
            files.config.as_mut().map(|(_, c)| c),
            values.as_ref(),
            job_file,
            job,
        )?;
    }
    let stock = values
        .as_ref()
        .and_then(|values| values.stock)
        .map_or(files.blank, |stock| stock.to_box());
    let scenario = scenario.map(|(_, scenario)| scenario);
    let setup = setup_lines(run, scenario.as_ref(), values.as_ref(), &stock);
    let rules = files.config.as_ref().and_then(|(file, config)| {
        let (probes, _warnings) = probes_of(file, config, Some(stock.top_z));
        ContactModel::new(&config.machine, probes, &files.tools).map(|model| model.rules().text())
    });
    Ok(Plan {
        rules,
        setup,
        settings: scenario
            .as_ref()
            .map(|scenario| scenario.settings.clone())
            .unwrap_or_default(),
        machine: files
            .config
            .map_or_else(Machine::generic_3axis, |(_, config)| config.machine),
        scenario: run.scenario.as_ref().map(|path| path.display().to_string()),
        job: scenario.and_then(|scenario| scenario.job.map(|(name, _)| name)),
    })
}

/// The machine, tool library and material names: the flag, else the job's, else none (then the built-ins apply).
fn pick_names(
    run: &Run,
    job_values: Option<&JobValues>,
) -> (Option<String>, Option<String>, Option<String>) {
    let pick = |flag: &Option<String>, of_job: fn(&JobValues) -> &Option<String>| {
        flag.clone()
            .or_else(|| job_values.and_then(|values| of_job(values).clone()))
    };
    (
        pick(&run.machine, |v| &v.machine),
        pick(&run.tools, |v| &v.tools),
        pick(&run.material, |v| &v.material),
    )
}

/// The config files the names point to, or the built-ins.
struct Files {
    /// The machine with the name errors carry for its file.
    config: Option<(String, MachineConfig)>,
    tools: ToolTable,
    blank: StockBox,
}

fn read_files(
    run: &Run,
    (machine, tools, material): (&Option<String>, &Option<String>, &Option<String>),
) -> Result<Files> {
    let config = match machine {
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
    let blank = match material {
        Some(name) => {
            let (file, text) = read(&run.config, "materials", "material", name)?;
            parse_material(&file, &text)?.bounds
        }
        None => StockBox::default_box(),
    };
    Ok(Files {
        config,
        tools,
        blank,
    })
}

/// The lines the firmware gets first: the scenario's settings, the job's start lines, then `--setup`.
fn setup_lines(
    run: &Run,
    scenario: Option<&Scenario>,
    values: Option<&JobValues>,
    stock: &StockBox,
) -> Vec<String> {
    let mut setup: Vec<String> = scenario
        .map(|scenario| {
            scenario
                .settings
                .iter()
                .map(|(line, _)| line.clone())
                .collect()
        })
        .unwrap_or_default();
    if let Some(values) = values {
        setup.extend(start_lines(values, origin_point(values.anchor, stock)));
    }
    setup.extend(run.setup.iter().cloned());
    setup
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
fn place_pads(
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
fn read(dir: &Path, folder: &str, what: &str, name: &str) -> Result<(String, String)> {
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
