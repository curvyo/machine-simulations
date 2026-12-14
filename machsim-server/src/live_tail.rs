//! The follower of the firmware's growing event file.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use machsim_core::{ClockRate, FirmwareEvent, parse_events};

/// Reads what the simulator appended to its event file since the last call.
pub(crate) struct Tail {
    path: PathBuf,
    offset: u64,
    partial: String,
}

impl Tail {
    pub(crate) fn new(path: &Path, offset: u64) -> Tail {
        Tail {
            path: path.to_path_buf(),
            offset,
            partial: String::new(),
        }
    }

    pub(crate) fn poll(&mut self) -> Result<Vec<FirmwareEvent>> {
        let Ok(mut file) = std::fs::File::open(&self.path) else {
            return Ok(Vec::new());
        };
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        self.offset += file
            .read_to_end(&mut bytes)
            .context("read the event file")? as u64;
        self.partial
            .push_str(&String::from_utf8(bytes).context("the event file is not text")?);
        let Some(end) = self.partial.rfind('\n') else {
            return Ok(Vec::new());
        };
        let complete: String = self.partial.drain(..=end).collect();
        parse_events(&complete, ClockRate::GRBLHAL_SIM)
            .context("the firmware wrote an event line that cannot be read")
    }
}
