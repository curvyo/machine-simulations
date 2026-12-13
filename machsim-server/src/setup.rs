//! The configuration a run uses: the files named by flags or `Configure`, with the m585 flags on top (spec ed3f).
//!
//! Precedence (Frage yjr6, default A): flags, then files, then built-ins. The files are read here; parsing and
//! validation are `machsim_core::config`.

use std::path::{Path, PathBuf};

use machsim_core::changer::Changer;
use machsim_core::config::{
    ConfigError, JobFile, MachineConfig, Material, parse_job, parse_machine, parse_material,
    parse_tools, probes_of, slot_warnings,
};
use machsim_core::cut::ToolTable;
use machsim_core::job::{
    JobInfo, JobValues, Point, StockValues, effective_cell, origin_point, stock_outside_travel,
};
use machsim_core::playback::{HelloConfig, Playback};
use machsim_core::probe::{ContactModel, Probes};
use machsim_core::stock::{DEFAULT_CELL, Stock, StockBox, StockError, Tool};
use machsim_core::stream::{Available, ConfigNames, MaterialInfo, WarningCode, WarningLine};
use machsim_core::{Axis, FirmwareEvent, Machine, Mm, Program, Run, ToolNumber};

/// The four kinds of file, their folder and the flag that names one.
#[derive(Clone, Copy)]
enum Kind {
    Machine,
    Tools,
    Material,
    Job,
}

impl Kind {
    fn folder(self) -> &'static str {
        match self {
            Kind::Machine => "machines",
            Kind::Tools => "tools",
            Kind::Material => "materials",
            Kind::Job => "jobs",
        }
    }

    fn what(self) -> &'static str {
        match self {
            Kind::Machine => "machine",
            Kind::Tools => "tool library",
            Kind::Material => "material",
            Kind::Job => "job",
        }
    }
}

/// What the command line asks for: file names and the m585 overrides.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The configuration folder.
    pub dir: PathBuf,
    /// The files by name; `None` is the built-in one.
    pub names: ConfigNames,
    /// `--stock`.
    pub stock: Option<StockBox>,
    /// `--cell`.
    pub cell: Option<Mm>,
    /// `--no-stock`.
    pub no_stock: bool,
    /// `--tool` entries, in order.
    pub tools: Vec<(ToolNumber, Tool)>,
    /// The job's values when they were edited (`SetJob`, `NewJob`); without them `names.job` is read from its file.
    pub job: Option<JobValues>,
    /// The values of the named job as they are on disk, to tell whether the edited ones are unsaved.
    pub saved: Option<JobValues>,
}

/// Everything a playback needs from the configuration.
#[derive(Clone, Debug)]
pub struct Setup {
    pub machine: Machine,
    pub changer: Changer,
    pub tools: ToolTable,
    pub stock: Option<Stock>,
    pub hello: HelloConfig,
    /// The rule file text of the contact model, if the machine has a setter or a plate.
    pub rules: Option<String>,
    /// The job in force, defaults filled in.
    pub values: JobValues,
    /// The job as on disk, when it has a file.
    pub saved: Option<JobValues>,
    /// The configuration folder, to list and write jobs.
    pub dir: PathBuf,
}

/// The job a load starts from: a file just read, edited values, or nothing.
enum JobInput {
    File(String, JobFile),
    Values(JobValues),
    None,
}

impl JobInput {
    fn of(request: &Request) -> Result<JobInput, String> {
        match (&request.job, &request.names.job) {
            (Some(values), _) => Ok(JobInput::Values(values.clone())),
            (None, Some(name)) => {
                let (file, text) = read(&request.dir, Kind::Job, name)?;
                let parsed = parse_job(&file, &text).map_err(|e| e.to_string())?;
                Ok(JobInput::File(file, parsed))
            }
            (None, None) => Ok(JobInput::None),
        }
    }

    fn names(&self) -> Option<&JobValues> {
        match self {
            JobInput::File(_, file) => Some(&file.values),
            JobInput::Values(values) => Some(values),
            JobInput::None => None,
        }
    }

    /// An error in the job: in the file at `at` when the job comes from one, else a plain text.
    fn error(&self, at: impl Fn(&JobFile) -> Option<(usize, usize)>, message: &str) -> String {
        match self {
            JobInput::File(file, parsed) => {
                at(parsed).map_or(message.to_owned(), |(line, column)| {
                    ConfigError {
                        file: file.clone(),
                        line,
                        column,
                        message: message.to_owned(),
                    }
                    .to_string()
                })
            }
            _ => format!("job: {message}"),
        }
    }
}

impl Setup {
    /// Reads the named files and the job and applies the flags.
    ///
    /// Precedence: flags and explicit choices, then the job, then the files, then the built-ins.
    ///
    /// # Errors
    /// One line: a missing file (naming the folder and the names there are), a file error
    /// (`<file>:<line>:<column>: ...`), or a flag or job value that does not fit.
    pub fn load(request: &Request) -> Result<Setup, String> {
        let job = JobInput::of(request)?;
        let names = effective_names(request, &job);
        let (machine, changer, machine_file, mut probe_config) = machine_of(request, &names, &job)?;
        let mut tools = match &names.tools {
            None => ToolTable::new(),
            Some(name) => {
                let (file, text) = named(request, Kind::Tools, name, &job, |keys| keys.tools)?;
                parse_tools(&file, &text).map_err(|e| e.to_string())?.tools
            }
        };
        let material = match &names.material {
            None => None,
            Some(name) => {
                let (file, text) =
                    named(request, Kind::Material, name, &job, |keys| keys.material)?;
                Some(parse_material(&file, &text).map_err(|e| e.to_string())?)
            }
        };
        let blank = material
            .as_ref()
            .map_or_else(StockBox::default_box, |m| m.bounds);
        let wanted = match &job {
            JobInput::File(_, file) => file.clone().fill(&blank),
            JobInput::Values(values) => values.clone(),
            JobInput::None => JobValues::default(),
        };
        if let Some((_, config)) = &mut probe_config {
            place_pads(config, &wanted, &job)?;
        } else {
            reject_pads(&wanted, &job)?;
        }
        let mut warnings = match &machine_file {
            Some(file) if names.tools.is_some() => slot_warnings(file, &changer, &tools),
            _ => Vec::new(),
        };
        for (number, tool) in &request.tools {
            tools.insert(*number, *tool);
        }
        let (stock, stock_values) = stock(request, material.as_ref(), wanted.stock)?;
        let (probes, plate_warnings) = match &probe_config {
            Some((file, config)) => {
                probes_of(file, config, stock.as_ref().map(|s| s.bounds().top_z))
            }
            None => (Probes::default(), Vec::new()),
        };
        warnings.extend(plate_warnings);
        warnings.extend(travel_warning(&machine, stock.as_ref()));
        let rules = ContactModel::new(&machine, probes, &tools).map(|model| model.rules().text());
        let values = values_in_force(
            &names,
            wanted,
            stock_values,
            probe_config.as_ref().map(|(_, config)| config),
        );
        let (info, saved) = job_info(request, &job, &names, stock.as_ref(), &values);
        Ok(Setup {
            machine,
            changer,
            tools,
            stock,
            hello: HelloConfig {
                config: names,
                available: available(&request.dir),
                material: material.map(|material| MaterialInfo {
                    name: material.name,
                    color: material.color,
                }),
                warnings,
                probes,
                job: info,
            },
            rules,
            values,
            saved,
            dir: request.dir.clone(),
        })
    }

    /// A recorded run of `events` on this machine, paused at 0.
    ///
    /// # Errors
    /// A step on an axis the machine lacks.
    pub fn recorded(
        &self,
        events: &[FirmwareEvent],
        program: Option<&Program>,
    ) -> Result<Playback, String> {
        let run = Run::new(self.machine.clone(), events.to_vec())
            .map_err(|e| e.to_string())?
            .with_program(program.cloned());
        Ok(Playback::recorded(&run)
            .map_err(|e| e.to_string())?
            .with_cutting(self.stock.clone(), self.tools.clone())
            .with_changer(self.changer.clone())
            .with_config(self.hello.clone()))
    }

    /// The playback a client of a live run starts with.
    pub fn live(&self) -> Playback {
        Playback::live(self.machine.clone())
            .with_cutting(self.stock.clone(), self.tools.clone())
            .with_changer(self.changer.clone())
            .with_config(self.hello.clone())
    }
}

/// The job file `<dir>/jobs/<name>.toml`, read and checked.
///
/// # Errors
/// A missing file or a file error, as one line.
pub fn read_job(dir: &Path, name: &str) -> Result<JobFile, String> {
    let (file, text) = read(dir, Kind::Job, name)?;
    parse_job(&file, &text).map_err(|e| e.to_string())
}

/// The text of `<dir>/<folder>/<name>.toml` and the name errors carry.
fn read(dir: &Path, kind: Kind, name: &str) -> Result<(String, String), String> {
    let folder = dir.join(kind.folder());
    let path = folder.join(format!("{name}.toml"));
    let file = path.display().to_string();
    if !folder.is_dir() {
        return Err(format!(
            "{} `{name}`: the folder {} does not exist",
            kind.what(),
            folder.display()
        ));
    }
    if name.contains(['/', '\\']) || !path.is_file() {
        let found = stems(&folder);
        let found = if found.is_empty() {
            "none".to_owned()
        } else {
            found.join(", ")
        };
        return Err(format!(
            "{} `{name}`: there is no {name}.toml in {}; found: {found}",
            kind.what(),
            folder.display()
        ));
    }
    let text =
        std::fs::read_to_string(&path).map_err(|error| format!("{file}: cannot read: {error}"))?;
    Ok((file, text))
}

/// The `*.toml` file stems of `folder`, sorted; none for a missing folder.
fn stems(folder: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|e| e == "toml"))
        .filter_map(|path| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    out.sort();
    out
}

pub fn available(dir: &Path) -> Available {
    Available {
        machines: stems(&dir.join(Kind::Machine.folder())),
        tools: stems(&dir.join(Kind::Tools.folder())),
        materials: stems(&dir.join(Kind::Material.folder())),
        jobs: stems(&dir.join(Kind::Job.folder())),
    }
}

/// The job's values with everything filled in: the names in use, the stock, and the pads where they stand.
fn values_in_force(
    names: &ConfigNames,
    wanted: JobValues,
    stock: Option<StockValues>,
    pads: Option<&MachineConfig>,
) -> JobValues {
    JobValues {
        machine: names.machine.clone(),
        tools: names.tools.clone(),
        material: names.material.clone(),
        stock,
        anchor: wanted.anchor,
        plate: pads.and_then(|config| config.plate).map(|plate| Point {
            x: plate.x,
            y: plate.y,
        }),
        setter: pads.and_then(|config| config.setter).map(|setter| Point {
            x: setter.x,
            y: setter.y,
        }),
        start_tool: wanted.start_tool,
        confirm: wanted.confirm,
        mounts: wanted.mounts,
    }
}

/// What `Hello` says about the job, and the values the named job has on disk: a job read from its file is saved as it
/// is, edited values are unsaved unless they equal what was saved.
fn job_info(
    request: &Request,
    job: &JobInput,
    names: &ConfigNames,
    stock: Option<&Stock>,
    values: &JobValues,
) -> (JobInfo, Option<JobValues>) {
    let (saved, dirty) = match job {
        JobInput::File(..) => (Some(values.clone()), false),
        JobInput::Values(_) => (
            request.saved.clone(),
            request.saved.as_ref() != Some(values),
        ),
        JobInput::None => (None, false),
    };
    let info = JobInfo {
        name: names.job.clone(),
        dirty,
        cell: stock.map(Stock::cell),
        origin_point: stock.and_then(|stock| origin_point(values.anchor, &stock.bounds())),
        values: values.clone(),
    };
    (info, saved)
}

/// The names in use: an explicit choice (a flag or the client's), else the job's, else the built-in.
fn effective_names(request: &Request, job: &JobInput) -> ConfigNames {
    let from_job = job.names();
    let pick = |explicit: &Option<String>, job: fn(&JobValues) -> &Option<String>| {
        explicit
            .clone()
            .or_else(|| from_job.and_then(|values| job(values).clone()))
    };
    ConfigNames {
        machine: pick(&request.names.machine, |values| &values.machine),
        tools: pick(&request.names.tools, |values| &values.tools),
        material: pick(&request.names.material, |values| &values.material),
        job: request.names.job.clone(),
    }
}

/// The text of a file named by the job file: a missing one is reported at the key that names it.
fn named(
    request: &Request,
    kind: Kind,
    name: &str,
    job: &JobInput,
    key: fn(&machsim_core::config::JobKeys) -> Option<(usize, usize)>,
) -> Result<(String, String), String> {
    let explicit = match kind {
        Kind::Machine => request.names.machine.is_some(),
        Kind::Tools => request.names.tools.is_some(),
        Kind::Material => request.names.material.is_some(),
        Kind::Job => true,
    };
    read(&request.dir, kind, name).map_err(|message| {
        if explicit {
            message
        } else {
            job.error(|file| key(&file.keys), &message)
        }
    })
}

type MachineParts = (
    Machine,
    Changer,
    Option<String>,
    Option<(String, MachineConfig)>,
);

/// The machine of the names, with its changer and the file it came from.
fn machine_of(
    request: &Request,
    names: &ConfigNames,
    job: &JobInput,
) -> Result<MachineParts, String> {
    match &names.machine {
        None => Ok((Machine::generic_3axis(), Changer::default(), None, None)),
        Some(name) => {
            let (file, text) = named(request, Kind::Machine, name, job, |keys| keys.machine)?;
            let config = parse_machine(&file, &text).map_err(|e| e.to_string())?;
            Ok((
                config.machine.clone(),
                config.changer.clone(),
                Some(file.clone()),
                Some((file, config)),
            ))
        }
    }
}

/// Moves the plate and the setter to the job's positions; the job names a pad the machine lacks: an error.
fn place_pads(
    config: &mut MachineConfig,
    wanted: &JobValues,
    job: &JobInput,
) -> Result<(), String> {
    if let Some(at) = wanted.plate {
        let plate = config
            .plate
            .as_mut()
            .ok_or_else(|| missing_pad(job, "touch_plate", "touch plate"))?;
        (plate.x, plate.y) = (at.x, at.y);
    }
    if let Some(at) = wanted.setter {
        let setter = config
            .setter
            .as_mut()
            .ok_or_else(|| missing_pad(job, "tool_setter", "tool setter"))?;
        (setter.x, setter.y) = (at.x, at.y);
    }
    Ok(())
}

/// A machine without a machine file has no pads at all.
fn reject_pads(wanted: &JobValues, job: &JobInput) -> Result<(), String> {
    if wanted.plate.is_some() {
        return Err(missing_pad(job, "touch_plate", "touch plate"));
    }
    if wanted.setter.is_some() {
        return Err(missing_pad(job, "tool_setter", "tool setter"));
    }
    Ok(())
}

fn missing_pad(job: &JobInput, table: &str, what: &str) -> String {
    let message = format!("`[{table}]`: the machine has no {what}");
    match table {
        "touch_plate" => job.error(|file| file.keys.touch_plate, &message),
        _ => job.error(|file| file.keys.tool_setter, &message),
    }
}

/// One `stock_outside_travel` warning when the stock's footprint leaves the travel.
fn travel_warning(machine: &Machine, stock: Option<&Stock>) -> Option<WarningLine> {
    let bounds = stock?.bounds();
    let travel = |index: u8| {
        machine
            .axis(Axis(index))
            .map(|axis| (axis.travel_min, axis.travel_max))
    };
    let axes = stock_outside_travel(&bounds, travel(0)?, travel(1)?);
    (!axes.is_empty()).then(|| WarningLine {
        code: WarningCode::StockOutsideTravel,
        text: format!(
            "the stock lies outside the travel along {}",
            axes.join(" and ")
        ),
    })
}

/// The stock and its job values: `--no-stock`, else the flags' box and cell over the job's over the material's over
/// the default (Frage zfyz). A job's block gets a coarser cell when its grid would be too large.
fn stock(
    request: &Request,
    material: Option<&Material>,
    job: Option<StockValues>,
) -> Result<(Option<Stock>, Option<StockValues>), String> {
    if request.no_stock {
        return Ok((None, None));
    }
    let blank_cell = material.map_or(DEFAULT_CELL, |m| m.cell);
    let (bounds, values, cell) = match (request.stock, job) {
        (Some(bounds), _) => (bounds, StockValues::from_box(&bounds), blank_cell),
        (None, Some(values)) => {
            let bounds = values.to_box();
            (
                bounds,
                values,
                effective_cell(&bounds, blank_cell).map_err(|e| format!("job: {e}"))?,
            )
        }
        (None, None) => {
            let bounds = material.map_or_else(StockBox::default_box, |m| m.bounds);
            (bounds, StockValues::from_box(&bounds), blank_cell)
        }
    };
    let cell = request.cell.unwrap_or(cell);
    Stock::new(bounds, cell)
        .map(|stock| (Some(stock), Some(values)))
        .map_err(|error| {
            let flag = match error {
                StockError::Cell(_) => "--cell",
                StockError::TooManyCells { .. } => "--stock and --cell",
                _ if request.stock.is_some() => "--stock",
                _ => "job stock",
            };
            format!("{flag}: {error}")
        })
}
