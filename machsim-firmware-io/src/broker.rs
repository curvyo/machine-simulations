//! Bridges any number of senders to the one connection the simulator has, one sender at a time.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;
use std::time::Instant;

use machsim_core::dump::LineCounts;

use crate::Error;
use crate::activity::{Activity, Connected, Via};
use crate::ports::{self, Target};
use crate::query::{Capture, Hold};

/// Ctrl-F: the firmware shuts down cleanly once it is idle.
const SHUTDOWN: u8 = 0x06;
const SOFT_RESET: u8 = 0x18;
const BUSY: &[u8] = b"[MSG:busy: another sender is connected]\r\n";

/// How long a write to a sender may take before the sender is disconnected: a peer that never reads must not hold the
/// firmware's output (or the server) back.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// How many TCP senders are kept at once; a new one beyond it takes the place of the oldest that has written nothing (one
/// that wrote without owning the port was refused and disconnected at once).
const MAX_TCP_SENDERS: usize = 32;

/// What the broker writes to a sender. Each sink has its own lock, so that a slow sender holds back its own writes only,
/// never the state of the broker.
type Sink = Arc<Mutex<Box<dyn Write + Send>>>;

#[derive(Default)]
pub(crate) struct State {
    next_id: u64,
    owner: Option<u64>,
    clients: HashMap<u64, Sink>,
    /// The senders that have written a byte (an idle connection is the first to make room).
    written: HashSet<u64>,
    /// A Ctrl-F from a sender is dropped: its power belongs to whoever runs the firmware (the sender source of spec 2vw2).
    refuse_shutdown: bool,
    pub(crate) machine: Option<String>,
    shutdown_sent: bool,
    senders_done: u32,
    /// Characters of the owner's current line (realtime characters and blanks do not count).
    partial: usize,
    /// Answers still to be dropped: the firmware replies to the line we cancelled for a sender that left.
    swallow: u32,
    /// Lines of the owner the firmware has not answered yet (every line end counts, blank lines too).
    outstanding: u32,
    /// `?` the owner sent that no status report has answered yet. A firmware that answers status requests late (a homing
    /// cycle answers none until it ends) writes one report for all that came meanwhile, so a report the broker's own
    /// query takes is shared with the owner when this is not zero.
    status_wanted: u32,
    /// The last byte of the owner was a carriage return: a line feed right behind it ends nothing (grblHAL answers a
    /// CR LF pair once).
    after_cr: bool,
    /// The owner's lines since the run began.
    pub(crate) counts: LineCounts,
    /// Whether the broker keeps the owner's next line back for its own queries (module `query`).
    pub(crate) hold: Hold,
    /// The owner's bytes kept back while `hold` is `Held`.
    held: Vec<u8>,
    /// How many leading bytes of `held` are counted already (the lines of a sender that left during the hold).
    held_counted: usize,
    /// The replies the broker's own query is waiting for.
    pub(crate) capture: Option<Capture>,
    /// What the sender did since power-on (spec 2vw2).
    pub(crate) activity: Activity,
    /// When a status report last came from the firmware, whoever asked for it.
    pub(crate) last_status: Option<Instant>,
    /// TCP senders by id, to disconnect them at power off.
    closers: HashMap<u64, TcpStream>,
}

/// Realtime bytes (and Ctrl-F) go to the firmware at once even while the owner's lines are held back.
fn is_realtime(byte: u8) -> bool {
    matches!(byte, b'?' | b'!' | b'~' | SOFT_RESET | SHUTDOWN) || byte >= 0x80
}

impl State {
    /// Counts the owner's lines in `bytes`; nothing is held back.
    fn count(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if byte == SOFT_RESET {
                // The firmware drops the lines it has not answered and answers none of them.
                // An answer still to be dropped belonged to a line that reset flushed.
                self.outstanding = 0;
                self.swallow = 0;
                self.partial = 0;
                self.status_wanted = 0;
                self.after_cr = false;
                self.activity.realtime(byte);
                self.activity.reset();
            } else if byte == b'\n' || byte == b'\r' {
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
                self.activity.line_end();
            } else {
                self.after_cr = false;
                if is_realtime(byte) {
                    self.activity.realtime(byte);
                    self.status_wanted += u32::from(byte == b'?');
                } else {
                    self.activity.text_byte(byte);
                    if byte > b' ' && byte < 0x80 {
                        self.partial += 1;
                    }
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
        let mut now = Vec::new();
        for &byte in bytes {
            if byte == SOFT_RESET {
                // What was held is dropped by the reset, as the firmware drops its own queue.
                self.held.clear();
                self.held_counted = 0;
                self.count(&[byte]);
            }
            if is_realtime(byte) {
                if byte != SOFT_RESET {
                    self.activity.realtime(byte);
                    self.status_wanted += u32::from(byte == b'?');
                }
                now.push(byte);
            } else {
                self.held.push(byte);
            }
        }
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
    /// Held by a `Prober::read` from its first to its last byte.
    pub(crate) probing: Mutex<()>,
    closing: Arc<AtomicBool>,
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

    /// Ends the hold and sends the owner's bytes it kept back (counted now) to the firmware. The upstream is locked before
    /// the state is let go, so a sender's next bytes cannot get ahead of them; the write itself runs without the state
    /// lock, which the firmware reader needs to drain what the firmware prints meanwhile.
    pub(crate) fn release_hold(&self) {
        let mut state = self.lock();
        state.hold = Hold::Off;
        let held = std::mem::take(&mut state.held);
        let counted = std::mem::take(&mut state.held_counted);
        state.count(held.get(counted..).unwrap_or_default());
        self.changed.notify_all();
        if held.is_empty() {
            return;
        }
        let mut stream = self
            .upstream
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        drop(state);
        drop(stream.write_all(&held));
    }

    pub(crate) fn register(&self, sink: Box<dyn Write + Send>, who: Connected) -> u64 {
        let mut state = self.lock();
        state.next_id += 1;
        let id = state.next_id;
        state.clients.insert(id, Arc::new(Mutex::new(sink)));
        state.activity.joined(id, who);
        id
    }

    /// A TCP sender connected; its reader runs on a thread of its own until it closes.
    pub(crate) fn attach_tcp(self: &Arc<Self>, stream: TcpStream, peer: String) {
        drop(stream.set_nonblocking(false));
        drop(stream.set_nodelay(true));
        drop(stream.set_write_timeout(Some(WRITE_TIMEOUT)));
        if !self.make_room() {
            let mut stream = stream;
            drop(stream.write_all(BUSY));
            drop(stream.shutdown(std::net::Shutdown::Both));
            return;
        }
        let (Ok(writer), Ok(closer)) = (stream.try_clone(), stream.try_clone()) else {
            return;
        };
        let id = self.register(
            Box::new(writer),
            Connected {
                via: Via::Tcp,
                peer,
            },
        );
        self.lock().closers.insert(id, closer);
        let shared = Arc::clone(self);
        let reader = thread::Builder::new().spawn(move || {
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
        if reader.is_err() {
            // No thread to read with: the sender is let go (its stream went with the closure).
            self.drop_client(id);
            self.client_left(id);
        }
    }

    /// Room for one more TCP sender: true when there is, or when the oldest idle one (never wrote, not the owner) was
    /// disconnected to make it.
    fn make_room(&self) -> bool {
        let mut state = self.lock();
        if state.closers.len() < MAX_TCP_SENDERS {
            return true;
        }
        let idle = state
            .closers
            .keys()
            .copied()
            .filter(|id| !state.written.contains(id) && state.owner != Some(*id))
            .min();
        let Some(id) = idle else {
            return false;
        };
        state.clients.remove(&id);
        let closer = state.closers.remove(&id);
        drop(state);
        if let Some(closer) = closer {
            drop(closer.shutdown(std::net::Shutdown::Both));
        }
        true
    }

    /// Writes to a sender without the state lock; a sender that cannot be written to in time is disconnected.
    fn write_to(&self, id: u64, sink: &Sink, bytes: &[u8]) {
        let written = {
            let mut sink = sink
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            sink.write_all(bytes).and_then(|()| sink.flush()).is_ok()
        };
        if !written {
            self.drop_client(id);
        }
    }

    /// Forgets a sender's sink and closes its connection (a pty sender has none to close).
    fn drop_client(&self, id: u64) {
        let closer = {
            let mut state = self.lock();
            state.clients.remove(&id);
            state.closers.remove(&id)
        };
        if let Some(closer) = closer {
            drop(closer.shutdown(std::net::Shutdown::Both));
        }
    }

    /// Power off: every TCP sender is disconnected.
    pub(crate) fn disconnect_all(&self) {
        let closers: Vec<TcpStream> = self.lock().closers.drain().map(|(_, c)| c).collect();
        for stream in closers {
            drop(stream.shutdown(std::net::Shutdown::Both));
        }
    }

    /// A sender wrote `bytes`: the first one to write owns the machine, the others are told it is busy (a TCP sender is then
    /// disconnected, so peers that do not own the port never pile up and a new sender can take it once the owner leaves).
    pub(crate) fn client_wrote(&self, id: u64, bytes: &[u8]) {
        let mut state = self.lock();
        state.written.insert(id);
        if state.owner.is_none() {
            state.owner = Some(id);
        }
        if state.owner == Some(id) {
            let kept: Vec<u8>;
            let bytes = if state.refuse_shutdown && bytes.contains(&SHUTDOWN) {
                kept = bytes.iter().copied().filter(|&b| b != SHUTDOWN).collect();
                &kept[..]
            } else {
                bytes
            };
            if bytes.contains(&SHUTDOWN) {
                state.shutdown_sent = true;
            }
            let now = state.owner_bytes(bytes);
            drop(state);
            if !now.is_empty() {
                self.send_upstream(&now);
            }
        } else if let Some(sink) = state.clients.get(&id).cloned() {
            let tcp = state.closers.contains_key(&id);
            drop(state);
            self.write_to(id, &sink, BUSY);
            if tcp {
                self.drop_client(id);
            }
        }
    }

    /// From now on a sender's Ctrl-F is dropped instead of shutting the firmware down.
    pub(crate) fn refuse_shutdown_from_senders(&self) {
        self.lock().refuse_shutdown = true;
    }

    pub(crate) fn client_left(&self, id: u64) {
        let mut state = self.lock();
        state.clients.remove(&id);
        state.closers.remove(&id);
        state.written.remove(&id);
        state.activity.left(id);
        if state.owner == Some(id) {
            state.owner = None;
            state.status_wanted = 0;
            state.senders_done += 1;
            let held_lines = !state.held.is_empty();
            if held_lines {
                // Lines it wrote during a dump's hold still go to the firmware when the hold ends, as they would
                // have at once without the dump; they are counted now, and an unfinished one is ended.
                let held = state.held.clone();
                let counted = state.held_counted;
                state.count(&held[counted..]);
                state.held_counted = held.len();
                state.swallow += u32::from(state.partial > 0);
                if state.partial > 0 {
                    state.held.extend_from_slice(b"#\n");
                    state.held_counted = state.held.len();
                }
                state.partial = 0;
            }
            if !held_lines {
                // What it wrote earlier is answered to nobody: the firmware still answers those lines, and the next
                // sender must neither get nor be charged with these answers. The held lines above are still to be answered.
                state.swallow += state.outstanding;
                state.outstanding = 0;
                state.activity.forget_pending();
            }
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
        let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
        for &byte in bytes {
            let kept = line.len() < 4096;
            if kept {
                line.push(byte);
            }
            if state.capture.is_none() && state.swallow == 0 {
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
        self.changed.notify_all();
        let target = state
            .owner
            .filter(|_| !out.is_empty())
            .and_then(|owner| Some((owner, state.clients.get(&owner)?.clone())));
        drop(state);
        if let Some((owner, sink)) = target {
            self.write_to(owner, &sink, &out);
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
            self.last_status = Some(Instant::now());
        }
        let taken = sent == 0
            && self
                .capture
                .as_mut()
                .is_some_and(|capture| capture.takes(text));
        // One report answers every status request that came before it: the one the query took is the owner's `?` too.
        let shared_report = taken && text.starts_with('<') && self.status_wanted > 0;
        if text.starts_with('<') {
            self.status_wanted = 0;
        }
        let mut dropped = false;
        if !taken && (text.starts_with("ok") || text.starts_with("error")) {
            if self.swallow > 0 {
                self.swallow -= 1;
                dropped = true;
            } else {
                self.outstanding = self.outstanding.saturating_sub(1);
                self.counts.answered += 1;
                self.activity.answered(text);
            }
        }
        // What of the line was held back (while a capture waits or an answer is to be dropped) goes now, unless it was
        // the broker's own reply or the answer to drop.
        if (!taken && !dropped) || shared_report {
            out.extend_from_slice(line.get(sent..).unwrap_or_default());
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
            probing: Mutex::new(()),
            closing: Arc::new(AtomicBool::new(false)),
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

    /// The listeners of this one firmware: they end with the broker.
    fn own_target(&self) -> Target {
        Arc::new(Mutex::new(ports::Slot::of(Arc::clone(&self.shared))))
    }

    /// Accepts senders on `127.0.0.1:port` (0 picks a free port).
    pub(crate) fn listen_tcp(&self, port: u16) -> Result<SocketAddr, Error> {
        let wanted = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
        ports::spawn_tcp(wanted, &self.own_target(), &self.shared.closing).map_err(|error| {
            match error {
                Error::SenderPortTaken(_) => Error::PortTaken(port),
                other => other,
            }
        })
    }

    /// Opens a pty and bridges it; returns the slave device a sender opens as a serial port.
    pub(crate) fn listen_pty(&self) -> Result<std::path::PathBuf, Error> {
        ports::spawn_pty(&self.own_target(), &self.shared.closing)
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

impl Drop for Broker {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::Expect;
    use std::net::TcpListener;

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

    /// A broker over a loopback pair; the second stream is the firmware's end.
    fn pair() -> (Arc<Shared>, TcpStream) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let upstream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (firmware, _) = listener.accept().unwrap();
        let broker = Broker::start(upstream).unwrap();
        // The broker handle is dropped with the test; the threads end when the connection does.
        let shared = broker.shared();
        std::mem::forget(broker);
        (shared, firmware)
    }

    /// A sender the test can read: what the broker wrote to it.
    #[derive(Clone, Default)]
    struct Received(Arc<Mutex<Vec<u8>>>);

    impl Write for Received {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn who() -> Connected {
        Connected {
            via: Via::Tcp,
            peer: "test".to_owned(),
        }
    }

    fn read_exactly(stream: &mut TcpStream, length: usize) -> Vec<u8> {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut bytes = vec![0; length];
        stream.read_exact(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn a_soft_reset_of_the_sender_forgets_the_lines_the_firmware_drops() {
        let mut state = State {
            owner: Some(1),
            ..State::default()
        };
        state.count(b"G4 P5\nG1 X1\nG1 X");
        assert!(!state.is_quiet());
        state.count(&[SOFT_RESET]);
        assert_eq!((state.outstanding, state.partial), (0, 0));
        assert!(state.is_quiet());
        state.count(b"$$\n");
        assert_eq!(state.outstanding, 1, "lines after the reset count again");
    }

    #[test]
    fn a_soft_reset_during_a_hold_drops_the_held_lines_and_passes_through() {
        let mut state = State {
            hold: Hold::Held,
            outstanding: 2,
            ..State::default()
        };
        assert_eq!(state.owner_bytes(b"G1 X1\n\x18G1 X2\n"), [SOFT_RESET]);
        assert_eq!(state.outstanding, 0);
        assert_eq!(state.held, b"G1 X2\n");
    }

    #[test]
    fn the_part_of_a_firmware_line_held_back_while_a_capture_ended_is_not_lost() {
        let (shared, _firmware) = pair();
        let received = Received::default();
        let id = shared.register(Box::new(received.clone()), who());
        shared.client_wrote(id, b"?");
        shared.lock().capture = Some(Capture::finished_for_test());
        let (mut line, mut sent) = (Vec::new(), 0);
        shared.firmware_wrote(b"o", &mut line, &mut sent);
        assert!(
            received.0.lock().unwrap().is_empty(),
            "held while the capture is set"
        );
        shared.lock().capture = None;
        shared.firmware_wrote(b"k\r\n", &mut line, &mut sent);
        assert_eq!(*received.0.lock().unwrap(), b"ok\r\n");
    }

    #[test]
    fn lines_written_during_a_hold_by_a_sender_that_leaves_still_reach_the_firmware() {
        let (shared, mut firmware) = pair();
        let id = shared.register(Box::new(Received::default()), who());
        shared.client_wrote(id, b"?");
        let _ = read_exactly(&mut firmware, 1);
        shared.lock().hold = Hold::Held;
        shared.client_wrote(id, b"G0 X10\nM3");
        shared.client_left(id);
        assert_eq!(
            shared.lock().counts.started,
            1,
            "the unfinished line is not a started line"
        );
        shared.release_hold();
        assert_eq!(read_exactly(&mut firmware, 11), b"G0 X10\nM3#\n");
        let state = shared.lock();
        // The held line G0 X10 is unanswered until the firmware's ok; `#` is the one answer to drop.
        assert_eq!((state.outstanding, state.partial, state.swallow), (1, 0, 1));
    }

    #[test]
    fn answers_to_the_lines_of_a_sender_that_left_reach_neither_the_next_sender_nor_its_log() {
        let (shared, _firmware) = pair();
        let first = shared.register(Box::new(Received::default()), who());
        shared.client_wrote(first, b"G0 X1\nG0 X2\nG0 X3\nG0 X");
        shared.client_left(first);
        let received = Received::default();
        let second = shared.register(Box::new(received.clone()), who());
        shared.client_wrote(second, b"G1 X5\n");
        let (mut line, mut sent) = (Vec::new(), 0);
        // Three answers to the first sender's lines, one for the `#` that ended its half line, then the second sender's.
        shared.firmware_wrote(
            b"ok\r\nok\r\nok\r\nerror:3\r\nerror:22\r\n",
            &mut line,
            &mut sent,
        );
        assert_eq!(*received.0.lock().unwrap(), b"error:22\r\n");
        let state = shared.lock();
        let answers: Vec<_> = state
            .activity
            .since(0)
            .0
            .into_iter()
            .filter_map(|item| match item {
                crate::activity::Item::Answer { n, answer } => Some((n, answer)),
                _ => None,
            })
            .collect();
        assert_eq!(answers, [(4, "error:22".to_owned())]);
        assert_eq!((state.swallow, state.outstanding), (0, 0));
    }

    /// A sender that never reads: its writes block until `release` is set.
    struct Stuck {
        release: Arc<(Mutex<bool>, Condvar)>,
    }

    impl Write for Stuck {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let (flag, signal) = &*self.release;
            let mut released = flag.lock().unwrap();
            while !*released {
                released = signal.wait(released).unwrap();
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_sender_that_never_reads_does_not_hold_the_state_of_the_broker() {
        let (shared, _firmware) = pair();
        let owner = shared.register(Box::new(Received::default()), who());
        shared.client_wrote(owner, b"?");
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let stuck = shared.register(
            Box::new(Stuck {
                release: Arc::clone(&release),
            }),
            who(),
        );
        // The busy answer to the second sender blocks on its sink, as a full socket buffer does.
        let writer = Arc::clone(&shared);
        let blocked = thread::spawn(move || writer.client_wrote(stuck, b"x"));
        thread::sleep(Duration::from_millis(200));
        let (sender, done) = std::sync::mpsc::channel();
        let prober = Arc::clone(&shared);
        thread::spawn(move || {
            drop(prober.lock());
            sender.send(()).ok();
        });
        let free = done.recv_timeout(Duration::from_secs(2)).is_ok();
        // Let the blocked write go whatever the result, so that no thread is left behind.
        *release.0.lock().unwrap() = true;
        release.1.notify_all();
        blocked.join().unwrap();
        assert!(
            free,
            "the state lock was held during a write to a sender that does not read"
        );
    }

    #[test]
    fn peers_that_write_without_owning_the_port_are_refused_and_closed_so_a_new_sender_gets_it_after_the_owner_leaves()
     {
        let (shared, _firmware) = pair();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let connect = |shared: &Arc<Shared>| {
            let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let (stream, address) = listener.accept().unwrap();
            shared.attach_tcp(stream, address.to_string());
            peer
        };
        let mut owner = connect(&shared);
        owner.write_all(b"?").unwrap();
        let wait = |condition: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(5);
            while !condition() && Instant::now() < end {
                thread::sleep(Duration::from_millis(5));
            }
            assert!(condition(), "not reached in 5 s");
        };
        wait(&|| shared.lock().owner.is_some());
        // Far more peers than the limit each write once: every one is told it is busy, then disconnected.
        for _ in 0..3 * MAX_TCP_SENDERS {
            let mut peer = connect(&shared);
            peer.write_all(b"G0 X1\n").unwrap();
            let mut text = Vec::new();
            peer.read_to_end(&mut text).unwrap();
            assert_eq!(text, BUSY, "told it is busy and closed");
        }
        wait(&|| shared.lock().closers.len() == 1);
        assert!(
            shared.lock().written.len() == 1,
            "only the owner has written"
        );
        // The owner leaves; the next sender that writes owns the port.
        drop(owner);
        wait(&|| shared.lock().owner.is_none());
        let mut next = connect(&shared);
        next.write_all(b"?").unwrap();
        wait(&|| shared.lock().owner.is_some());
        let mut byte = [0_u8; 1];
        next.set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        assert!(
            next.read(&mut byte).is_err(),
            "the new owner is not told it is busy"
        );
    }

    #[test]
    fn more_idle_connections_than_the_limit_make_room_for_the_newest_and_never_for_the_owner() {
        let (shared, _firmware) = pair();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut peers = Vec::new();
        for index in 0..=MAX_TCP_SENDERS {
            let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            let (stream, address) = listener.accept().unwrap();
            shared.attach_tcp(stream, address.to_string());
            if index == 0 {
                // The first connection writes and owns the machine: it is not the one that makes room.
                let mut peer_writer = peer.try_clone().unwrap();
                peer_writer.write_all(b"?").unwrap();
                let end = Instant::now() + Duration::from_secs(5);
                while !shared.lock().written.contains(&1) && Instant::now() < end {
                    thread::sleep(Duration::from_millis(5));
                }
            }
            peers.push(peer);
        }
        assert_eq!(shared.lock().closers.len(), MAX_TCP_SENDERS);
        // The second connection (the oldest idle one) was disconnected; the owner and the newest are there.
        let mut byte = [0_u8; 1];
        peers[1]
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        assert_eq!(
            peers[1].read(&mut byte).unwrap(),
            0,
            "the idle one was kept"
        );
        assert!(shared.lock().closers.contains_key(&1));
        assert!(
            shared
                .lock()
                .closers
                .contains_key(&(MAX_TCP_SENDERS as u64 + 1))
        );
    }

    /// Review finding (spec anjs, c27 under load): during a homing cycle the firmware answers no status request and, when the
    /// cycle ends, one report for every request that came meanwhile, so the broker's own full report and the sender's `?`
    /// share one line, which the broker's query took for itself and the sender waited for in vain.
    #[test]
    fn one_report_for_the_brokers_request_and_the_senders_question_reaches_both() {
        let (shared, _firmware) = pair();
        let received = Received::default();
        let id = shared.register(Box::new(received.clone()), who());
        shared.lock().capture = Some(Capture::new(Expect::Status));
        shared.client_wrote(id, b"?");
        let (mut line, mut sent) = (Vec::new(), 0);
        shared.firmware_wrote(
            b"<Idle|MPos:0.000,0.000,0.000|FS:0,0|FW:grblHAL>\r\n",
            &mut line,
            &mut sent,
        );
        assert_eq!(
            *received.0.lock().unwrap(),
            b"<Idle|MPos:0.000,0.000,0.000|FS:0,0|FW:grblHAL>\r\n",
            "the sender's `?` is answered"
        );
        assert_eq!(shared.lock().capture.as_ref().unwrap().done(), Some(true));
    }

    #[test]
    fn a_report_the_sender_has_had_is_not_given_to_it_twice() {
        let (shared, _firmware) = pair();
        let received = Received::default();
        let id = shared.register(Box::new(received.clone()), who());
        shared.client_wrote(id, b"?");
        let (mut line, mut sent) = (Vec::new(), 0);
        shared.firmware_wrote(b"<Idle|MPos:0.000>\r\n", &mut line, &mut sent);
        shared.lock().capture = Some(Capture::new(Expect::Status));
        shared.firmware_wrote(b"<Idle|MPos:0.000|FW:grblHAL>\r\n", &mut line, &mut sent);
        assert_eq!(*received.0.lock().unwrap(), b"<Idle|MPos:0.000>\r\n");
        assert_eq!(shared.lock().capture.as_ref().unwrap().done(), Some(true));
    }

    #[test]
    fn a_soft_reset_of_the_new_owner_forgets_an_answer_that_will_never_come() {
        let (shared, _firmware) = pair();
        shared.lock().swallow = 1;
        let id = shared.register(Box::new(Received::default()), who());
        shared.client_wrote(id, &[SOFT_RESET]);
        let state = shared.lock();
        assert_eq!(state.swallow, 0);
        assert!(state.is_quiet());
    }

    #[test]
    fn an_ok_for_the_new_owner_in_the_read_of_a_swallowed_error_reaches_it() {
        let (shared, _firmware) = pair();
        let received = Received::default();
        let id = shared.register(Box::new(received.clone()), who());
        shared.client_wrote(id, b"G4 P0\n");
        shared.lock().swallow = 1;
        let (mut line, mut sent) = (Vec::new(), 0);
        shared.firmware_wrote(b"error:3\r\nok\r\n", &mut line, &mut sent);
        assert_eq!(*received.0.lock().unwrap(), b"ok\r\n");
        let state = shared.lock();
        assert_eq!((state.swallow, state.outstanding), (0, 0));
    }

    #[test]
    fn a_status_line_while_an_answer_is_dropped_still_reaches_the_owner() {
        let (shared, _firmware) = pair();
        let received = Received::default();
        let id = shared.register(Box::new(received.clone()), who());
        shared.client_wrote(id, b"?");
        shared.lock().swallow = 1;
        let (mut line, mut sent) = (Vec::new(), 0);
        shared.firmware_wrote(b"<Idle|MPos:0.000>\r\nerr", &mut line, &mut sent);
        shared.firmware_wrote(b"or:3\r\n", &mut line, &mut sent);
        assert_eq!(*received.0.lock().unwrap(), b"<Idle|MPos:0.000>\r\n");
        assert_eq!(shared.lock().swallow, 0);
    }

    #[test]
    fn what_the_sender_wrote_during_a_hold_goes_to_the_firmware_before_what_it_writes_after_it() {
        let (shared, mut firmware) = pair();
        let id = shared.register(Box::new(Received::default()), who());
        shared.lock().hold = Hold::Held;
        shared.client_wrote(id, b"G1 X1\n");
        shared.release_hold();
        shared.client_wrote(id, b"G1 X2\n");
        assert_eq!(read_exactly(&mut firmware, 12), b"G1 X1\nG1 X2\n");
    }
}
