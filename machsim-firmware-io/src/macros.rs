//! The folder of a macro changer (spec zr2q part B): found under the config folder, checked for its `tc.macro`, copied into a run.

use std::path::{Path, PathBuf};

use machsim_core::config::{ChangerMacro, ConfigError};

use crate::Error;

/// The file grblHAL runs for an `M6` (`sdcard/macros.c`).
const CHANGE_MACRO: &str = "tc.macro";

/// The folder `<config>/macros/<name>/` of the machine file `file`'s `[changer] macro`.
///
/// # Errors
/// `<file>:<line>:<column>: ...` at the key when the folder or its `tc.macro` is not there.
pub fn macro_folder(
    config: &Path,
    file: &str,
    changer_macro: &ChangerMacro,
) -> Result<PathBuf, ConfigError> {
    let folder = config.join("macros").join(&changer_macro.name);
    if folder.join(CHANGE_MACRO).is_file() {
        return Ok(folder);
    }
    Err(ConfigError {
        file: file.to_owned(),
        line: changer_macro.line,
        column: changer_macro.column,
        message: format!(
            "`macro` is \"{}\": there is no {CHANGE_MACRO} in {}",
            changer_macro.name,
            folder.display()
        ),
    })
}

/// Copies the files of `source` (not its folders) into a new folder `macros` of `workdir` and returns it: the firmware mounts
/// that copy with `-d`, so a run never changes the macros of the config.
pub(crate) fn copy_into(source: &Path, workdir: &Path) -> Result<PathBuf, Error> {
    let target = workdir.join("macros");
    std::fs::create_dir_all(&target).map_err(Error::io("create the macro folder"))?;
    for entry in std::fs::read_dir(source).map_err(Error::io("read the macro folder"))? {
        let path = entry.map_err(Error::io("read the macro folder"))?.path();
        if let (true, Some(name)) = (path.is_file(), path.file_name()) {
            std::fs::copy(&path, target.join(name)).map_err(Error::io("copy a macro"))?;
        }
    }
    Ok(target)
}
