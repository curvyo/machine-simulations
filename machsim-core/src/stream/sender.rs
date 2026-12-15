//! What the stream tells about the outside sender of a live run (spec 2vw2, part A).

use serde::{Deserialize, Serialize};

/// How a sender is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SenderVia {
    /// A TCP connection.
    Tcp,
    /// The serial device (a pty).
    Pty,
}

/// A connected sender.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderPeer {
    /// Over what.
    pub via: SenderVia,
    /// The peer's address for TCP (`127.0.0.1:41234`), the device path for a pty.
    pub peer: String,
}

/// Where a sender connects to and whether one does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderInfo {
    /// The bound TCP address, or `null`.
    pub tcp: Option<String>,
    /// The pty device, or `null`.
    pub pty: Option<String>,
    /// The TCP port is open to the network (not a loopback address).
    pub network: bool,
    /// The connected sender, or `null`.
    pub connected: Option<SenderPeer>,
}
