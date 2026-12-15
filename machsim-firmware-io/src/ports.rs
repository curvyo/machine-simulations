//! The sender ports of a simulator: the listen address and its loopback rule, and the TCP and pty listeners that are bound
//! once and outlive one firmware process (spec 2vw2, ADR 0nvx).

use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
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

/// The listeners' current firmware, if any.
pub(crate) type Target = Arc<Mutex<Option<Arc<Shared>>>>;

/// The listen address a `--tcp` value names: `<port>` (on `127.0.0.1`), `<ip>:<port>`, `[<ipv6>]:<port>` or
/// `localhost:<port>`. Names other than `localhost` are not looked up.
///
/// # Errors
/// [`Error::BadAddress`] for anything else.
pub fn listen_address(text: &str) -> Result<SocketAddr, Error> {
    let bad = || Error::BadAddress(text.to_owned());
    let text = text.trim();
    if let Ok(port) = text.parse::<u16>() {
        return Ok(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port));
    }
    if let Some(port) = text.strip_prefix("localhost:") {
        let port = port.parse::<u16>().map_err(|_| bad())?;
        return Ok(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port));
    }
    text.parse::<SocketAddr>().map_err(|_| bad())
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
    pty: Option<PathBuf>,
    target: Target,
    stop: Arc<AtomicBool>,
}

impl Ports {
    /// Binds the ports.
    ///
    /// # Errors
    /// [`Error::SenderPortTaken`] when the address cannot be bound, [`Error::Pty`] when no pty can be opened.
    pub fn bind(config: &PortsConfig) -> Result<Ports, Error> {
        let target: Target = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let mut ports = Ports {
            tcp: None,
            pty: None,
            target: Arc::clone(&target),
            stop: Arc::clone(&stop),
        };
        if let Some(wanted) = config.tcp {
            ports.tcp = Some(spawn_tcp(wanted, &target, &stop)?);
        }
        if config.pty {
            ports.pty = Some(spawn_pty(&target, &stop)?);
        }
        Ok(ports)
    }

    /// The bound TCP address.
    #[must_use]
    pub fn tcp(&self) -> Option<SocketAddr> {
        self.tcp
    }

    /// The device a serial sender opens.
    #[must_use]
    pub fn pty(&self) -> Option<&Path> {
        self.pty.as_deref()
    }

    /// Whether the TCP port is reachable from other computers.
    #[must_use]
    pub fn network(&self) -> bool {
        self.tcp.is_some_and(|address| !address.ip().is_loopback())
    }

    /// Lets senders in to `simulator`; a sender that is connected to an earlier firmware stays with that one.
    pub fn attach(&self, simulator: &Simulator) {
        *lock(&self.target) = Some(simulator.shared());
    }

    /// Power off: the TCP senders are disconnected, and a sender that comes later is told the controller is off.
    pub fn detach(&self) {
        let shared = lock(&self.target).take();
        if let Some(shared) = shared {
            shared.disconnect_all();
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
        if let Some(path) = &self.pty {
            writeln!(out, "pty {}", path.display())?;
        }
        out.flush()
    }
}

impl Drop for Ports {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn lock(target: &Target) -> std::sync::MutexGuard<'_, Option<Arc<Shared>>> {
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
                    let shared = lock(&target).clone();
                    match shared {
                        Some(shared) => shared.attach_tcp(stream, peer.to_string()),
                        None => tell_off(stream),
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break,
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
pub(crate) fn spawn_pty(target: &Target, stop: &Arc<AtomicBool>) -> Result<PathBuf, Error> {
    let pty = pty::open()?;
    let mut master = pty.master;
    let (target, stop) = (Arc::clone(target), Arc::clone(stop));
    let slave = pty.slave.clone();
    thread::spawn(move || {
        use std::io::Read;
        let peer = slave.display().to_string();
        let mut buffer = [0_u8; 4096];
        // The firmware and the id of this opener in it; the opener is told once per opening that the controller is off.
        let mut bound: Option<(Arc<Shared>, u64)> = None;
        let mut told_off = false;
        while !stop.load(Ordering::Relaxed) {
            match master.read(&mut buffer) {
                Ok(n) if n > 0 => {
                    let current = lock(&target).clone();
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
                                peer: peer.clone(),
                            },
                        );
                        bound = Some((current, id));
                    }
                    if let Some((shared, id)) = &bound {
                        shared.client_wrote(*id, &buffer[..n]);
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
    Ok(pty.slave)
}

#[cfg(test)]
mod tests {
    use super::*;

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
