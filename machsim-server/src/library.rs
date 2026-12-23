//! The tool library the run uses as the server holds it: the working copy, whether it is unsaved, and the file it is written to
//! (spec a9j7). The file on disk changes only in [`save`]; everything else here is values.

use std::path::{Path, PathBuf};

use machsim_core::config::{parse_tools_values, tools_toml, tools_toml_into};
use machsim_core::job::{NAME_RULE, valid_name};
use machsim_core::stream::{LibraryInfo, LibraryValues, SETUP_EXISTS};

use crate::setup::{Request, Setup};

/// A library the customer edited and has not read back from its file: its values, and the values of the file they started from.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryWork {
    /// What the run uses.
    pub values: LibraryValues,
    /// What the file has; `None` for a library that was never saved.
    pub saved: Option<LibraryValues>,
}

/// The library in force: its values and what the file has.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryState {
    /// What the run uses.
    pub values: LibraryValues,
    /// What the file has; `None` for a library that was never saved.
    pub saved: Option<LibraryValues>,
}

impl LibraryState {
    /// What `Hello` says: `name` is the file stem in use.
    pub fn info(&self, name: Option<&String>) -> LibraryInfo {
        LibraryInfo {
            name: name.cloned(),
            title: self.values.name.clone(),
            dirty: name.is_none()
                || !self
                    .saved
                    .as_ref()
                    .is_some_and(|saved| saved.same_as(&self.values)),
        }
    }
}

/// Whether the library in force for `request` is an edit that is not in a file: `SaveJob` and `SaveSetup` name a file that would
/// not hold what the run uses (spec a9j7 criterion 10). It is the `dirty` flag `Hello` reports, so the refusal and the flag agree
/// however the library got its name (a flag, the job, a save).
///
/// # Errors
/// The text of the setup that cannot be read, so a failed load is said and not taken for "saved".
pub fn unsaved(request: &Request) -> Result<bool, String> {
    if request.library.is_none() {
        return Ok(false);
    }
    Ok(Setup::load(request)?
        .hello
        .library
        .is_some_and(|library| library.dirty))
}

/// The refusal of `SaveJob` and `SaveSetup` while the library is unsaved.
pub const UNSAVED: &str = "the tool library has unsaved changes: save it first";

/// Writes `<dir>/tools/<name>.toml` through a temporary file and a rename. With `replace` the text edits the file that is there
/// (its comments, blank lines and key order stay); without it a file that exists is an error ending in [`SETUP_EXISTS`].
///
/// # Errors
/// The name rule, the file that exists, or the system's reason that the folder or file could not be written.
pub fn save(
    dir: &Path,
    name: &str,
    replace: bool,
    values: &LibraryValues,
) -> Result<PathBuf, String> {
    if !valid_name(name) {
        return Err(format!(
            "`{}` is not a tool library name: {NAME_RULE}",
            name.escape_debug()
        ));
    }
    let folder = dir.join("tools");
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("cannot use {}: {error}", folder.display()))?;
    let path = folder.join(format!("{name}.toml"));
    let text = if replace {
        edited_text(&path, values)
    } else {
        tools_toml(values)
    };
    // The temporary name does not end in `.toml`, so a listing never shows a half-written library.
    let temporary = folder.join(format!(".{name}.toml.tmp"));
    let failed = |error: std::io::Error| {
        drop(std::fs::remove_file(&temporary));
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            format!("{}: {SETUP_EXISTS}", path.display())
        } else {
            format!("cannot write {}: {error}", path.display())
        }
    };
    std::fs::write(&temporary, text).map_err(failed)?;
    let moved = if replace {
        std::fs::rename(&temporary, &path)
    } else {
        // Create-new: a file that appeared after the app's last `Hello` is not overwritten.
        std::fs::hard_link(&temporary, &path).and_then(|()| std::fs::remove_file(&temporary))
    };
    moved.map_err(failed)?;
    Ok(path)
}

/// The text for a file that may exist: the old text edited, or the canonical text when there is none or it cannot be edited into
/// these values (a safeguard: the file is never written with a text that reads back differently).
fn edited_text(path: &Path, values: &LibraryValues) -> String {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|old| tools_toml_into(&old, values).ok())
        .filter(|text| parse_tools_values("library", text).is_ok_and(|read| read.same_as(values)))
        .unwrap_or_else(|| tools_toml(values))
}
