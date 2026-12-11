//! Bridges any number of senders to the one connection the simulator has, one sender at a time.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use crate::Error;
use crate::pty;

/// Ctrl-F: the firmware shuts down cleanly once it is idle.
const SHUTDOWN: u8 = 0x06;
const BUSY: &[u8] = b"[MSG:busy: another sender is connected]\r\n";

type Sink = Box<dyn Write + Send>;

#[derive(Default)]
struct State {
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
}

struct Shared {
    state: Mutex<State>,
    upstream: Mutex<TcpStream>,
    closing: AtomicBool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        // invariant: no code panics while holding the lock, so it is never poisoned.
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn send_upstream(&self, bytes: &[u8]) {
        let mut stream = self
            .upstream
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // A failed write means the firmware is gone; the caller notices through the process.
        drop(stream.write_all(bytes));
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
            for &byte in bytes {
                if byte == b'\n' || byte == b'\r' {
                    state.partial = 0;
                } else if byte > b' ' && byte < 0x80 && !matches!(byte, b'?' | b'~' | b'!') {
                    state.partial += 1;
                }
            }
            drop(state);
            self.send_upstream(bytes);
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
            if state.partial > 0 {
                // An unfinished line must not become the start of the next sender's line: end it with a word
                // the firmware rejects without executing anything, and drop its `error` answer.
                state.partial = 0;
                state.swallow += 1;
                drop(state);
                self.send_upstream(b"#\n");
            }
        }
    }

    /// Firmware output goes to the owner only, unchanged; the status word is remembered on the way.
    fn firmware_wrote(&self, bytes: &[u8], line: &mut Vec<u8>) {
        let mut state = self.lock();
        let swallowing = state.swallow > 0;
        for &byte in bytes {
            if byte == b'\n' {
                if swallowing && (line.starts_with(b"ok") || line.starts_with(b"error")) {
                    state.swallow -= 1;
                }
                if let Some(status) = line.strip_prefix(b"<") {
                    let word: Vec<u8> = status
                        .iter()
                        .copied()
                        .take_while(|b| !matches!(b, b'|' | b'>'))
                        .collect();
                    state.machine = Some(String::from_utf8_lossy(&word).into_owned());
                }
                line.clear();
            } else if line.len() < 4096 {
                line.push(byte);
            }
        }
        if swallowing {
            return;
        }
        if let Some(owner) = state.owner
            && let Some(sink) = state.clients.get_mut(&owner)
            && sink.write_all(bytes).and_then(|()| sink.flush()).is_err()
        {
            state.clients.remove(&owner);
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
            upstream: Mutex::new(upstream),
            closing: AtomicBool::new(false),
        });
        let from_firmware = Arc::clone(&shared);
        thread::spawn(move || {
            let (mut buffer, mut line) = ([0_u8; 4096], Vec::new());
            while !from_firmware.closing.load(Ordering::Relaxed) {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => from_firmware.firmware_wrote(&buffer[..n], &mut line),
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
