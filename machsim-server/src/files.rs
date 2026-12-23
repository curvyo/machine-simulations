//! The configuration folder's files: where each kind lives, how one is read and which names exist.

use std::path::Path;

use machsim_core::config::{JobFile, parse_job};
use machsim_core::stream::{Available, Programs};

/// The four kinds of file, their folder and the flag that names one.
#[derive(Clone, Copy)]
pub enum Kind {
    Machine,
    Tools,
    Material,
    Job,
}

impl Kind {
    pub fn folder(self) -> &'static str {
        match self {
            Kind::Machine => "machines",
            Kind::Tools => "tools",
            Kind::Material => "materials",
            Kind::Job => "jobs",
        }
    }

    pub fn what(self) -> &'static str {
        match self {
            Kind::Machine => "machine",
            Kind::Tools => "tool library",
            Kind::Material => "material",
            Kind::Job => "job",
        }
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
pub fn read(dir: &Path, kind: Kind, name: &str) -> Result<(String, String), String> {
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
pub fn stems(folder: &Path) -> Vec<String> {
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
        scenarios: stems(&dir.join(SCENARIOS)),
        laser_machines: laser_machines(&dir.join(Kind::Machine.folder())),
        machine_tools: crate::memory::listing(dir),
    }
}

/// The machine files of `folder` that are lasers; a file that cannot be read counts as a mill (the open reports it).
pub(crate) fn laser_machines(folder: &Path) -> Vec<String> {
    stems(folder)
        .into_iter()
        .filter(|stem| {
            let file = format!("{stem}.toml");
            std::fs::read_to_string(folder.join(&file))
                .ok()
                .and_then(|text| machsim_core::config::parse_machine(&file, &text).ok())
                .is_some_and(|config| config.machine.laser().is_some())
        })
        .collect()
}

/// The files of `<dir>/programs/` (not those of subfolders), sorted into G-code and recordings; none for a missing folder.
pub fn programs(dir: &Path) -> Programs {
    let names = std::fs::read_dir(dir.join(PROGRAMS))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned());
    Programs::of_names(names)
}

/// The folder of the saved setups inside the configuration folder.
pub const SCENARIOS: &str = "scenarios";

/// The folder of the programs and recordings inside the configuration folder.
pub const PROGRAMS: &str = "programs";
