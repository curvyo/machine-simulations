//! The working directory of a run, with its copy of the config.

use std::path::{Path, PathBuf};

use super::{CONFIG, INI_PORT};
use crate::Error;

pub(super) fn fresh_dir() -> Result<PathBuf, Error> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("machsim-lcnc-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(Error::io("create working directory"))?;
    Ok(dir)
}

/// Copies the config into `workdir` (LinuxCNC writes next to it) with the run's port in the ini.
pub(super) fn copy_config(workdir: &Path, port: u16) -> Result<(), Error> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(CONFIG);
    for entry in std::fs::read_dir(&source).map_err(Error::io("read the LinuxCNC config"))? {
        let path = entry.map_err(Error::io("read the LinuxCNC config"))?.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        let mut bytes = std::fs::read(&path).map_err(Error::io("read the LinuxCNC config"))?;
        if path.extension().is_some_and(|e| e == "ini") {
            let text = String::from_utf8_lossy(&bytes).replace(INI_PORT, &format!("-p {port}"));
            bytes = text.into_bytes();
        }
        std::fs::write(workdir.join(name), bytes)
            .map_err(Error::io("write the LinuxCNC config"))?;
    }
    Ok(())
}
