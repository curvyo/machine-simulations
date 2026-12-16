//! The shape of an `Open` request: which of its parts may go together (spec s9ke part B, spec 2vw2 part B).
//!
//! Pure: files, the catalog and the controllers' programs are the server's to check; this only reads the request.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use crate::stream::{ControllerId, SenderRequest};

/// Why `controller` has no sender source, `None` when it has one.
#[must_use]
pub fn no_sender_reason(controller: ControllerId) -> Option<&'static str> {
    match controller {
        ControllerId::Linuxcnc => Some(
            "the sender source works with grblhal and fluidnc; LinuxCNC's linuxcncrsh port: machsim-ctl run --controller linuxcnc",
        ),
        ControllerId::G2core => Some("g2core runs a G-code file to its end; no sender can connect"),
        ControllerId::Grblhal | ControllerId::Fluidnc => None,
    }
}

/// The listen address a TCP text names: `<port>` (on `127.0.0.1`), `<ip>:<port>`, `[<ipv6>]:<port>` or `localhost:<port>`
/// (that exact spelling). Names other than `localhost` are not looked up. `None` for anything else.
#[must_use]
pub fn listen_address(text: &str) -> Option<SocketAddr> {
    let text = text.trim();
    if let Ok(port) = text.parse::<u16>() {
        return Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port));
    }
    if let Some(port) = text.strip_prefix("localhost:") {
        let port = port.parse::<u16>().ok()?;
        return Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port));
    }
    text.parse::<SocketAddr>().ok()
}

/// The part of the request an error is about; the app marks that part of the start screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OpenField {
    /// The machine.
    Machine,
    /// The controller.
    Controller,
    /// The program.
    Program,
    /// The recording.
    Recording,
    /// The sender port.
    Sender,
    /// The job.
    Job,
}

impl OpenField {
    /// The word an error text starts with.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            OpenField::Machine => "machine",
            OpenField::Controller => "controller",
            OpenField::Program => "program",
            OpenField::Recording => "recording",
            OpenField::Sender => "sender",
            OpenField::Job => "job",
        }
    }

    /// The field an error text of [`open_error`] names.
    #[must_use]
    pub fn of_text(text: &str) -> Option<OpenField> {
        let word = text.split(':').next()?;
        [
            OpenField::Machine,
            OpenField::Controller,
            OpenField::Program,
            OpenField::Recording,
            OpenField::Sender,
            OpenField::Job,
        ]
        .into_iter()
        .find(|field| field.name() == word)
    }
}

/// The one error line of a refused `Open`: the field, then the reason.
#[must_use]
pub fn open_error(field: OpenField, reason: &str) -> String {
    format!("{}: {reason}", field.name())
}

/// What the request asks to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Play {
    /// A G-code file on a live controller.
    Program,
    /// A recorded event file.
    Recording,
    /// Nothing: an outside sender connects.
    Sender,
}

/// Checks which parts of an `Open` go together.
///
/// # Errors
/// The error line (see [`open_error`]) for: no machine, none or more than one of program, recording and sender, a program or
/// a sender without a controller, a controller with a recording, a sender on LinuxCNC or g2core.
pub fn check_shape(
    machine: &str,
    controller: Option<ControllerId>,
    program: Option<&str>,
    recording: Option<&str>,
    sender: Option<&SenderRequest>,
) -> Result<Play, String> {
    if machine.trim().is_empty() {
        return Err(open_error(OpenField::Machine, "no machine is chosen"));
    }
    let given = [program.is_some(), recording.is_some(), sender.is_some()]
        .into_iter()
        .filter(|given| *given)
        .count();
    if given > 1 {
        let field = if sender.is_some() {
            OpenField::Sender
        } else {
            OpenField::Program
        };
        return Err(open_error(
            field,
            "give exactly one of program, recording and sender",
        ));
    }
    match (program, recording, sender) {
        (Some(_), None, None) => match controller {
            Some(_) => Ok(Play::Program),
            None => Err(open_error(
                OpenField::Controller,
                "a program needs a controller",
            )),
        },
        (None, Some(_), None) => match controller {
            None => Ok(Play::Recording),
            Some(_) => Err(open_error(
                OpenField::Controller,
                "a recording is played without a controller",
            )),
        },
        (None, None, Some(_)) => match controller {
            Some(id) => match no_sender_reason(id) {
                None => Ok(Play::Sender),
                Some(reason) => Err(open_error(OpenField::Controller, reason)),
            },
            None => Err(open_error(
                OpenField::Controller,
                "a sender needs a controller",
            )),
        },
        _ => Err(open_error(
            OpenField::Program,
            "give a program, a recording or a sender",
        )),
    }
}
