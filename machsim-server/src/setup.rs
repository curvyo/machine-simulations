//! The configuration a run uses: the files named by flags or `Configure`, with the m585 flags on top (spec ed3f).
//!
//! Precedence (Frage yjr6, default A): flags, then files, then built-ins. The files are read here; parsing and
//! validation are `machsim_core::config`.

use std::path::PathBuf;

use crate::args::Controller;
use crate::files::{Kind, available, programs, read};
use crate::library::{LibraryState, LibraryWork};
use crate::setup_db::{DbMachine, db_machine};
use crate::setup_memory::adopt;
use crate::setup_stock::{sheet_of, stock, table_warning, travel_warning};
use machsim_core::catalog::{MachineFacts, db_id};
use machsim_core::changer::{Changer, Slot};
use machsim_core::config::{
    ConfigError, JobFile, MachineConfig, Material, Pad, check_library, parse_job, parse_machine,
    parse_material, parse_tools, probes_of, slot_warnings, table_of,
};
use machsim_core::cut::ToolTable;
use machsim_core::dose::LaserSheet;
use machsim_core::job::{JobInfo, JobValues, Point, StockValues, origin_point};
use machsim_core::mount::ToolPlan;
use machsim_core::playback::{HelloConfig, Playback};
use machsim_core::probe::{ContactModel, Probes};
use machsim_core::stock::{Stock, StockBox, Tool};
use machsim_core::stream::{ConfigNames, MaterialInfo, RunInfo, WarningCode, WarningLine};
use machsim_core::{FirmwareEvent, Machine, Mm, Program, Run, ToolNumber};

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
    /// What the run was opened with, as `Hello.run` tells it (spec s9ke part B).
    pub run: Option<RunInfo>,
    /// The `--firmware` of the server and the controller it is for; the lookup of `Hello.controllers` uses it.
    pub firmware: Option<(Controller, PathBuf)>,
    /// The time factor the run has (1 real time, 0 as fast as possible); `SaveSetup` writes it as the scenario's `speed`.
    pub speed: f64,
    /// The lines sent to the firmware after `$341=0` and before the job's start lines: the scenario's `settings` and
    /// `--setup` (spec 2vw2, part C).
    pub setup: Vec<String>,
    /// The tool library as the customer edited it (`SetTools`, `NewTools`); without it the file named by `names.tools` is read
    /// (spec a9j7). `Configure`, `Reload`, `Open` and `NewJob` drop it.
    pub library: Option<LibraryWork>,
    /// The library came from `--tools` or the scenario file: a machine's memory never replaces it (spec a9j7 criterion 26).
    pub tools_pinned: bool,
    /// The magazine's assignment as the customer edited it (`SetSlots`), laid over the machine file's slots; without it the
    /// machine's memory decides (spec a9j7 part C). `Configure`, `Reload`, `Open` and `NewJob` drop it.
    pub slots: Option<Vec<Slot>>,
}

/// The `Hello` warning of a catalog machine whose assumed switches were left out for the controller `label` (one that
/// simulates none).
#[must_use]
pub fn switches_not_simulated(label: &str) -> String {
    format!("Switches are simulated with grblHAL only: {label} runs this machine without them")
}

/// The `Hello` warning for a catalog machine whose assumed switches were left out, naming the controller that runs it.
fn switches_warning(
    db: Option<&(MachineFacts, DbMachine)>,
    request: &Request,
) -> Option<WarningLine> {
    let label = request
        .run
        .as_ref()
        .and_then(|run| run.controller)
        .map_or("The controller", machsim_core::stream::ControllerId::label);
    db.filter(|(_, db)| db.switches_dropped)
        .map(|_| WarningLine {
            code: WarningCode::SwitchesNotSimulated,
            text: switches_not_simulated(label),
        })
}

/// The warning for a laser sheet whose dose cell is coarser than the material's kerf.
fn coarse_cell_warning(sheet: Option<&LaserSheet>) -> Option<WarningLine> {
    let sheet = sheet.filter(|sheet| sheet.cell_coarser_than_kerf())?;
    Some(WarningLine {
        code: WarningCode::CellCoarserThanKerf,
        text: format!(
            "the dose cell {} mm is coarser than the material's kerf {} mm: thin lines average down",
            sheet.cell().0,
            sheet.laser().kerf.0
        ),
    })
}

/// The warnings about where the machine and the stock stand: assumed switches, the travel, the table.
fn site_warnings(
    request: &Request,
    machine: &Machine,
    stock: Option<&Stock>,
    db: Option<&(MachineFacts, DbMachine)>,
) -> Vec<WarningLine> {
    let mut warnings: Vec<WarningLine> = switches_warning(db, request).into_iter().collect();
    warnings.extend(travel_warning(machine, stock));
    warnings.extend(table_warning(machine, stock));
    warnings
}

/// Everything a playback needs from the configuration.
#[derive(Clone, Debug)]
pub struct Setup {
    pub machine: Machine,
    pub changer: Changer,
    pub tools: ToolTable,
    pub stock: Option<Stock>,
    /// A laser's sheet and its dose cell (spec qrdr part C); `None` for a mill or a laser run without stock.
    pub sheet: Option<LaserSheet>,
    pub hello: HelloConfig,
    /// The rule file text of the contact model, if the machine has a setter or a plate.
    pub rules: Option<String>,
    /// The contact model the rule file is made from.
    pub contact: Option<ContactModel>,
    /// The job in force, defaults filled in.
    pub values: JobValues,
    /// The job as on disk, when it has a file.
    pub saved: Option<JobValues>,
    /// The machine, when it is one of the database.
    pub db: Option<DbMachine>,
    /// The tool library in force with what its file has; `None` without a library (spec a9j7).
    pub library: Option<LibraryState>,
    /// The magazine as the machine file has it, before the memory's slots and the customer's edits.
    pub file_changer: Changer,
    /// The memory file's key; `None` for a laser.
    pub memory_key: Option<String>,
    /// The library in force is the one the machine remembers, not one a flag, a job or a request named.
    pub from_memory: bool,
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
        let mut names = effective_names(request, &job);
        let (machine, file_changer, machine_file, mut probe_config, db) =
            machine_of(request, &names, &job)?;
        // The name in force is the machine's own: `db:<entry>` of an entry with variants becomes its default combination.
        if let Some((_, db)) = &db {
            names.machine = Some(db.name.clone());
        }
        let laser = machine.laser().is_some();
        let adopted = adopt(request, &mut names, (laser, job.names()), &file_changer);
        let changer = adopted.remembered.changer.clone();
        let (mut tools, library, material) = libraries(request, &names, &job)?;
        let table_top = machine.table().top_z;
        let blank = blank_of(material.as_ref(), table_top);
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
        let mut warnings = adopted.warnings;
        if let Some(file) = &machine_file
            && names.tools.is_some()
        {
            warnings.extend(slot_warnings(file, &changer, &tools));
        }
        for (number, tool) in &request.tools {
            tools.insert(*number, *tool);
        }
        let (stock, stock_values) = stock(
            request,
            material.as_ref(),
            wanted.stock,
            (blank, table_top, laser),
        )?;
        let sheet = sheet_of(request, &names, material.as_ref(), stock.as_ref(), &machine)?;
        warnings.extend(coarse_cell_warning(sheet.as_ref()));
        let (probes, plate_warnings) = pads_of(probe_config.as_ref(), stock.as_ref());
        warnings.extend(plate_warnings);
        warnings.extend(site_warnings(
            request,
            &machine,
            stock.as_ref(),
            db.as_ref(),
        ));
        // The firmware's tool number selects the thresholds; a mounted tool's lines go under the number the program asks for.
        let contact = ContactModel::new(&machine, probes, &tools);
        let rules = contact
            .as_ref()
            .map(|model| rule_text(model, &wanted.mounts, None));
        let values = values_in_force(
            (&names, adopted.from_memory),
            wanted,
            stock_values,
            probe_config.as_ref().map(|(_, config)| config),
        );
        let (info, saved) = job_info(request, &job, &names, stock.as_ref(), &values);
        let info = JobInfo {
            // The cell a laser's sheet shows is the dose map's, not the heightmap's that only carries its box.
            cell: sheet.as_ref().map_or(info.cell, |sheet| Some(sheet.cell())),
            ..info
        };
        let library_info = library
            .as_ref()
            .map(|state| state.info(names.tools.as_ref()));
        Ok(Setup {
            machine,
            changer,
            tools,
            stock,
            sheet,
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
                machine_facts: db.as_ref().map(|(facts, _)| facts.clone()),
                run: request.run.clone(),
                controllers: crate::controllers::list(request.firmware.as_ref()),
                programs: programs(&request.dir),
                library: library_info,
                machine_tools: adopted.remembered.info.clone(),
            },
            rules,
            contact,
            values,
            saved,
            db: db.map(|(_, machine)| machine),
            library,
            file_changer,
            memory_key: adopted.remembered.key.clone(),
            from_memory: adopted.from_memory,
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
            .with_sheet(self.sheet.clone())
            .with_tool_plan(ToolPlan::of(&self.values))
            .with_changer(self.changer.clone())
            .with_config(self.hello.clone()))
    }

    /// The playback a client of a live run starts with.
    pub fn live(&self) -> Playback {
        Playback::live(self.machine.clone())
            .with_cutting(self.stock.clone(), self.tools.clone())
            .with_sheet(self.sheet.clone())
            .with_tool_plan(ToolPlan::of(&self.values))
            .with_changer(self.changer.clone())
            .with_config(self.hello.clone())
    }
}

/// The pads of the run and the warnings about them.
fn pads_of(
    config: Option<&(String, MachineConfig)>,
    stock: Option<&Stock>,
) -> (Probes, Vec<WarningLine>) {
    match config {
        Some((file, config)) => probes_of(file, config, stock.map(|s| s.bounds().top_z)),
        None => (Probes::default(), Vec::new()),
    }
}

/// A mill's blank without `top_z` lies on its table (spec mr92 part B); a laser's sheet stays where the file says.
fn blank_of(material: Option<&Material>, table_top: Option<Mm>) -> StockBox {
    match material {
        Some(material) => material.blank_on(table_top),
        None => table_top.map_or_else(StockBox::default_box, |top| {
            StockBox::default_box().resting_on(top)
        }),
    }
}

/// The rule file text: the thresholds of each tool, with a tool mounted instead of the one the program asks for under the
/// number the program asks for, and `also` (the firmware's number and the tool the customer put in at an `M0`) on top.
pub fn rule_text(
    model: &ContactModel,
    mounts: &[machsim_core::job::Mount],
    also: Option<(u32, u32)>,
) -> String {
    let mut pairs: Vec<(u32, u32)> = mounts
        .iter()
        .map(|mount| (mount.program, mount.tool))
        .collect();
    pairs.extend(also);
    model.rules().with_tools_as(&pairs).text()
}

/// The job's values with everything filled in: the names in use, the stock, and the pads where they stand.
fn values_in_force(
    (names, from_memory): (&ConfigNames, bool),
    wanted: JobValues,
    stock: Option<StockValues>,
    pads: Option<&MachineConfig>,
) -> JobValues {
    JobValues {
        machine: names.machine.clone(),
        // A remembered library is the machine's default, not the job's: the job's values never carry it.
        tools: names.tools.clone().filter(|_| !from_memory),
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

/// The names in use. A job read from its file yields to an explicit choice (a flag, the client's `Configure`); edited
/// values are what the client sees in force, so their names win and an explicit choice only fills a name they lack.
fn effective_names(request: &Request, job: &JobInput) -> ConfigNames {
    let from_job = job.names();
    let pick = |explicit: &Option<String>, of_job: fn(&JobValues) -> &Option<String>| {
        let named = from_job.and_then(|values| of_job(values).clone());
        match job {
            JobInput::Values(_) => named.or_else(|| explicit.clone()),
            _ => explicit.clone().or(named),
        }
    };
    ConfigNames {
        machine: pick(&request.names.machine, |values| &values.machine),
        tools: pick(&request.names.tools, |values| &values.tools),
        material: pick(&request.names.material, |values| &values.material),
        job: request.names.job.clone(),
    }
}

/// The tool library and the material the names ask for; the library comes with its working-copy state.
fn libraries(
    request: &Request,
    names: &ConfigNames,
    job: &JobInput,
) -> Result<(ToolTable, Option<LibraryState>, Option<Material>), String> {
    let (tools, library) = match (&request.library, &names.tools) {
        (Some(work), _) => {
            check_library(&work.values).map_err(|issue| issue.text(&work.values))?;
            let state = LibraryState {
                values: work.values.clone(),
                saved: work.saved.clone(),
            };
            (table_of(&work.values), Some(state))
        }
        (None, None) => (ToolTable::new(), None),
        (None, Some(name)) => {
            let (file, text) = named(request, Kind::Tools, name, job, |keys| keys.tools)?;
            let library = parse_tools(&file, &text).map_err(|e| e.to_string())?;
            let state = LibraryState {
                values: library.values.clone(),
                saved: Some(library.values),
            };
            (library.tools, Some(state))
        }
    };
    let material = match &names.material {
        None => None,
        Some(name) => {
            let (file, text) = named(request, Kind::Material, name, job, |keys| keys.material)?;
            Some(parse_material(&file, &text).map_err(|e| e.to_string())?)
        }
    };
    Ok((tools, library, material))
}

/// The text of a file named by the job file: a missing one is reported at the key that names it.
fn named(
    request: &Request,
    kind: Kind,
    name: &str,
    job: &JobInput,
    key: fn(&machsim_core::config::JobKeys) -> Option<(usize, usize)>,
) -> Result<(String, String), String> {
    read(&request.dir, kind, name).map_err(|message| blame(request, kind, job, key, message))
}

/// An error about a named file: plain when the name was chosen explicitly (a flag, `Configure`), else at the job
/// file's key that names it.
fn blame(
    request: &Request,
    kind: Kind,
    job: &JobInput,
    key: fn(&machsim_core::config::JobKeys) -> Option<(usize, usize)>,
    message: String,
) -> String {
    let explicit = match kind {
        Kind::Machine => request.names.machine.is_some(),
        Kind::Tools => request.names.tools.is_some(),
        Kind::Material => request.names.material.is_some(),
        Kind::Job => true,
    };
    if explicit {
        message
    } else {
        job.error(|file| key(&file.keys), &message)
    }
}

type MachineParts = (
    Machine,
    Changer,
    Option<String>,
    Option<(String, MachineConfig)>,
    Option<(MachineFacts, DbMachine)>,
);

/// The machine of the names, with its changer and the file it came from.
fn machine_of(
    request: &Request,
    names: &ConfigNames,
    job: &JobInput,
) -> Result<MachineParts, String> {
    match &names.machine {
        None => Ok((
            Machine::generic_3axis(),
            Changer::default(),
            None,
            None,
            None,
        )),
        Some(name) if db_id(name).is_some() => {
            let grblhal = request
                .run
                .as_ref()
                .and_then(|run| run.controller)
                .is_none_or(|controller| controller == machsim_core::stream::ControllerId::Grblhal);
            let (machine, changer, facts, db) = db_machine(name, grblhal, |message| {
                blame(request, Kind::Machine, job, |keys| keys.machine, message)
            })?;
            Ok((machine, changer, None, None, Some((facts, db))))
        }
        Some(name) => {
            let (file, text) = named(request, Kind::Machine, name, job, |keys| keys.machine)?;
            let config = parse_machine(&file, &text).map_err(|e| e.to_string())?;
            Ok((
                config.machine.clone(),
                config.changer.clone(),
                Some(file.clone()),
                Some((file, config)),
                None,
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
    config
        .place_pads(wanted.plate, wanted.setter)
        .map_err(|pad| match pad {
            Pad::TouchPlate => missing_pad(job, "touch_plate", "touch plate"),
            Pad::ToolSetter => missing_pad(job, "tool_setter", "tool setter"),
        })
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
