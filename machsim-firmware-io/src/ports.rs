//! The sender ports of a simulator: the listen address and its loopback rule, and the TCP and pty listeners that are bound
//! once and outlive one firmware process (spec 2vw2, ADR 0nvx).

use std::io::Write;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::activity::{Connected, Via};
use crate::broker::Shared;
use crate::{Error, Simulator, pty};

/// What a sender that comes while no firmware runs is told.
pub const OFF: &str = "[MSG:machsim: the controller is off; press Start in the app]\r\n";

/// How many connections wait for a firmware that is starting; more are told the controller is off.
const MAX_PARKED: usize = 32;

/// What the listeners point at: the firmware of the moment, or nothing, or a firmware that is starting (senders that
/// come then wait for it, so that the first reply they get is the firmware's).
#[derive(Default)]
pub(crate) struct Slot {
    shared: Option<Arc<Shared>>,
    starting: bool,
    parked: Vec<TcpStream>,
}

impl Slot {
    /// The slot of the listeners of one firmware.
    pub(crate) fn of(shared: Arc<Shared>) -> Slot {
        Slot {
            shared: Some(shared),
            ..Slot::default()
        }
    }
}

/// The listeners' current firmware, if any.
pub(crate) type Target = Arc<Mutex<Slot>>;

/// The listen address a `--tcp` value names: `<port>` (on `127.0.0.1`), `<ip>:<port>`, `[<ipv6>]:<port>` or
/// `localhost:<port>`. Names other than `localhost` are not looked up.
///
/// # Errors
/// [`Error::BadAddress`] for anything else.
pub fn listen_address(text: &str) -> Result<SocketAddr, Error> {
    machsim_core::open::listen_address(text).ok_or_else(|| Error::BadAddress(text.to_owned()))
}

/// [`listen_address`] and the loopback rule: an address that is not loopback (`127.0.0.0/8`, `::1`) needs `open_to_network`
/// (Frage mea6, default A).
///
/// # Errors
/// [`Error::BadAddress`], or [`Error::NotLoopback`] without `open_to_network`.
pub fn checked_address(text: &str, open_to_network: bool) -> Result<SocketAddr, Error> {
    let address = listen_address(text)?;
    if !address.ip().is_loopback() && !open_to_network {
        return Err(Error::NotLoopback(text.trim().to_owned()));
    }
    Ok(address)
}

/// What the server prints and shows when the sender port is open to the network.
#[must_use]
pub fn network_warning(address: &str) -> String {
    format!(
        "The sender port {address} is open to the network: anyone who can reach this computer can move the simulated machine. GRBL's protocol has no password."
    )
}

/// What to bind.
#[derive(Clone, Debug, Default)]
pub struct PortsConfig {
    /// The TCP address, already checked with [`checked_address`]; `None` for no TCP port.
    pub tcp: Option<SocketAddr>,
    /// Open a pty.
    pub pty: bool,
}

/// The TCP port and the pty a sender connects to. They are bound once and kept across firmware processes: [`Ports::attach`]
/// points them at the firmware of the moment, [`Ports::detach`] (power off) disconnects the TCP senders and makes every
/// new sender hear that the controller is off.
pub struct Ports {
    tcp: Option<SocketAddr>,
    pty: Option<Arc<PtyPath>>,
    target: Target,
    /// Ends the TCP listener when the last [`Ports`] that shares it is dropped (or on [`Ports::close`]).
    tcp_stop: Arc<StopOnDrop>,
    /// Ends the pty bridge of this value.
    pty_stop: Arc<AtomicBool>,
}

/// The slave device of a pty bridge. It changes when a fault closes the sender's end (spec kthx part B): the bridge then
/// opens a new pty and tells whoever listens.
pub(crate) struct PtyPath {
    path: Mutex<PathBuf>,
    told: Mutex<Option<Told>>,
}

/// What is called with the new slave device when the bridge opens a pty again.
type Told = Box<dyn Fn(&Path) + Send>;

impl PtyPath {
    fn new(path: PathBuf) -> Arc<PtyPath> {
        Arc::new(PtyPath {
            path: Mutex::new(path),
            told: Mutex::new(None),
        })
    }

    pub(crate) fn current(&self) -> PathBuf {
        self.path
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// A new pty replaces the old one.
    fn reopened(&self, path: &Path) {
        path.clone_into(
            &mut self
                .path
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        if let Some(told) = self
            .told
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
        {
            told(path);
        }
    }
}

/// A stop flag that is set when its last owner lets go.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Ports {
    /// Binds the ports.
    ///
    /// # Errors
    /// [`Error::SenderPortTaken`] when the address cannot be bound, [`Error::Pty`] when no pty can be opened.
    pub fn bind(config: &PortsConfig) -> Result<Ports, Error> {
        let target: Target = Arc::new(Mutex::new(Slot::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let mut ports = Ports {
            tcp: None,
            pty: None,
            target: Arc::clone(&target),
            tcp_stop: Arc::new(StopOnDrop(Arc::clone(&stop))),
            pty_stop: Arc::new(AtomicBool::new(false)),
        };
        if let Some(wanted) = config.tcp {
            ports.tcp = Some(spawn_tcp(wanted, &target, &stop)?);
        }
        if config.pty {
            ports.pty = Some(spawn_pty(&target, &ports.pty_stop)?);
        }
        Ok(ports)
    }

    /// The same TCP listener and firmware target with the pty switched on or off. The TCP port is never closed or bound
    /// again, so a failure (no pty can be opened) leaves `self` as it was; the listener ends when the last of the two
    /// values is dropped, the pty of a value when that value is.
    ///
    /// # Errors
    /// [`Error::Pty`] when no pty can be opened.
    pub fn with_pty(&self, pty: bool) -> Result<Ports, Error> {
        let mut ports = Ports {
            tcp: self.tcp,
            pty: None,
            target: Arc::clone(&self.target),
            tcp_stop: Arc::clone(&self.tcp_stop),
            pty_stop: Arc::new(AtomicBool::new(false)),
        };
        if pty {
            ports.pty = Some(spawn_pty(&ports.target, &ports.pty_stop)?);
        }
        Ok(ports)
    }

    /// Stops listening: the listeners end within a moment and the address can be bound again. A firmware the ports
    /// point at keeps its senders until it is powered off.
    pub fn close(&self) {
        self.tcp_stop.0.store(true, Ordering::Relaxed);
        self.pty_stop.store(true, Ordering::Relaxed);
    }

    /// The bound TCP address.
    #[must_use]
    pub fn tcp(&self) -> Option<SocketAddr> {
        self.tcp
    }

    /// The device a serial sender opens; a new one after a `drop` fault closed the old one.
    #[must_use]
    pub fn pty(&self) -> Option<PathBuf> {
        self.pty.as_ref().map(|pty| pty.current())
    }

    /// `told` is called with the new slave device whenever the bridge opens one again (spec kthx part B, a `drop` fault on
    /// a pty): the old path then ends for the sender.
    pub fn on_pty_reopened(&self, told: impl Fn(&Path) + Send + 'static) {
        if let Some(pty) = &self.pty {
            *pty.told
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Box::new(told));
        }
    }

    /// Whether the TCP port is reachable from other computers.
    #[must_use]
    pub fn network(&self) -> bool {
        self.tcp.is_some_and(|address| !address.ip().is_loopback())
    }

    /// A firmware is about to start: a TCP sender that connects now waits for it instead of being told the controller is
    /// off, and a pty sender's bytes wait too. [`Ports::attach`] lets them in, [`Ports::detach`] (also after a start that
    /// failed) tells them the controller is off.
    pub fn starting(&self) {
        lock(&self.target).starting = true;
    }

    /// Lets senders in to `simulator`, the waiting ones first; a sender that is connected to an earlier firmware stays
    /// with that one.
    pub fn attach(&self, simulator: &Simulator) {
        let shared = simulator.shared();
        let parked = {
            let mut slot = lock(&self.target);
            slot.shared = Some(Arc::clone(&shared));
            slot.starting = false;
            std::mem::take(&mut slot.parked)
        };
        for stream in parked {
            // The address is the peer's, as the accept loop gives it.
            let peer = stream
                .peer_addr()
                .map_or_else(|_| "unknown".to_owned(), |address| address.to_string());
            shared.attach_tcp(stream, peer);
        }
    }

    /// Power off: the TCP senders are disconnected, and a sender that comes later is told the controller is off.
    pub fn detach(&self) {
        let (shared, parked) = {
            let mut slot = lock(&self.target);
            slot.starting = false;
            (slot.shared.take(), std::mem::take(&mut slot.parked))
        };
        for stream in parked {
            tell_off(stream);
        }
        if let Some(shared) = shared {
            shared.disconnect_all();
        }
    }

    /// Power off of `simulator`: its TCP senders are disconnected, and the ports stop pointing at it. When they point at a
    /// later firmware already (an `Open` took the ports over), that one stays attached.
    pub fn detach_from(&self, simulator: &Simulator) {
        let own = simulator.shared();
        let parked = {
            let mut slot = lock(&self.target);
            if slot
                .shared
                .as_ref()
                .is_some_and(|now| Arc::ptr_eq(now, &own))
            {
                slot.shared = None;
                slot.starting = false;
                std::mem::take(&mut slot.parked)
            } else {
                Vec::new()
            }
        };
        for stream in parked {
            tell_off(stream);
        }
        own.disconnect_all();
    }

    /// A start that failed: the senders that wait for it are told the controller is off. A firmware the ports point at
    /// stays attached.
    pub fn abandon_start(&self) {
        let parked = {
            let mut slot = lock(&self.target);
            slot.starting = false;
            std::mem::take(&mut slot.parked)
        };
        for stream in parked {
            tell_off(stream);
        }
    }

    /// Writes the `tcp <addr>` and `pty <path>` lines (TCP first), the first thing a script reads.
    ///
    /// # Errors
    /// The writer fails.
    pub fn announce(&self, out: &mut impl Write) -> std::io::Result<()> {
        if let Some(address) = self.tcp {
            writeln!(out, "tcp {address}")?;
        }
        if let Some(pty) = &self.pty {
            writeln!(out, "pty {}", pty.current().display())?;
        }
        out.flush()
    }
}

impl Drop for Ports {
    fn drop(&mut self) {
        self.pty_stop.store(true, Ordering::Relaxed);
    }
}

fn lock(target: &Target) -> std::sync::MutexGuard<'_, Slot> {
    // A panicked holder leaves a whole value; reading on is better than a second panic.
    target
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Binds `wanted` and accepts senders for whatever firmware `target` holds; returns the bound address.
pub(crate) fn spawn_tcp(
    wanted: SocketAddr,
    target: &Target,
    stop: &Arc<AtomicBool>,
) -> Result<SocketAddr, Error> {
    let listener = TcpListener::bind(wanted).map_err(|_| Error::SenderPortTaken(wanted))?;
    let address = listener.local_addr().map_err(Error::io("local address"))?;
    listener
        .set_nonblocking(true)
        .map_err(Error::io("listener mode"))?;
    let (target, stop) = (Arc::clone(target), Arc::clone(stop));
    thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, peer)) => {
                    let mut slot = lock(&target);
                    if let Some(shared) = slot.shared.clone() {
                        drop(slot);
                        shared.attach_tcp(stream, peer.to_string());
                    } else if slot.starting && slot.parked.len() < MAX_PARKED {
                        drop(stream.set_nonblocking(false));
                        slot.parked.push(stream);
                    } else {
                        drop(slot);
                        tell_off(stream);
                    }
                }
                // Nothing to accept now, or a failure that passes (no descriptor left, a connection that was reset
                // before it was taken): the port stays open for the life of the server, so the loop goes on.
                Err(_) => thread::sleep(Duration::from_millis(20)),
            }
        }
    });
    Ok(address)
}

fn tell_off(mut stream: TcpStream) {
    drop(stream.set_nonblocking(false));
    drop(stream.write_all(OFF.as_bytes()));
    drop(stream.shutdown(std::net::Shutdown::Both));
}

/// Opens a pty and bridges it to whatever firmware `target` holds; returns the slave device a sender opens.
pub(crate) fn spawn_pty(target: &Target, stop: &Arc<AtomicBool>) -> Result<Arc<PtyPath>, Error> {
    let pty = pty::open()?;
    let mut master = pty.master;
    let (target, stop) = (Arc::clone(target), Arc::clone(stop));
    let path = PtyPath::new(pty.slave);
    let own = Arc::clone(&path);
    thread::spawn(move || {
        use std::io::Read;
        let mut buffer = [0_u8; 4096];
        // The firmware and the id of this opener in it; the opener is told once per opening that the controller is off.
        let mut bound: Option<(Arc<Shared>, u64)> = None;
        let mut told_off = false;
        while !stop.load(Ordering::Relaxed) {
            // A fault met while lines were released closes the sender on another thread: the bridge looks for it
            // between reads, so a master that has nothing to read is waited for in slices.
            if bound
                .as_ref()
                .is_some_and(|(shared, id)| shared.fault_closed(*id))
            {
                if !reopen(&mut bound, &mut master, &own) {
                    break;
                }
                told_off = false;
                continue;
            }
            if !readable(&master) {
                continue;
            }
            match master.read(&mut buffer) {
                Ok(n) if n > 0 => {
                    // A firmware that is starting gets what the sender wrote once it is there.
                    let current = loop {
                        let slot = lock(&target);
                        if slot.shared.is_none() && slot.starting && !stop.load(Ordering::Relaxed) {
                            drop(slot);
                            thread::sleep(Duration::from_millis(20));
                            continue;
                        }
                        break slot.shared.clone();
                    };
                    let Some(current) = current else {
                        bound = None;
                        if !told_off {
                            told_off = true;
                            drop(master.write_all(OFF.as_bytes()));
                        }
                        continue;
                    };
                    told_off = false;
                    if bound
                        .as_ref()
                        .is_none_or(|(shared, _)| !Arc::ptr_eq(shared, &current))
                    {
                        let Ok(writer) = master.try_clone() else {
                            continue;
                        };
                        let id = current.register(
                            Box::new(writer),
                            Connected {
                                via: Via::Pty,
                                peer: own.current().display().to_string(),
                            },
                        );
                        bound = Some((current, id));
                    }
                    let closed = bound
                        .as_ref()
                        .is_some_and(|(shared, id)| shared.client_wrote(*id, &buffer[..n]));
                    if closed {
                        // A fault closed the sender's end: the sender's reads end, and the next sender gets a new pty.
                        if !reopen(&mut bound, &mut master, &own) {
                            break;
                        }
                        told_off = false;
                    }
                }
                // The slave was closed: the sender is gone; the next opener is a new sender.
                _ => {
                    if let Some((shared, id)) = bound.take() {
                        shared.client_left(id);
                    }
                    told_off = false;
                    thread::sleep(Duration::from_millis(100));
                }
            }
        }
    });
    Ok(path)
}

/// A fault closed the sender's end of the pty: the sender's reads end (the master is replaced and closed), and the next
/// sender gets a new pty. False when no pty can be opened.
fn reopen(
    bound: &mut Option<(Arc<Shared>, u64)>,
    master: &mut std::fs::File,
    own: &PtyPath,
) -> bool {
    if let Some((shared, id)) = bound.take() {
        shared.client_left(id);
    }
    let Ok(next) = pty::open() else {
        return false;
    };
    *master = next.master;
    own.reopened(&next.slave);
    true
}

/// Whether the master has something to read (or has hung up) within a slice of time.
fn readable(master: &std::fs::File) -> bool {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let slice = Timespec {
        tv_sec: 0,
        tv_nsec: 50_000_000,
    };
    let mut fds = [PollFd::new(master, PollFlags::IN)];
    // An interrupted or failed wait is read as readable: the read that follows tells the truth.
    poll(&mut fds, Some(&slice)).map_or(true, |ready| ready > 0)
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;

    #[test]
    fn switching_the_pty_keeps_the_tcp_listener_until_the_last_value_is_dropped() {
        let tcp = Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
        let first = Ports::bind(&PortsConfig { tcp, pty: false }).unwrap();
        let address = first.tcp().unwrap();
        let second = first.with_pty(true).unwrap();
        assert!(second.pty().is_some() && second.tcp() == Some(address));
        drop(first);
        assert!(std::net::TcpStream::connect(address).is_ok());
        drop(second);
        let mut tries = 0;
        while std::net::TcpStream::connect(address).is_ok() && tries < 100 {
            tries += 1;
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(std::net::TcpStream::connect(address).is_err());
    }

    #[test]
    fn the_forms_of_a_listen_address() {
        let loopback = |port| SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
        assert_eq!(listen_address("5000").unwrap(), loopback(5000));
        assert_eq!(listen_address("0").unwrap(), loopback(0));
        assert_eq!(listen_address("127.0.0.1:41234").unwrap(), loopback(41234));
        assert_eq!(listen_address("localhost:7").unwrap(), loopback(7));
        assert_eq!(listen_address("[::1]:9").unwrap().to_string(), "[::1]:9");
        assert_eq!(
            listen_address("0.0.0.0:5").unwrap().to_string(),
            "0.0.0.0:5"
        );
    }

    #[test]
    fn anything_else_is_a_bad_address() {
        for text in [
            "nonsense",
            "",
            "1.2.3.4",
            "example.org:80",
            "localhost",
            "70000",
            "::1:5",
        ] {
            assert!(
                matches!(listen_address(text), Err(Error::BadAddress(_))),
                "{text}"
            );
        }
    }

    #[test]
    fn a_non_loopback_address_needs_the_switch() {
        for text in ["0.0.0.0:0", "192.168.1.5:5000", "[::]:0"] {
            let error = checked_address(text, false).unwrap_err().to_string();
            assert_eq!(
                error,
                format!(
                    "{text} is not a loopback address; add --open-to-network to let other computers connect"
                )
            );
            assert!(checked_address(text, true).is_ok());
        }
        for text in ["0", "127.0.0.1:0", "127.9.9.9:1", "[::1]:0", "localhost:0"] {
            assert!(checked_address(text, false).is_ok(), "{text}");
        }
    }

    #[test]
    fn a_sender_that_comes_while_nothing_is_attached_is_told_the_controller_is_off_and_closed() {
        use std::io::Read;
        let ports = Ports::bind(&PortsConfig {
            tcp: Some("127.0.0.1:0".parse().unwrap()),
            pty: false,
        })
        .unwrap();
        let mut stream = TcpStream::connect(ports.tcp().unwrap()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        assert_eq!(text, OFF);
    }

    #[test]
    fn a_sender_that_comes_while_the_firmware_starts_waits_and_hears_off_only_when_the_start_fails()
    {
        use std::io::Read;
        let ports = Ports::bind(&PortsConfig {
            tcp: Some("127.0.0.1:0".parse().unwrap()),
            pty: false,
        })
        .unwrap();
        ports.starting();
        let mut stream = TcpStream::connect(ports.tcp().unwrap()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        let mut byte = [0_u8; 1];
        let waited = stream.read(&mut byte).unwrap_err();
        assert!(
            matches!(
                waited.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ),
            "{waited:?}"
        );
        ports.detach();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        assert_eq!(text, OFF);
    }

    #[test]
    fn a_taken_port_is_named() {
        let first = Ports::bind(&PortsConfig {
            tcp: Some("127.0.0.1:0".parse().unwrap()),
            pty: false,
        })
        .unwrap();
        let address = first.tcp().unwrap();
        let error = Ports::bind(&PortsConfig {
            tcp: Some(address),
            pty: false,
        })
        .err()
        .unwrap();
        assert_eq!(
            error.to_string(),
            format!("the sender port {address} is taken")
        );
    }

    #[test]
    fn the_lines_are_tcp_first_then_pty() {
        let ports = Ports::bind(&PortsConfig {
            tcp: Some("127.0.0.1:0".parse().unwrap()),
            pty: true,
        })
        .unwrap();
        let mut out = Vec::new();
        ports.announce(&mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].starts_with("tcp 127.0.0.1:"), "{text}");
        assert!(lines[1].starts_with("pty /dev/pts/"), "{text}");
        assert!(!ports.network());
    }
}
