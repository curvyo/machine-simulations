//! The ways starting, running and stopping a firmware simulator fail.

use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

/// Why a simulator could not be started, driven or stopped.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The simulator binary does not exist.
    #[error(
        "firmware simulator not found at {}; build it with scripts/build_grblhal.sh or pass --firmware <path>",
        .0.display()
    )]
    FirmwareMissing(PathBuf),
    /// The requested TCP port cannot be bound.
    #[error("TCP port {0} is already in use")]
    PortTaken(u16),
    /// The firmware process ended before the run was over.
    #[error("firmware exited early ({0})")]
    ExitedEarly(ExitStatus),
    /// The firmware never accepted a connection.
    #[error("firmware did not accept a connection within 15 s")]
    NotReady,
    /// The firmware answered a setup line with an error.
    #[error("firmware rejected setup line `{line}`: {reply}")]
    SetupRejected {
        /// The line that was sent.
        line: String,
        /// The firmware's answer.
        reply: String,
    },
    /// LinuxCNC is not built; the message names the script that builds it.
    #[error("LinuxCNC not found at {}; build it with scripts/build_linuxcnc.sh or pass --firmware <path>", .0.display())]
    LinuxCncMissing(PathBuf),
    /// LinuxCNC or one of its helpers failed; the text is the last lines of what it said.
    #[error("LinuxCNC: {0}")]
    LinuxCnc(String),
    /// The sampler output could not be converted.
    #[error(transparent)]
    Sampler(#[from] crate::SamplerError),
    /// The pty could not be opened.
    #[error("cannot open a pty: {0}")]
    Pty(String),
    /// A system call failed; the cause is the error's source, so printing the chain shows it once.
    #[error("{what}")]
    Io {
        /// What was being done.
        what: &'static str,
        /// The cause.
        #[source]
        source: io::Error,
    },
}

impl Error {
    pub(crate) fn io(what: &'static str) -> impl FnOnce(io::Error) -> Error {
        move |source| Error::Io { what, source }
    }
}
