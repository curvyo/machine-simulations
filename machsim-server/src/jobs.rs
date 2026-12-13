//! Writes a job as `jobs/<name>.toml` through a temporary file and a rename, under a restricted name.

use std::path::Path;

use machsim_core::config::job_toml;
use machsim_core::job::{JobValues, NAME_RULE, valid_name};

/// Writes `<dir>/jobs/<name>.toml`, replacing a file of that name; nothing is written for a bad name.
///
/// # Errors
/// The name rule, or the system's reason that the folder or file could not be written.
pub fn save(dir: &Path, name: &str, values: &JobValues) -> Result<(), String> {
    if !valid_name(name) {
        return Err(format!(
            "`{name}` is not a job name: a job name is {NAME_RULE}"
        ));
    }
    let folder = dir.join("jobs");
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("cannot use {}: {error}", folder.display()))?;
    let path = folder.join(format!("{name}.toml"));
    // The temporary name does not end in `.toml`, so a listing never shows a half-written job.
    let temporary = folder.join(format!(".{name}.toml.tmp"));
    let written = std::fs::write(&temporary, job_toml(values))
        .and_then(|()| std::fs::rename(&temporary, &path));
    written.map_err(|error| {
        drop(std::fs::remove_file(&temporary));
        format!("cannot write {}: {error}", path.display())
    })
}
