//! What a machine's memory file adds to a setup (spec a9j7 parts B and C): its library when nothing else names one, the magazine
//! slots laid over the machine file's, `Hello.machine_tools` and the warnings about the file.

use machsim_core::changer::Changer;
use machsim_core::config::{ToolsFrom, ToolsNames, memory_key, resolve_tools};
use machsim_core::stream::{MachineToolsInfo, WarningCode, WarningLine};

use crate::memory::{self, Memory};
use crate::setup::Request;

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

impl Remembered {
    /// The library the setup uses when the request names none: the memory's, when its library file is there. A library the memory
    /// names that does not exist is a warning and the machine opens without it.
    ///
    /// Returns the name (if the request's `named` library is none) and the warning.
    pub fn library(
        &self,
        dir: &std::path::Path,
        named: Option<&str>,
    ) -> (Option<String>, Option<WarningLine>) {
        let Some(values) = self.memory.values() else {
            return (None, None);
        };
        let exists = dir
            .join("tools")
            .join(format!("{}.toml", values.tools))
            .is_file();
        let memory = exists.then_some(values.tools.as_str());
        let chosen = resolve_tools(&ToolsNames {
            chosen: named,
            memory,
            ..ToolsNames::default()
        });
        let used = chosen.and_then(|(name, from)| (from == ToolsFrom::Memory).then_some(name));
        let warning = (!exists && named.is_none()).then(|| WarningLine {
            code: WarningCode::RememberedToolsMissing,
            text: format!(
                "{}: the remembered tool library `{}` does not exist; the machine opens without it",
                self.file, values.tools
            ),
        });
        (used, warning)
    }
}

/// What a setup takes from the memory of its machine.
pub struct Adopted {
    /// The memory and the magazine.
    pub remembered: Remembered,
    /// The warnings about the memory file: an error in it, a slot the magazine lacks, a library it names that is not there.
    pub warnings: Vec<WarningLine>,
    /// The library in force is the one the machine remembers.
    pub from_memory: bool,
}

/// Reads the memory of the machine in `names` and, when the setup names no library, takes its library into `names`.
pub fn adopt(
    request: &Request,
    names: &mut machsim_core::stream::ConfigNames,
    laser: bool,
    file_changer: &Changer,
) -> Adopted {
    let remembered = remember(request, names.machine.as_deref(), laser, file_changer);
    let (library, missing) = remembered.library(&request.dir, names.tools.as_deref());
    let from_memory = library.is_some();
    if library.is_some() {
        names.tools = library;
    }
    let mut warnings = remembered.warnings.clone();
    warnings.extend(missing);
    Adopted {
        remembered,
        warnings,
        from_memory,
    }
}
