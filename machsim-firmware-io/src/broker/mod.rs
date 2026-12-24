//! Bridges any number of senders to the one connection the simulator has, one sender at a time.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

mod state;
mod wire;

use crate::Error;
use crate::activity::{Connected, Via};
use crate::ports::{self, Target};
use crate::query::Hold;
use machsim_core::fault::Schedule;
use state::{SHUTDOWN, State};
use wire::Fed;

const BUSY: &[u8] = b"[MSG:busy: another sender is connected]\r\n";

/// How long a write to a sender may take before the sender is disconnected: a peer that never reads must not hold the
/// firmware's output (or the server) back.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// How many TCP senders are kept at once; a new one beyond it takes the place of the oldest that has written nothing (one
/// that wrote without owning the port was refused and disconnected at once).
const MAX_TCP_SENDERS: usize = 32;
/// How long a sender's lines wait behind the broker's own soft reset for the firmware's welcome line.
const WELCOME_WAIT: Duration = Duration::from_secs(5);

/// What the broker writes to a sender. Each sink has its own lock, so that a slow sender holds back its own writes only,
/// never the state of the broker.
type Sink = Arc<Mutex<Box<dyn Write + Send>>>;

pub(crate) struct Shared {
    state: Mutex<State>,
    /// Signalled when a reply came in or the owner changed: what `query` waits on.
    pub(crate) changed: Condvar,
    upstream: Mutex<TcpStream>,
    /// Held by a `Prober::read` from its first to its last byte.
    pub(crate) probing: Mutex<()>,
    closing: Arc<AtomicBool>,
    /// Counts the firmware processes behind the broker: the reader of an earlier one reads no more.
    epoch: AtomicU64,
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
        let fed = state.count(held.get(counted..).unwrap_or_default());
        let owner = state.owner;
        self.changed.notify_all();
        let mut send = held.get(..counted).unwrap_or_default().to_vec();
        send.extend_from_slice(&fed.send);
        if send.is_empty() && fed.reply.is_empty() && !fed.close {
            return;
        }
        let mut stream = self
            .upstream
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        drop(state);
        drop(stream.write_all(&send));
        drop(stream);
        if let Some(owner) = owner {
            self.effects(owner, &fed);
        }
    }

    /// What the fault stage wants done to the sender itself: the replies it gives, and closing its connection. Returns
    /// whether the connection was closed.
    fn effects(&self, id: u64, fed: &Fed) -> bool {
        if !fed.reply.is_empty() {
            let sink = self.lock().clients.get(&id).cloned();
            if let Some(sink) = sink {
                self.write_to(id, &sink, &fed.reply);
            }
        }
        if fed.close {
            self.drop_client(id);
        }
        fed.close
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
                    Ok(n) if n > 0 => drop(shared.client_wrote(id, &buffer[..n])),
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
    ///
    /// Returns whether a fault closed the sender's connection: the pty bridge opens a new pty then.
    pub(crate) fn client_wrote(&self, id: u64, bytes: &[u8]) -> bool {
        let mut state = self.lock();
        if state.wire.restarting {
            // The firmware is being replaced: what is written now is for no firmware.
            return false;
        }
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
            let fed = state.owner_bytes(bytes);
            drop(state);
            if !fed.send.is_empty() {
                self.send_upstream(&fed.send);
            }
            self.effects(id, &fed)
        } else if let Some(sink) = state.clients.get(&id).cloned() {
            let tcp = state.closers.contains_key(&id);
            drop(state);
            self.write_to(id, &sink, BUSY);
            if tcp {
                self.drop_client(id);
            }
            false
        } else {
            false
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
                let fed = state.count(&held[counted..]);
                state.held.truncate(counted);
                state.held.extend_from_slice(&fed.send);
                let ends_line = state.partial > 0 && state.wire.line_reached_firmware();
                state.swallow += u32::from(ends_line);
                if ends_line {
                    state.held.extend_from_slice(b"#\n");
                }
                state.held_counted = state.held.len();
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
            let unfinished = state.partial > 0 && state.wire.line_reached_firmware();
            state.wire.owner_left();
            if unfinished {
                // An unfinished line must not become the start of the next sender's line: end it with a word
                // the firmware rejects without executing anything, and drop its `error` answer.
                state.partial = 0;
                state.swallow += 1;
                drop(state);
                self.send_upstream(b"#\n");
            } else {
                state.partial = 0;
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
            if state.capture.is_none() && state.swallow == 0 && !state.wire.holds_for_garble() {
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
    }

    /// The firmware has printed its welcome line after our soft reset (or the wait is over): the sender's bytes that
    /// waited behind it go on, through the fault stage again.
    fn release_welcome(&self) {
        let mut state = self.lock();
        if state.wire.welcome_wait.take().is_none() {
            return;
        }
        let behind = std::mem::take(&mut state.wire.behind_reset);
        let owner = state.owner;
        let fed = state.owner_bytes(&behind);
        self.changed.notify_all();
        drop(state);
        if !fed.send.is_empty() {
            self.send_upstream(&fed.send);
        }
        if let Some(owner) = owner {
            self.effects(owner, &fed);
        }
    }

    /// Called every 100 ms while the firmware is quiet: a welcome line that never comes must not hold the sender back.
    fn tick(&self) {
        let overdue = self
            .lock()
            .wire
            .welcome_wait
            .as_ref()
            .is_some_and(|wait| wait.since.elapsed() > WELCOME_WAIT);
        if overdue {
            self.release_welcome();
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
        let reader = upstream
            .try_clone()
            .map_err(Error::io("clone connection"))?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            upstream: Mutex::new(upstream),
            probing: Mutex::new(()),
            closing: Arc::new(AtomicBool::new(false)),
            epoch: AtomicU64::new(0),
        });
        spawn_reader(&shared, reader, 0)?;
        Ok(Broker { shared })
    }

    /// Points the broker at a new firmware process (spec kthx part C): the senders, the listeners and the owner stay;
    /// the run's counts, the fault script and everything half done start again. The firmware's welcome line is asked for
    /// with a soft reset of the broker's own, which no sender sees counted, and waited for.
    pub(crate) fn rearm(&self, upstream: TcpStream, faults: Schedule) -> Result<(), Error> {
        let reader = upstream
            .try_clone()
            .map_err(Error::io("clone connection"))?;
        let epoch = self.shared.epoch.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut state = self.shared.lock();
            let welcomes = state.wire.welcomes;
            state.start_over(faults);
            state.wire.welcomes = welcomes;
            *self
                .shared
                .upstream
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = upstream;
        }
        spawn_reader(&self.shared, reader, epoch)?;
        let before = self.shared.lock().wire.welcomes;
        self.shared.send_upstream(&[state::SOFT_RESET]);
        self.wait_welcome(before)
    }

    /// Waits until a welcome line has come after `before` were counted.
    fn wait_welcome(&self, before: u64) -> Result<(), Error> {
        let end = Instant::now() + Duration::from_secs(10);
        let mut state = self.shared.lock();
        while state.wire.welcomes == before {
            let now = Instant::now();
            if now >= end {
                return Err(Error::NotReady);
            }
            state = self
                .shared
                .changed
                .wait_timeout(state, end - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        Ok(())
    }

    /// Senders' bytes are dropped from now until [`Broker::rearm`] has finished: a restart is under way.
    pub(crate) fn set_restarting(&self, restarting: bool) {
        self.shared.lock().wire.restarting = restarting;
    }

    /// The fault script of the run, made again: nothing has fired.
    pub(crate) fn set_faults(&self, faults: Schedule) {
        self.shared.lock().faults = faults;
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
        ports::spawn_pty(&self.own_target(), &self.shared.closing).map(|pty| pty.current())
    }

    pub(crate) fn send(&self, bytes: &[u8]) {
        self.shared.send_upstream(bytes);
    }

    /// Whether a status report that came in after `asked` says the firmware is at rest (see `State::at_rest`); an older
    /// report may predate the program the firmware was just given, and on a busy host the answer to the `?` can lag.
    pub(crate) fn machine_at_rest_since(&self, asked: Instant) -> bool {
        let state = self.shared.lock();
        state.last_status.is_some_and(|at| at >= asked) && state.at_rest()
    }

    /// The position field of the firmware's last status report.
    pub(crate) fn machine_position(&self) -> Option<String> {
        self.shared.lock().position.clone()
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

/// Reads what the firmware of `epoch` writes until it closes, the broker closes, or a later firmware replaces it.
fn spawn_reader(shared: &Arc<Shared>, mut reader: TcpStream, epoch: u64) -> Result<(), Error> {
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

impl Drop for Broker {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wire_tests;
