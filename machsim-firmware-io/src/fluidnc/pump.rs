//! Follows the tap file of FluidNC and appends its converted events to the event file.

use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::tap::TapConverter;
use crate::Error;

const POLL: Duration = Duration::from_millis(5);

/// The converter thread of a run. Dropping it stops the thread; [`Pump::finish`] also reports what went wrong.
pub(crate) struct Pump {
    stop: Arc<AtomicBool>,
    /// Drain requests made and rounds finished since: a round that starts after a request reads the tap file to its end.
    drain: Arc<(AtomicU64, AtomicU64)>,
    worker: Option<JoinHandle<Result<(), Error>>>,
}

impl Pump {
    /// Starts converting `tap` (which FluidNC creates and appends to) into `events` (which exists and is appended to).
    pub(crate) fn start(tap: PathBuf, events: PathBuf) -> Pump {
        let stop = Arc::new(AtomicBool::new(false));
        let drain = Arc::new((AtomicU64::new(0), AtomicU64::new(0)));
        let worker = {
            let (stop, drain) = (Arc::clone(&stop), Arc::clone(&drain));
            thread::spawn(move || follow(&tap, &events, &stop, &drain))
        };
        Pump {
            stop,
            drain,
            worker: Some(worker),
        }
    }

    /// Returns when everything FluidNC has written to the tap file so far is in the event file (the converter runs on
    /// its own thread and may lag behind, most under load), or when `timeout` is over.
    pub(crate) fn drain(&self, timeout: Duration) {
        let wanted = self.drain.0.fetch_add(1, Ordering::SeqCst) + 1;
        let end = Instant::now() + timeout;
        while self.drain.1.load(Ordering::SeqCst) < wanted && Instant::now() < end {
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// Converts what is left in the tap file and ends the thread.
    ///
    /// # Errors
    /// A tap line that cannot be converted, or a file that cannot be read or written.
    pub(crate) fn finish(mut self) -> Result<(), Error> {
        self.stop.store(true, Ordering::Relaxed);
        match self.worker.take() {
            Some(worker) => worker.join().unwrap_or_else(|_| {
                Err(Error::Io {
                    what: "convert the FluidNC tap file (the converter thread panicked)",
                    source: std::io::Error::other("panic"),
                })
            }),
            None => Ok(()),
        }
    }
}

impl Drop for Pump {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            drop(worker.join());
        }
    }
}

fn follow(
    tap: &PathBuf,
    events: &PathBuf,
    stop: &AtomicBool,
    drain: &(AtomicU64, AtomicU64),
) -> Result<(), Error> {
    let mut out = OpenOptions::new()
        .append(true)
        .open(events)
        .map_err(Error::io("open the event file"))?;
    let mut text = String::new();
    let mut converter = TapConverter::new(&mut text);
    let (mut offset, mut partial) = (0_u64, String::new());
    loop {
        // The flag is read before the file: whatever was written before the stop is seen by this round.
        let finished = stop.load(Ordering::Relaxed);
        let requested = drain.0.load(Ordering::SeqCst);
        if let Ok(mut file) = std::fs::File::open(tap) {
            file.seek(SeekFrom::Start(offset))
                .map_err(Error::io("read the tap file"))?;
            let mut bytes = Vec::new();
            offset += file
                .read_to_end(&mut bytes)
                .map_err(Error::io("read the tap file"))? as u64;
            partial.push_str(&String::from_utf8_lossy(&bytes));
            if let Some(end) = partial.rfind('\n') {
                let complete: String = partial.drain(..=end).collect();
                for line in complete.lines() {
                    converter.push_line(line, &mut text)?;
                }
            }
        }
        if !text.is_empty() {
            out.write_all(text.as_bytes())
                .map_err(Error::io("write the event file"))?;
            text.clear();
        }
        drain.1.store(requested, Ordering::SeqCst);
        if finished {
            return Ok(());
        }
        thread::sleep(POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drain_returns_when_the_tap_file_so_far_is_in_the_event_file() {
        let dir = std::env::temp_dir().join(format!("machsim-pump-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tap, events) = (dir.join("tap.txt"), dir.join("events.txt"));
        std::fs::write(&events, "").unwrap();
        std::fs::write(&tap, "1000 T 2 0\n").unwrap();
        let pump = Pump::start(tap.clone(), events.clone());
        pump.drain(Duration::from_secs(5));
        let text = std::fs::read_to_string(&events).unwrap();
        assert!(text.contains(" T 2"), "{text:?}");
        pump.finish().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
