//! What the firmware writes: read on a thread of its own, handed to the owner, and kept back where the fault stage says.

use std::io::Read;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use super::Shared;
use super::points::is_marker_prefix;
use crate::Error;
use crate::query::Hold;

impl Shared {
    /// Firmware output goes to the owner only, unchanged; the status word is remembered on the way. While a query of the
    /// broker waits for replies, the lines it asked for are kept back from the owner (module `query`).
    pub(super) fn firmware_wrote(
        self: &Arc<Self>,
        bytes: &[u8],
        line: &mut Vec<u8>,
        sent: &mut usize,
    ) {
        let mut state = self.lock();
        let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
        let was_holding = state.points.holding();
        for &byte in bytes {
            let kept = line.len() < 4096;
            if kept {
                line.push(byte);
            }
            // A line of the tap and the reply a delay waits for are kept back whole (spec kthx part D).
            if state.capture.is_none()
                && state.swallow == 0
                && state.silent_status.is_none()
                && !state.wire.holds_for_garble()
                && !state.points.holds_next_reply()
                && !is_marker_prefix(line)
            {
                // Everything of the line that was held back while a capture was set or an answer is dropped goes now.
                if kept {
                    out.extend_from_slice(line.get(*sent..).unwrap_or_default());
                    *sent = line.len();
                } else {
                    out.push(byte);
                }
            }
            if byte == b'\n' {
                state.line_done(line, *sent, &mut out);
                line.clear();
                *sent = 0;
            }
        }
        if state.hold == Hold::Wanted && state.is_quiet() {
            state.hold = Hold::Held;
        }
        state.points.keep_behind(&mut out, was_holding);
        let markers = std::mem::take(&mut state.points.markers);
        self.changed.notify_all();
        let release = state
            .wire
            .welcome_wait
            .as_ref()
            .is_some_and(|wait| wait.welcomed);
        let target = state
            .owner
            .filter(|_| !out.is_empty())
            .and_then(|owner| Some((owner, state.clients.get(&owner)?.clone())));
        drop(state);
        if let Some((owner, sink)) = target {
            self.write_to(owner, &sink, &out);
        }
        if release {
            self.release_welcome();
        }
        self.act_on(markers);
    }
}

/// Reads what the firmware of `epoch` writes until it closes, the broker closes, or a later firmware replaces it.
pub(super) fn spawn_reader(
    shared: &Arc<Shared>,
    mut reader: TcpStream,
    epoch: u64,
) -> Result<(), Error> {
    reader
        .set_read_timeout(Some(Duration::from_millis(100)))
        .map_err(Error::io("set read timeout"))?;
    let shared = Arc::clone(shared);
    thread::spawn(move || {
        let (mut buffer, mut line, mut sent) = ([0_u8; 4096], Vec::new(), 0);
        while !shared.closing.load(Ordering::Relaxed)
            && shared.epoch.load(Ordering::SeqCst) == epoch
        {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => shared.firmware_wrote(&buffer[..n], &mut line, &mut sent),
                Err(e) if is_timeout(&e) => shared.tick(),
                Err(_) => break,
            }
        }
    });
    Ok(())
}

fn is_timeout(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    )
}
