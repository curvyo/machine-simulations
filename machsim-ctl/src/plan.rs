//! The setup of a run: the files and the scenario the flags name, as the rule text, the lines sent first and the machine.
//!
//! Precedence (spec kthx): flags, then the scenario's job, then the files, then the built-ins. The lines sent before a
//! sender can connect are the scenario's settings, the job's start lines, then `--setup`.

use std::path::Path;

use anyhow::{Result, bail};
use machsim_core::Machine;
use machsim_core::catalog::{Catalog, ControllerName, db_id};
use machsim_core::config::{
    ConfigError, JobFile, MachineConfig, Scenario, ToolsNames, memory_key, memory_path, parse_job,
    parse_machine, parse_machine_tools, parse_material, parse_scenario, parse_tools, probes_of,
    resolve_tools,
};
use machsim_core::cut::ToolTable;
use machsim_core::dose::LaserSheet;
use machsim_core::job::{JobValues, origin_point, start_lines};
use machsim_core::probe::ContactModel;
use machsim_core::stock::StockBox;

use crate::args::{Controller, Run};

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
    /// The machine of the database the run uses, with the lines it sends first (spec 95sn).
    pub db: Option<DbMachine>,
    /// A laser's sheet with the material's `[laser]` (spec qrdr part C); the dump's meter uses it.
    pub sheet: Option<LaserSheet>,
    /// The tool library of the run (the dump's `tool_in_table` needs the gauge lengths).
    pub tools: ToolTable,
}

/// A machine from the machine database.
pub struct DbMachine {
    /// `db:<id>`.
    pub name: String,
    /// The twelve derived lines with the entry's own settings in place.
    pub lines: Vec<String>,
}

/// The plan of `run`. An unknown name or an invalid file is an error (`<file>:<line>:<column>: <message>` for the latter).
pub fn plan_of(run: &Run) -> Result<Plan> {
    let (scenario, job) = scenario_and_job(run)?;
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
    let sheet = sheet_of(
        files.config.as_ref().map(|(_, config)| &config.machine),
        files.material.as_ref(),
        material_name.as_deref(),
        &stock,
    )?;
    let db = files.db.take();
    if let Some((name, controller, _)) = &db
        && run.controller != Controller::Grblhal
    {
        bail!(
            "{name} runs on grblhal (controller {}), not {}",
            controller.as_str(),
            run.controller.name()
        );
    }
    let db_lines = db
        .as_ref()
        .map_or_else(Vec::new, |(_, _, lines)| lines.clone());
    let mut setup = db_lines;
    if db.is_none() {
        setup.extend(homing_off(
            run,
            files.config.as_ref().map(|(_, config)| &config.machine),
        ));
        setup.extend(laser_lines(
            run,
            files.config.as_ref().map(|(_, config)| &config.machine),
        ));
    }
    setup.extend(setup_lines(run, scenario.as_ref(), values.as_ref(), &stock));
    let rules = files.config.as_ref().and_then(|(file, config)| {
        let (probes, _warnings) = probes_of(file, config, Some(stock.top_z));
        ContactModel::new(&config.machine, probes, &files.tools).map(|model| model.rules().text())
    });
    Ok(Plan {
        rules,
        setup,
        settings: scenario
            .as_ref()
            .map_or_else(Vec::new, |scenario| scenario.settings.clone()),
        machine: files
            .config
            .map_or_else(Machine::generic_3axis, |(_, config)| config.machine),
        scenario: run.scenario.as_ref().map(|path| path.display().to_string()),
        job: scenario.and_then(|scenario| scenario.job.map(|(name, _)| name)),
        db: db.map(|(name, _, lines)| DbMachine { name, lines }),
        sheet,
        tools: files.tools,
    })
}

/// The scenario file of `run` and the job it names, both read and checked.
type Inputs = (Option<(String, Scenario)>, Option<(String, JobFile)>);

fn scenario_and_job(run: &Run) -> Result<Inputs> {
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

/// The tool library `run` uses: the flag, the job's, the machine's memory (the name `--print-scenario` writes).
///
/// # Errors
/// The scenario or its job cannot be read.
pub fn tools_in_force(run: &Run) -> Result<Option<String>> {
    let (_, job) = scenario_and_job(run)?;
    Ok(pick_names(run, job.as_ref().map(|(_, job)| &job.values)).1)
}

/// A laser's sheet; a laser run with a material that has no `[laser]` is an error naming the material.
fn sheet_of(
    machine: Option<&Machine>,
    material: Option<&machsim_core::config::Material>,
    name: Option<&str>,
    stock: &StockBox,
) -> Result<Option<LaserSheet>> {
    if machine.and_then(Machine::laser).is_none() {
        return Ok(None);
    }
    let Some(material) = material else {
        return Ok(None);
    };
    let Some(laser) = &material.laser else {
        bail!(
            "material `{}` has no `[laser]` table; a laser run needs one (kerf, mark, dark, mark_color)",
            name.unwrap_or(&material.name)
        );
    };
    Ok(Some(LaserSheet::new(
        *stock,
        material.cell,
        laser.clone(),
        &material.color,
    )))
}

/// `$22=0` for a grblHAL run on a machine without home switches (spec anjs part A1, Frage 8jfp): the built-in machine, or a
/// machine file without switch keys. The firmware then refuses `$H` itself.
fn homing_off(run: &Run, machine: Option<&Machine>) -> Option<String> {
    if run.controller != Controller::Grblhal {
        return None;
    }
    match machine {
        Some(machine) => machsim_core::catalog::homing_off_line(machine),
        None => Some(machsim_core::catalog::HOMING_OFF_LINE.to_owned()),
    }
}

/// The `$` lines of a machine file's laser; they go to grblHAL only (spec qrdr, Setup lines).
fn laser_lines(run: &Run, machine: Option<&Machine>) -> Vec<String> {
    match machine.and_then(Machine::laser) {
        Some(laser) if run.controller == Controller::Grblhal => laser.setup_lines(),
        _ => Vec::new(),
    }
}

/// The machine, tool library and material names: the flag, else the job's, else none (then the built-ins apply). A library no
/// flag or job names is the one the machine remembers (spec a9j7 criterion 26: the same function as `machsim-server`).
fn pick_names(
    run: &Run,
    job_values: Option<&JobValues>,
) -> (Option<String>, Option<String>, Option<String>) {
    let pick = |flag: &Option<String>, of_job: fn(&JobValues) -> &Option<String>| {
        flag.clone()
            .or_else(|| job_values.and_then(|values| of_job(values).clone()))
    };
    let machine = pick(&run.machine, |v| &v.machine);
    let remembered = remembered_tools(&run.config, machine.as_deref());
    let tools = resolve_tools(&ToolsNames {
        flag: run.tools.as_deref(),
        job: job_values.and_then(|values| values.tools.as_deref()),
        memory: remembered.as_deref(),
        ..ToolsNames::default()
    })
    .map(|(name, _)| name);
    (machine, tools, pick(&run.material, |v| &v.material))
}

/// The library the memory file of `machine` names, when the file is valid and the library exists; a broken file or a missing
/// library is no memory (the server warns about it; `machsim-ctl` writes nothing).
fn remembered_tools(config: &Path, machine: Option<&str>) -> Option<String> {
    let key = memory_key(machine)?;
    let path = config.join(memory_path(&key));
    let text = std::fs::read_to_string(&path).ok()?;
    let memory = parse_machine_tools(&path.display().to_string(), &text).ok()?;
    config
        .join("tools")
        .join(format!("{}.toml", memory.tools))
        .is_file()
        .then_some(memory.tools)
}

/// The config files the names point to, or the built-ins.
struct Files {
    /// The machine with the name errors carry for its file.
    config: Option<(String, MachineConfig)>,
    /// A machine of the database: its name, controller and setup lines.
    db: Option<(String, ControllerName, Vec<String>)>,
    tools: ToolTable,
    blank: StockBox,
    material: Option<machsim_core::config::Material>,
}

fn read_files(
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

/// The lines the firmware gets first: the scenario's settings, the job's start lines, then `--setup`.
fn setup_lines(
    run: &Run,
    scenario: Option<&Scenario>,
    values: Option<&JobValues>,
    stock: &StockBox,
) -> Vec<String> {
    let mut setup: Vec<String> = scenario.map_or_else(Vec::new, |scenario| {
        scenario
            .settings
            .iter()
            .map(|(line, _)| line.clone())
            .collect()
    });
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::{Command, parse};

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn plan(extra: &[&str]) -> Result<Plan> {
        let config = root().join("config");
        let mut args = vec![
            "run".to_owned(),
            "--events".to_owned(),
            "unused.txt".to_owned(),
            "--config".to_owned(),
            config.display().to_string(),
        ];
        args.extend(extra.iter().map(|arg| (*arg).to_owned()));
        let Ok(Command::Run(run)) = parse(args.into_iter()) else {
            panic!("arguments of the test do not parse");
        };
        plan_of(&run)
    }

    fn scenario(name: &str) -> String {
        root()
            .join("tests/fixtures/scenarios")
            .join(name)
            .display()
            .to_string()
    }

    /// A scenario file of the test, written under the target folder.
    fn written(name: &str, text: &str) -> String {
        let dir = root().join("target/tmp/plan-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path.display().to_string()
    }

    #[test]
    fn criterion_5_the_rules_of_a_scenario_job_are_those_of_the_job() {
        // The two lines hzak criterion 26 gives for `probe-demo` (plate at X 80 Y 40, setter at X 250 Y 150).
        let plan = plan(&["--scenario", &scenario("settings.toml")]).unwrap();
        let rules = plan.rules.expect("probe-demo has pads");
        let lines: Vec<&str> = rules.lines().collect();
        assert_eq!(lines[0], "machsim-probe 1");
        assert!(
            lines.contains(&"box 1 16250 6250 23750 13750 -2500"),
            "{rules}"
        );
        assert!(
            lines.contains(&"disc 1 62500 37500 1250 1250 -7500"),
            "{rules}"
        );
        assert_eq!(plan.job.as_deref(), Some("probe-demo"));
    }

    #[test]
    fn criterion_4_the_machine_flag_wins_over_the_machine_of_the_scenarios_job() {
        let sign = written("sign.toml", "format_version = 1\njob = \"pine-sign\"\n");
        let own = plan(&["--scenario", &sign]).unwrap();
        assert_eq!(own.rules, None, "the hobby router has no pads");
        let flagged = plan(&["--scenario", &sign, "--machine", "probe-router"]).unwrap();
        let rules = flagged.rules.expect("the probe router has pads");
        assert!(rules.starts_with("machsim-probe 1\n"), "{rules}");
    }

    #[test]
    fn criterion_4_setup_lines_follow_scenario_job_then_flag() {
        let plan = plan(&[
            "--scenario",
            &scenario("settings.toml"),
            "--setup",
            "$110=4000",
        ])
        .unwrap();
        // `$22=0` is the built-in machine's own line (no home switches); the scenario's follow.
        let first: Vec<&str> = plan.setup.iter().map(String::as_str).take(4).collect();
        assert_eq!(first, ["$22=0", "$110=5000", "$111=4000", "$112=3000"]);
        assert_eq!(plan.setup.last().map(String::as_str), Some("$110=4000"));
    }

    /// Spec anjs part A1, Frage 8jfp: a machine without home switches has homing off in the firmware's own settings.
    #[test]
    fn a_machine_without_switches_gets_homing_off_first_on_grblhal_only() {
        let built_in = plan(&[]).unwrap();
        assert_eq!(built_in.setup.first().map(String::as_str), Some("$22=0"));
        let file = plan(&["--machine", "hobby-router"]).unwrap();
        assert_eq!(file.setup.first().map(String::as_str), Some("$22=0"));
        let switches = plan(&["--machine", "limits-router"]).unwrap();
        assert!(
            switches.setup.iter().all(|line| line != "$22=0"),
            "{:?}",
            switches.setup
        );
        let other = plan(&["--controller", "fluidnc"]).unwrap();
        assert!(
            other.setup.iter().all(|line| line != "$22=0"),
            "{:?}",
            other.setup
        );
    }

    #[test]
    fn a_laser_machine_gets_its_dollar_lines_on_grblhal_only() {
        let grbl = plan(&["--machine", "diode-laser-10w"]).unwrap();
        assert!(
            grbl.setup.iter().any(|line| line == "$32=1"),
            "{:?}",
            grbl.setup
        );
        for controller in ["fluidnc", "linuxcnc"] {
            let other =
                plan(&["--machine", "diode-laser-10w", "--controller", controller]).unwrap();
            assert!(
                other.setup.iter().all(|line| !line.starts_with('$')),
                "{controller}: {:?}",
                other.setup
            );
        }
    }
}
