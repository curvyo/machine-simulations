//! Converts the rows of `halsampler` into events on a background thread.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::BASE_PERIOD_NS;
use crate::halsampler::Converter;
use crate::{Error, SamplerError};

/// Reads `halsampler` rows from `out` and writes the converted events to `events` as they come.
pub(super) fn convert_in_background(
    out: impl Read + Send + 'static,
    events: &Path,
) -> Result<JoinHandle<Result<(), Error>>, Error> {
    let mut file = File::create(events).map_err(Error::io("create the event file"))?;
    Ok(thread::spawn(move || {
        let mut converter = Converter::new(BASE_PERIOD_NS);
        let mut chunk = String::new();
        let mut last_write = Instant::now();
        let mut rows = 0_u64;
        for line in BufReader::new(out).lines() {
            let line = line.map_err(Error::io("read halsampler"))?;
            rows += u64::from(!line.trim().is_empty());
            converter
                .push_line(&line, &mut chunk)
                .map_err(|e: SamplerError| Error::from(e))?;
            // Whoever follows the file (the server's live view) sees events within a tenth of a second.
            if !chunk.is_empty() && last_write.elapsed() > Duration::from_millis(50) {
                file.write_all(chunk.as_bytes())
                    .map_err(Error::io("write the event file"))?;
                chunk.clear();
                last_write = Instant::now();
            }
        }
        file.write_all(chunk.as_bytes())
            .map_err(Error::io("write the event file"))?;
        // A run whose tap delivered nothing has no steps to show, whatever LinuxCNC did.
        if rows == 0 {
            return Err(Error::LinuxCnc(
                "halsampler delivered no samples, so the run has no events".to_owned(),
            ));
        }
        Ok(())
    }))
}
