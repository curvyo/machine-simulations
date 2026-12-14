//! Bridges any number of senders to the one connection the simulator has, one sender at a time.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use machsim_core::dump::LineCounts;

use crate::Error;
use crate::pty;
use crate::query::{Capture, Hold};

/// Ctrl-F: the firmware shuts down cleanly once it is idle.
const SHUTDOWN: u8 = 0x06;
const SOFT_RESET: u8 = 0x18;
const BUSY: &[u8] = b"[MSG:busy: another sender is connected]\r\n";

type Sink = Box<dyn Write + Send>;

#[derive(Default)]
pub(crate) struct State {
    next_id: u64,
    owner: Option<u64>,
    clients: HashMap<u64, Sink>,
    machine: Option<String>,
    shutdown_sent: bool,
    senders_done: u32,
    /// Characters of the owner's current line (realtime characters and blanks do not count).
    partial: usize,
    /// Answers still to be dropped: the firmware replies to the line we cancelled for a sender that left.
    swallow: u32,
    /// Lines of the owner the firmware has not answered yet (every line end counts, blank lines too).
    outstanding: u32,
    /// The last byte of the owner was a carriage return: a line feed right behind it ends nothing (grblHAL answers a
    /// CR LF pair once).
    after_cr: bool,
    /// The owner's lines since the run began.
    pub(crate) counts: LineCounts,
    /// Whether the broker keeps the owner's next line back for its own queries (module `query`).
    pub(crate) hold: Hold,
    /// The owner's bytes kept back while `hold` is `Held`.
    held: Vec<u8>,
    /// The replies the broker's own query is waiting for.
    pub(crate) capture: Option<Capture>,
}

/// Realtime bytes (and Ctrl-F) go to the firmware at once even while the owner's lines are held back.
fn is_realtime(byte: u8) -> bool {
    matches!(byte, b'?' | b'!' | b'~' | SOFT_RESET | SHUTDOWN) || byte >= 0x80
}

impl State {
    /// Counts the owner's lines in `bytes`; nothing is held back.
    fn count(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if byte == b'\n' || byte == b'\r' {
                let line_feed_after_cr = byte == b'\n' && self.after_cr;
                self.after_cr = byte == b'\r';
                if line_feed_after_cr {
                    continue;
                }
                if self.partial > 0 {
                    self.counts.started += 1;
                    self.counts.forwarded += 1;
                }
                self.outstanding += 1;
                self.partial = 0;
            } else {
                self.after_cr = false;
                if byte > b' ' && byte < 0x80 && !matches!(byte, b'?' | b'~' | b'!') {
                    self.partial += 1;
                }
            }
        }
    }

    /// What of the owner's `bytes` goes to the firmware now: all of it, or only the realtime bytes while lines are held.
    fn owner_bytes(&mut self, bytes: &[u8]) -> Vec<u8> {
        if self.hold != Hold::Held {
            self.count(bytes);
            return bytes.to_vec();
        }
        let (now, later): (Vec<u8>, Vec<u8>) = bytes.iter().partition(|byte| is_realtime(**byte));
        self.held.extend(later);
        now
    }

    /// Nothing of the owner's is on its way: no line unanswered, none half written, no reply to drop.
    pub(crate) fn is_quiet(&self) -> bool {
        self.swallow == 0
            && self.capture.is_none()
            && (self.owner.is_none() || (self.outstanding == 0 && self.partial == 0))
    }
}

pub(crate) struct Shared {
    state: Mutex<State>,
    /// Signalled when a reply came in or the owner changed: what `query` waits on.
    pub(crate) changed: Condvar,
    upstream: Mutex<TcpStream>,
    closing: AtomicBool,
}

impl Shared {
    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        // invariant: no code panics while holding the lock, so it is never poisoned.
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn send_upstream(&self, bytes: &[u8]) {
        let mut stream = self
            .upstream
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // A failed write means the firmware is gone; the caller notices through the process.
        drop(stream.write_all(bytes));
    }

    /// Ends the hold and returns the owner's bytes it kept back (counted now), to be sent to the firmware.
    pub(crate) fn release_hold(&self) -> Vec<u8> {
        let mut state = self.lock();
        state.hold = Hold::Off;
        let held = std::mem::take(&mut state.held);
        state.count(&held);
        self.changed.notify_all();
        held
    }

    fn register(&self, sink: Sink) -> u64 {
        let mut state = self.lock();
        state.next_id += 1;
        let id = state.next_id;
        state.clients.insert(id, sink);
        id
    }

    /// A sender wrote `bytes`: the first one to write owns the machine, the others are told it is busy.
    fn client_wrote(&self, id: u64, bytes: &[u8]) {
        let mut state = self.lock();
        if state.owner.is_none() {
            state.owner = Some(id);
        }
        if state.owner == Some(id) {
            if bytes.contains(&SHUTDOWN) {
                state.shutdown_sent = true;
            }
            let now = state.owner_bytes(bytes);
            drop(state);
            if !now.is_empty() {
                self.send_upstream(&now);
            }
        } else if let Some(sink) = state.clients.get_mut(&id) {
            drop(sink.write_all(BUSY).and_then(|()| sink.flush()));
        }
    }

    fn client_left(&self, id: u64) {
        let mut state = self.lock();
        state.clients.remove(&id);
        if state.owner == Some(id) {
            state.owner = None;
            state.senders_done += 1;
            state.held.clear();
            state.outstanding = 0;
            state.after_cr = false;
            if state.hold == Hold::Wanted && state.is_quiet() {
                state.hold = Hold::Held;
            }
            if state.partial > 0 {
                // An unfinished line must not become the start of the next sender's line: end it with a word
                // the firmware rejects without executing anything, and drop its `error` answer.
                state.partial = 0;
                state.swallow += 1;
                drop(state);
                self.send_upstream(b"#\n");
            }
        }
        self.changed.notify_all();
    }

    /// Firmware output goes to the owner only, unchanged; the status word is remembered on the way. While a query of the
    /// broker waits for replies, the lines it asked for are kept back from the owner (module `query`).
    fn firmware_wrote(&self, bytes: &[u8], line: &mut Vec<u8>, sent: &mut usize) {
        let mut state = self.lock();
        let swallowing = state.swallow > 0;
        let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
        for &byte in bytes {
            if line.len() < 4096 {
                line.push(byte);
            }
            if state.capture.is_none() {
                out.push(byte);
                *sent = line.len();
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
        self.changed.notify_all();
        if swallowing {
            return;
        }
        if let Some(owner) = state.owner
            && !out.is_empty()
            && let Some(sink) = state.clients.get_mut(&owner)
            && sink.write_all(&out).and_then(|()| sink.flush()).is_err()
        {
            state.clients.remove(&owner);
        }
    }
}

impl State {
    /// A complete line from the firmware: remembers the state word, hands a line the broker's query asked for to it,
    /// and counts the replies to the owner's lines. A line the query did not want, while it waits, is added to `out`
    /// (what of it was not forwarded yet).
    fn line_done(&mut self, line: &[u8], sent: usize, out: &mut Vec<u8>) {
        let text = String::from_utf8_lossy(line);
        let text = text.trim_end();
        if let Some(status) = text.strip_prefix('<') {
            let word: String = status
                .chars()
                .take_while(|c| !matches!(c, '|' | '>'))
                .collect();
            self.machine = Some(word);
        }
        let taken = sent == 0
            && self
                .capture
                .as_mut()
                .is_some_and(|capture| capture.takes(text));
        if !taken && self.capture.is_some() {
            out.extend_from_slice(line.get(sent..).unwrap_or_default());
        }
        if !taken && (text.starts_with("ok") || text.starts_with("error")) {
            if self.swallow > 0 {
                self.swallow -= 1;
            } else {
                self.outstanding = self.outstanding.saturating_sub(1);
                self.counts.answered += 1;
            }
        }
    }
}

/// The front ends of one simulator run.
pub(crate) struct Broker {
    shared: Arc<Shared>,
}

impl Broker {
    /// Takes over the connection to the simulator.
    pub(crate) fn start(upstream: TcpStream) -> Result<Broker, Error> {
        let mut reader = upstream
            .try_clone()
            .map_err(Error::io("clone connection"))?;
        reader
            .set_read_timeout(Some(Duration::from_millis(100)))
            .map_err(Error::io("set read timeout"))?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            upstream: Mutex::new(upstream),
            closing: AtomicBool::new(false),
        });
        let from_firmware = Arc::clone(&shared);
        thread::spawn(move || {
            let (mut buffer, mut line, mut sent) = ([0_u8; 4096], Vec::new(), 0);
            while !from_firmware.closing.load(Ordering::Relaxed) {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => from_firmware.firmware_wrote(&buffer[..n], &mut line, &mut sent),
                    Err(e) if is_timeout(&e) => {}
                    Err(_) => break,
                }
            }
        });
        Ok(Broker { shared })
    }

    /// Accepts senders on `127.0.0.1:port` (0 picks a free port).
    pub(crate) fn listen_tcp(&self, port: u16) -> Result<SocketAddr, Error> {
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|_| Error::PortTaken(port))?;
        let address = listener.local_addr().map_err(Error::io("local address"))?;
        listener
            .set_nonblocking(true)
            .map_err(Error::io("listener mode"))?;
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            while !shared.closing.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => attach_tcp(&shared, stream),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(address)
    }

    /// Opens a pty and bridges it; returns the slave device a sender opens as a serial port.
    pub(crate) fn listen_pty(&self) -> Result<std::path::PathBuf, Error> {
        let pty = pty::open()?;
        let mut master = pty.master;
        let writer = master.try_clone().map_err(Error::io("clone pty"))?;
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let mut writer = Some(writer);
            let (mut buffer, mut id) = ([0_u8; 4096], None);
            while !shared.closing.load(Ordering::Relaxed) {
                match master.read(&mut buffer) {
                    Ok(n) if n > 0 => {
                        let client = *id.get_or_insert_with(|| match writer.take() {
                            Some(sink) => shared.register(Box::new(sink)),
                            None => 0,
                        });
                        shared.client_wrote(client, &buffer[..n]);
                    }
                    // The slave was closed: the sender is gone; the next opener is a new sender.
                    _ => {
                        if let Some(client) = id.take() {
                            shared.client_left(client);
                            writer = master.try_clone().ok();
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        });
        Ok(pty.slave)
    }

    pub(crate) fn send(&self, bytes: &[u8]) {
        self.shared.send_upstream(bytes);
    }

    /// The firmware's last reported state word (`Idle`, `Run`, `Tool`, ...).
    pub(crate) fn machine_state(&self) -> Option<String> {
        self.shared.lock().machine.clone()
    }

    pub(crate) fn has_sender(&self) -> bool {
        self.shared.lock().owner.is_some()
    }

    /// How many senders that wrote something have left.
    pub(crate) fn senders_done(&self) -> u32 {
        self.shared.lock().senders_done
    }

    /// A sender (or we) asked the firmware to shut down.
    pub(crate) fn shutdown_sent(&self) -> bool {
        self.shared.lock().shutdown_sent
    }

    /// The handle the broker's own queries use.
    pub(crate) fn shared(&self) -> Arc<Shared> {
        Arc::clone(&self.shared)
    }

    pub(crate) fn mark_shutdown(&self) {
        self.shared.lock().shutdown_sent = true;
    }

    pub(crate) fn close(&self) {
        self.shared.closing.store(true, Ordering::Relaxed);
    }
}

fn is_timeout(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    )
}

fn attach_tcp(shared: &Arc<Shared>, stream: TcpStream) {
    drop(stream.set_nonblocking(false));
    drop(stream.set_nodelay(true));
    let Ok(writer) = stream.try_clone() else {
        return;
    };
    let id = shared.register(Box::new(writer));
    let shared = Arc::clone(shared);
    thread::spawn(move || {
        let mut stream = stream;
        let mut buffer = [0_u8; 4096];
        loop {
            match stream.read(&mut buffer) {
                Ok(n) if n > 0 => shared.client_wrote(id, &buffer[..n]),
                _ => break,
            }
        }
        shared.client_left(id);
    });
}

impl Drop for Broker {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_carriage_return_and_line_feed_pair_ends_one_line() {
        let mut state = State::default();
        state.count(b"G0 X1\r\nG0 X2\n");
        assert_eq!((state.outstanding, state.counts.started), (2, 2));
    }

    #[test]
    fn a_blank_line_is_answered_but_not_a_started_line() {
        let mut state = State::default();
        state.count(b"G0 X1\n\n   \n");
        assert_eq!((state.outstanding, state.counts.started), (3, 1));
    }

    #[test]
    fn realtime_bytes_do_not_start_a_line_and_a_split_line_counts_once() {
        let mut state = State::default();
        state.count(b"?G0 ");
        state.count(b"~X1");
        assert_eq!((state.partial, state.outstanding), (4, 0));
        state.count(b"\n");
        assert_eq!(
            (state.partial, state.outstanding, state.counts.started),
            (0, 1, 1)
        );
    }

    #[test]
    fn while_lines_are_held_only_realtime_bytes_pass_and_the_rest_is_counted_on_release() {
        let mut state = State {
            hold: Hold::Held,
            ..State::default()
        };
        assert_eq!(state.owner_bytes(b"G1 X1\n?G1 X2\n"), b"?");
        assert_eq!((state.outstanding, state.counts.started), (0, 0));
        assert_eq!(state.held, b"G1 X1\nG1 X2\n");
        state.hold = Hold::Off;
        let held = std::mem::take(&mut state.held);
        state.count(&held);
        assert_eq!((state.outstanding, state.counts.started), (2, 2));
    }

    #[test]
    fn a_state_is_quiet_without_an_owner_or_when_the_owner_has_nothing_on_its_way() {
        let mut state = State::default();
        assert!(state.is_quiet());
        state.owner = Some(1);
        assert!(state.is_quiet());
        state.count(b"G0 X1");
        assert!(!state.is_quiet(), "a line half written");
        state.count(b"\n");
        assert!(!state.is_quiet(), "a line unanswered");
        state.outstanding = 0;
        assert!(state.is_quiet());
        state.swallow = 1;
        assert!(!state.is_quiet(), "an answer still to be dropped");
    }
}
