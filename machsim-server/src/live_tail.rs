//! The follower of the firmware's growing event file.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use machsim_core::{ClockRate, FirmwareEvent, decode_event_bytes, parse_events};

/// Reads what the simulator appended to its event file since the last call.
pub(crate) struct Tail {
    path: PathBuf,
    offset: u64,
    /// Bytes read, up to the end of the last line that is not whole yet; a read may stop inside a character of a message's text.
    partial: Vec<u8>,
}

impl Tail {
    pub(crate) fn new(path: &Path, offset: u64) -> Tail {
        Tail {
            path: path.to_path_buf(),
            offset,
            partial: Vec::new(),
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
        self.partial.extend_from_slice(&bytes);
        let Some(end) = self.partial.iter().rposition(|byte| *byte == b'\n') else {
            return Ok(Vec::new());
        };
        let complete: Vec<u8> = self.partial.drain(..=end).collect();
        parse_events(&decode_event_bytes(&complete), ClockRate::GRBLHAL_SIM)
            .context("the firmware wrote an event line that cannot be read")
    }
}
