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
    /// The sender port cannot be bound.
    #[error("the sender port {0} is taken")]
    SenderPortTaken(std::net::SocketAddr),
    /// The text is not a listen address.
    #[error("`{0}` is not a port, <ip>:<port>, [<ipv6>]:<port> or localhost:<port>")]
    BadAddress(String),
    /// A listen address that is not loopback was given without the switch that opens the port to the network.
    #[error("{0} is not a loopback address; add --open-to-network to let other computers connect")]
    NotLoopback(String),
    /// The firmware process ended before the run was over.
    #[error("firmware exited early ({0})")]
    ExitedEarly(ExitStatus),
    /// The firmware never accepted a connection.
    #[error("firmware did not accept a connection within 15 s")]
    NotReady,
    /// The firmware emptied the event file that holds the program block: it was built before the patch that appends.
    #[error(
        "the firmware at {} overwrote the program block of the event file; rebuild it with scripts/build_grblhal.sh",
        .0.display()
    )]
    StaleFirmware(PathBuf),
    /// The program was not sent to its end because the run was stopped.
    #[error("the run was stopped before the program was sent")]
    Cancelled,
    /// The firmware answered a setup line with an error.
    #[error("firmware rejected setup line `{line}`: {reply}")]
    SetupRejected {
        /// The line that was sent.
        line: String,
        /// The firmware's answer.
        reply: String,
    },
    /// FluidNC is not built; the message names the script that builds it.
    #[error("FluidNC not found at {}; build it with scripts/build_fluidnc.sh or pass --firmware <path>", .0.display())]
    FluidNcMissing(PathBuf),
    /// The tap file of FluidNC has a line the converter cannot read.
    #[error(transparent)]
    Tap(#[from] crate::TapError),
    /// g2core is not built; the message names the script that builds it.
    #[error("g2core not found at {}; build it with scripts/build_g2core.sh or pass --firmware <path>", .0.display())]
    G2CoreMissing(PathBuf),
    /// g2core's simulator failed; the text is the last lines of what it said.
    #[error("g2core: {0}")]
    G2Core(String),
    /// The steps file or the recording of g2core has a line the adapter cannot read.
    #[error(transparent)]
    G2CoreConvert(#[from] crate::ConvertError),
    /// LinuxCNC is not built; the message names the script that builds it.
    #[error("LinuxCNC not found at {}; build it with scripts/build_linuxcnc.sh or pass --firmware <path>", .0.display())]
    LinuxCncMissing(PathBuf),
    /// LinuxCNC or one of its helpers failed; the text is the last lines of what it said.
    #[error("LinuxCNC: {0}")]
    LinuxCnc(String),
    /// The sampler output could not be converted.
    #[error(transparent)]
    Sampler(#[from] crate::SamplerError),
    /// The program has more lines than the sender takes.
    #[error("the program has {lines} lines, more than the 100000 a run takes")]
    ProgramTooLong {
        /// How many lines it has.
        lines: usize,
    },
    /// A program line is longer than the firmware's line buffer allows.
    #[error("program line {line} is {bytes} bytes long, more than the 240 the firmware takes")]
    LineTooLong {
        /// 1-based physical line.
        line: usize,
        /// Its length.
        bytes: usize,
    },
    /// A program line holds a carriage return that is not part of a line break.
    #[error("program line {line} contains a carriage return")]
    LineBreak {
        /// 1-based physical line.
        line: usize,
    },
    /// The firmware answered a program line with an error.
    #[error("the firmware rejected `{line}`: {reply}")]
    LineRejected {
        /// The line as it was sent.
        line: String,
        /// The firmware's answer.
        reply: String,
    },
    /// The firmware did not stop for a tool change.
    #[error("the firmware did not wait for `~`")]
    ToolChangeNotWaiting,
    /// The firmware closed the connection while a program was sent.
    #[error("the firmware closed the connection")]
    ConnectionClosed,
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
