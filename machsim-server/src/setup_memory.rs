//! What a machine's memory file adds to a setup (spec a9j7 parts B and C): its library when nothing else names one, the magazine
//! slots laid over the machine file's, `Hello.machine_tools` and the warnings about the file.

use machsim_core::changer::Changer;
use machsim_core::config::{ToolsFrom, ToolsNames, memory_key, parse_tools, resolve_tools};
use machsim_core::stream::{MachineToolsInfo, WarningCode, WarningLine};

use crate::memory::{self, Memory};
use crate::setup::{Request, Setup};

/// The memory of the machine of a setup and what it makes of the magazine.
pub struct Remembered {
    /// The key of the memory file; `None` for a laser and for a name that is no plain file name.
    pub key: Option<String>,
    /// The file as it is now.
    pub memory: Memory,
    /// The magazine in force: the assignment of `SetSlots` if there is one, else the remembered one.
    pub changer: Changer,
    /// Warnings about the file: an error in it, a slot the magazine lacks.
    pub warnings: Vec<WarningLine>,
    /// What `Hello.machine_tools` says; `None` for a laser.
    pub info: Option<MachineToolsInfo>,
    /// The file's path as the warnings name it.
    pub file: String,
}

/// Reads the memory of `machine` (a name as `Hello.config.machine` has it) and lays its slots over `file_changer`.
pub fn remember(
    request: &Request,
    machine: Option<&str>,
    laser: bool,
    file_changer: &Changer,
) -> Remembered {
    let key = if laser { None } else { memory_key(machine) };
    let memory = key
        .as_deref()
        .map_or(Memory::Absent, |key| memory::read(&request.dir, key));
    let file = key.as_deref().map_or_else(String::new, |key| {
        memory::path(&request.dir, key).display().to_string()
    });
    let mut warnings = Vec::new();
    if let Memory::Invalid(text) = &memory {
        warnings.push(WarningLine {
            code: WarningCode::RememberedFileInvalid,
            text: text.clone(),
        });
    }
    let (remembered, unknown) = memory.values().map_or_else(
        || (file_changer.clone(), Vec::new()),
        |values| file_changer.with_slots(&values.slots),
    );
    for slot in unknown {
        warnings.push(WarningLine {
            code: WarningCode::RememberedSlotUnknown,
            text: format!(
                "{file}: slot {slot} is not a slot of this machine's magazine; it is ignored"
            ),
        });
    }
    let changer = request.slots.as_ref().map_or_else(
        || remembered.clone(),
        |slots| file_changer.with_slots(slots).0,
    );
    let info = key.clone().map(|key| MachineToolsInfo {
        key,
        tools: memory.values().map(|values| values.tools.clone()),
        slots: remembered.slots().to_vec(),
        slots_dirty: changer.slots() != remembered.slots(),
        tools_from: None,
    });
    Remembered {
        key,
        memory,
        changer,
        warnings,
        info,
        file,
    }
}

/// Why the library `name` cannot be used, or `None` when `tools/<name>.toml` is there and valid: a library the memory names that
/// does not parse is no better than a missing one, and neither stops a machine from opening.
fn library_problem(dir: &std::path::Path, name: &str) -> Option<String> {
    let path = dir.join("tools").join(format!("{name}.toml"));
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Some("does not exist".to_owned());
        }
        Err(error) => return Some(format!("cannot be read: {error}")),
    };
    parse_tools(&path.display().to_string(), &text)
        .err()
        .map(|error| format!("is not valid ({error})"))
}

/// The library the machine remembers when it can be used: the name of a memory file's library that is there and valid.
pub fn usable_library(dir: &std::path::Path, memory: &Memory) -> Option<String> {
    memory
        .values()
        .filter(|values| library_problem(dir, &values.tools).is_none())
        .map(|values| values.tools.clone())
}

impl Remembered {
    /// The library the setup uses when the request names none: the memory's, when its library file is there and valid. A library
    /// the memory names that is missing or broken is a warning and the machine opens as if nothing was remembered.
    ///
    /// Returns the name (if the request's `named` library is none) and the warning. The warning is also given when another library
    /// is in use, so a machine change that fell back to the library chosen so far still tells that the memory is not used.
    pub fn library(
        &self,
        dir: &std::path::Path,
        named: Option<&str>,
    ) -> (Option<String>, Option<WarningLine>) {
        let Some(values) = self.memory.values() else {
            return (None, None);
        };
        let problem = library_problem(dir, &values.tools);
        let memory = problem.is_none().then_some(values.tools.as_str());
        let chosen = resolve_tools(&ToolsNames {
            chosen: named,
            memory,
            ..ToolsNames::default()
        });
        let used = chosen.and_then(|(name, from)| (from == ToolsFrom::Memory).then_some(name));
        let warning = problem.map(|problem| WarningLine {
            code: WarningCode::RememberedToolsMissing,
            text: format!(
                "{}: the remembered tool library `{}` {problem}; {}",
                self.file,
                values.tools,
                named.map_or_else(
                    || "the machine opens without it".to_owned(),
                    |named| format!("`{named}` is used"),
                )
            ),
        });
        (used, warning)
    }
}

/// What a setup takes from the memory of its machine.
pub struct Adopted {
    /// The memory and the magazine.
    pub remembered: Remembered,
    /// The warnings about the memory file: an error in it, a slot the magazine lacks, a library it names that is not usable.
    pub warnings: Vec<WarningLine>,
    /// The library in force is the one the machine remembers.
    pub from_memory: bool,
}

/// Reads the memory of the machine in `names` and, when the setup names no library, takes its library into `names`. `job`
/// is the job's values, whose library tells `Hello.machine_tools.tools_from`.
pub fn adopt(
    request: &Request,
    names: &mut machsim_core::stream::ConfigNames,
    (laser, job): (bool, Option<&machsim_core::job::JobValues>),
    file_changer: &Changer,
) -> Adopted {
    let mut remembered = remember(request, names.machine.as_deref(), laser, file_changer);
    // A library that was started with `NewTools` and never saved is not the remembered one, whatever the machine remembers.
    let started_new = request
        .library
        .as_ref()
        .is_some_and(|work| work.saved.is_none());
    let (library, missing) = if started_new {
        (None, None)
    } else {
        remembered.library(&request.dir, names.tools.as_deref())
    };
    let from_memory = library.is_some();
    if library.is_some() {
        names.tools = library;
    }
    let from = if names.tools.is_none() {
        None
    } else if request.tools_pinned {
        Some(ToolsFrom::Flag)
    } else if job.is_some_and(|values| values.tools.is_some()) {
        Some(ToolsFrom::Job)
    } else if from_memory {
        Some(ToolsFrom::Memory)
    } else {
        Some(ToolsFrom::Chosen)
    };
    if let Some(info) = &mut remembered.info {
        info.tools_from = from;
    }
    let mut warnings = remembered.warnings.clone();
    warnings.extend(missing);
    Adopted {
        remembered,
        warnings,
        from_memory,
    }
}

/// A new machine that remembers a library replaces the library chosen so far, unless a flag pinned it, the request named
/// one, or the job names one (spec a9j7 criterion 26); a machine without a memory keeps it.
pub fn replaces_so_far(
    request: &mut Request,
    machine: Option<&str>,
    chosen: Option<&str>,
    before: Option<String>,
) {
    let Some(machine) = machine else {
        return;
    };
    let Some(so_far) = request.names.tools.clone().or(before) else {
        return;
    };
    let laser = Setup::load(request).is_ok_and(|setup| setup.machine.laser().is_some());
    let key = (!laser).then(|| memory_key(Some(machine))).flatten();
    let remembered =
        key.and_then(|key| usable_library(&request.dir, &memory::read(&request.dir, &key)));
    let job = request
        .job
        .as_ref()
        .and_then(|values| values.tools.as_deref());
    let pinned = request.tools_pinned.then_some(so_far.as_str());
    let keeps = resolve_tools(&ToolsNames {
        flag: pinned,
        job,
        chosen,
        memory: remembered.as_deref(),
        so_far: Some(&so_far),
    });
    match keeps.map(|(_, from)| from) {
        Some(ToolsFrom::Memory) => request.names.tools = None,
        Some(ToolsFrom::SoFar) => request.names.tools = Some(so_far),
        _ => {}
    }
}
