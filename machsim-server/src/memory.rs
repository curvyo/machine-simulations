//! The memory files of the machines (spec a9j7 parts B and C): `<config>/machine-tools/<key>.toml`, read when a setup is loaded and
//! written only by `UseTools`, `SaveTools` with `use_for_machine` and `ForgetTools`. The format, the key of a machine and the
//! one-line errors are `machsim_core::config`; this module reads, writes through a temporary file and a rename, deletes and lists.

use std::path::{Path, PathBuf};

use machsim_core::config::{
    MACHINE_TOOLS_DIR, MachineTools, machine_of_key, machine_tools_toml, memory_key,
    parse_machine_tools,
};
use machsim_core::stream::MachineToolsName;

/// What the memory file of a machine says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Memory {
    /// There is no file: the machine remembers nothing.
    Absent,
    /// The file, read and checked.
    Valid(MachineTools),
    /// The file has an error: its one line. The machine runs as if nothing was remembered.
    Invalid(String),
}

impl Memory {
    /// The remembered values of a valid file.
    pub fn values(&self) -> Option<&MachineTools> {
        match self {
            Memory::Valid(memory) => Some(memory),
            _ => None,
        }
    }
}

/// The memory file of `key`: `<dir>/machine-tools/<key>.toml`.
pub fn path(dir: &Path, key: &str) -> PathBuf {
    dir.join(machsim_core::config::memory_path(key))
}

/// Reads the memory file of `key`; a missing file is [`Memory::Absent`].
pub fn read(dir: &Path, key: &str) -> Memory {
    let path = path(dir, key);
    let file = path.display().to_string();
    match std::fs::read_to_string(&path) {
        Ok(text) => parse_machine_tools(&file, &text)
            .map_or_else(|error| Memory::Invalid(error.to_string()), Memory::Valid),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Memory::Absent,
        Err(error) => Memory::Invalid(format!("{file}: cannot read: {error}")),
    }
}

/// Writes the memory file of `key` through a temporary file and a rename; the folders are created.
///
/// # Errors
/// The system's reason, naming the file.
pub fn write(dir: &Path, key: &str, memory: &MachineTools) -> Result<PathBuf, String> {
    let path = path(dir, key);
    let folder = path.parent().unwrap_or(dir);
    std::fs::create_dir_all(folder)
        .map_err(|error| format!("cannot use {}: {error}", folder.display()))?;
    let stem = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    // The temporary name does not end in `.toml`, so a listing never shows a half-written file.
    let temporary = folder.join(format!(".{stem}.tmp"));
    let failed = |error: std::io::Error| {
        drop(std::fs::remove_file(&temporary));
        format!("cannot write {}: {error}", path.display())
    };
    std::fs::write(&temporary, machine_tools_toml(memory)).map_err(failed)?;
    std::fs::rename(&temporary, &path).map_err(failed)?;
    Ok(path)
}

/// Deletes the memory file of `key`; no file is no error.
///
/// # Errors
/// The system's reason, naming the file.
pub fn delete(dir: &Path, key: &str) -> Result<(), String> {
    let path = path(dir, key);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot delete {}: {error}", path.display())),
    }
}

/// The machines whose memory file is valid, with their library, sorted by machine; a file with an error is left out, and so is a
/// file of a machine that has no memory: a laser, or a name that is no plain file name (`memory_key`, which the setup asks too).
pub fn listing(dir: &Path) -> Vec<MachineToolsName> {
    let folder = dir.join(MACHINE_TOOLS_DIR);
    let lasers = crate::files::laser_machines(&dir.join(crate::files::Kind::Machine.folder()));
    let mut out = Vec::new();
    for (sub, prefix) in [("", ""), ("db", "db/")] {
        for stem in crate::files::stems(&folder.join(sub)) {
            let key = format!("{prefix}{stem}");
            let machine = machine_of_key(&key);
            // A catalog entry's file is shared by its combinations, so only a machine file can be told to be a laser here.
            let remembers = memory_key(Some(&machine)).as_deref() == Some(key.as_str())
                && !(prefix.is_empty() && lasers.contains(&stem));
            if let (true, Memory::Valid(memory)) = (remembers, read(dir, &key)) {
                out.push(MachineToolsName {
                    machine,
                    tools: memory.tools,
                });
            }
        }
    }
    out.sort_by(|a, b| a.machine.cmp(&b.machine));
    out
}
