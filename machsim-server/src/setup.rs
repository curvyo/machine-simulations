//! The configuration a run uses: the files named by flags or `Configure`, with the m585 flags on top (spec ed3f).
//!
//! Precedence (Frage yjr6, default A): flags, then files, then built-ins. The files are read here; parsing and
//! validation are `machsim_core::config`.

use std::path::{Path, PathBuf};

use machsim_core::changer::Changer;
use machsim_core::config::{
    Material, parse_machine, parse_material, parse_tools, probes_of, slot_warnings,
};
use machsim_core::cut::ToolTable;
use machsim_core::playback::{HelloConfig, Playback};
use machsim_core::probe::{ContactModel, Probes};
use machsim_core::stock::{DEFAULT_CELL, Stock, StockBox, StockError, Tool};
use machsim_core::stream::{Available, ConfigNames, MaterialInfo};
use machsim_core::{FirmwareEvent, Machine, Mm, Program, Run, ToolNumber};

/// The three kinds of file, their folder and the flag that names one.
#[derive(Clone, Copy)]
enum Kind {
    Machine,
    Tools,
    Material,
}

impl Kind {
    fn folder(self) -> &'static str {
        match self {
            Kind::Machine => "machines",
            Kind::Tools => "tools",
            Kind::Material => "materials",
        }
    }

    fn what(self) -> &'static str {
        match self {
            Kind::Machine => "machine",
            Kind::Tools => "tool library",
            Kind::Material => "material",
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
}

impl Setup {
    /// Reads the named files and applies the flags.
    ///
    /// # Errors
    /// One line: a missing file (naming the folder and the names there are), a file error
    /// (`<file>:<line>:<column>: ...`), or a flag that does not fit.
    pub fn load(request: &Request) -> Result<Setup, String> {
        let names = &request.names;
        let (machine, changer, machine_file, probe_config) = match &names.machine {
            None => (Machine::generic_3axis(), Changer::default(), None, None),
            Some(name) => {
                let (file, text) = read(&request.dir, Kind::Machine, name)?;
                let config = parse_machine(&file, &text).map_err(|e| e.to_string())?;
                (
                    config.machine.clone(),
                    config.changer.clone(),
                    Some(file.clone()),
                    Some((file, config)),
                )
            }
        };
        let mut tools = match &names.tools {
            None => ToolTable::new(),
            Some(name) => {
                let (file, text) = read(&request.dir, Kind::Tools, name)?;
                parse_tools(&file, &text).map_err(|e| e.to_string())?.tools
            }
        };
        let material = match &names.material {
            None => None,
            Some(name) => {
                let (file, text) = read(&request.dir, Kind::Material, name)?;
                Some(parse_material(&file, &text).map_err(|e| e.to_string())?)
            }
        };
        let mut warnings = match &machine_file {
            Some(file) if names.tools.is_some() => slot_warnings(file, &changer, &tools),
            _ => Vec::new(),
        };
        for (number, tool) in &request.tools {
            tools.insert(*number, *tool);
        }
        let stock = stock(request, material.as_ref())?;
        let (probes, plate_warnings) = match &probe_config {
            Some((file, config)) => {
                probes_of(file, config, stock.as_ref().map(|s| s.bounds().top_z))
            }
            None => (Probes::default(), Vec::new()),
        };
        warnings.extend(plate_warnings);
        let rules = ContactModel::new(&machine, probes, &tools).map(|model| model.rules().text());
        Ok(Setup {
            machine,
            changer,
            tools,
            stock,
            hello: HelloConfig {
                config: names.clone(),
                available: available(&request.dir),
                material: material.map(|material| MaterialInfo {
                    name: material.name,
                    color: material.color,
                }),
                warnings,
                probes,
            },
            rules,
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

fn available(dir: &Path) -> Available {
    Available {
        machines: stems(&dir.join(Kind::Machine.folder())),
        tools: stems(&dir.join(Kind::Tools.folder())),
        materials: stems(&dir.join(Kind::Material.folder())),
    }
}

/// The stock: `--no-stock`, else the flags' box and cell over the material's over the default (Frage zfyz).
fn stock(request: &Request, material: Option<&Material>) -> Result<Option<Stock>, String> {
    if request.no_stock {
        return Ok(None);
    }
    let bounds = request
        .stock
        .or(material.map(|m| m.bounds))
        .unwrap_or_else(StockBox::default_box);
    let cell = request
        .cell
        .or(material.map(|m| m.cell))
        .unwrap_or(DEFAULT_CELL);
    Stock::new(bounds, cell).map(Some).map_err(|error| {
        let flag = match error {
            StockError::Cell(_) => "--cell",
            StockError::TooManyCells { .. } => "--stock and --cell",
            _ => "--stock",
        };
        format!("{flag}: {error}")
    })
}
