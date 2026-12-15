//! What the app knows about the server it may have started, and the card that follows from it.

use crate::model::{Connection, Sim};

/// Whether the server is one the app started, and how it is doing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ServerNote {
    /// A server the app did not start, or none: the app only looks at a socket.
    #[default]
    Outside,
    /// The app can start its own server and has not yet.
    NotStarted,
    /// The binary to start is not there; the text is the chip's.
    Missing(String),
    /// The child was started and has not answered yet.
    Starting,
    /// The child answers.
    Running,
    /// The child ended, or did not answer in time.
    Stopped {
        /// `exit code 1`, `signal 9` or `did not start within 15 s`.
        how: String,
        /// The last line it wrote.
        last_line: Option<String>,
    },
}

impl ServerNote {
    /// The app started the server: a child that starts, runs or ended (or could not be started). A missing binary,
    /// a start not asked for and a server somebody else started are not.
    #[must_use]
    pub fn started(&self) -> bool {
        matches!(
            self,
            ServerNote::Starting | ServerNote::Running | ServerNote::Stopped { .. }
        )
    }
}

/// The card over the view, if one is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Card {
    /// No server at the socket; `can_start` when the app may start one.
    NoServer {
        /// The Start server button is offered.
        can_start: bool,
    },
    /// The child was started and does not answer yet.
    Starting,
    /// The child ended.
    Stopped {
        /// The first line under the title: `Exit code 1`.
        how: String,
        /// The log's last line.
        last_line: Option<String>,
    },
}

impl Card {
    /// The card needs the Enter key to start or restart.
    #[must_use]
    pub fn has_button(&self) -> bool {
        matches!(
            self,
            Card::NoServer { can_start: true } | Card::Stopped { .. }
        )
    }
}

/// The card the state asks for.
#[must_use]
pub fn card(sim: &Sim) -> Option<Card> {
    match &sim.server {
        ServerNote::Stopped { how, last_line } => Some(Card::Stopped {
            how: capitalised(how),
            last_line: last_line.clone(),
        }),
        ServerNote::Starting if sim.connection != Connection::Connected => Some(Card::Starting),
        ServerNote::Outside | ServerNote::NotStarted if sim.connection == Connection::Waiting => {
            Some(Card::NoServer {
                can_start: sim.server == ServerNote::NotStarted,
            })
        }
        _ => None,
    }
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The chip's text when the server note overrides the connection's: a missing binary, a stopped child, a starting one.
#[must_use]
pub fn chip(sim: &Sim) -> Option<(String, bool)> {
    match &sim.server {
        // Connected to a server somebody else started, the binary this app could have started does not matter.
        ServerNote::Missing(text) if sim.connection != Connection::Connected => {
            Some((text.clone(), true))
        }
        ServerNote::Stopped { how, .. } => Some((format!("Server stopped ({how})"), true)),
        ServerNote::Starting if sim.connection != Connection::Connected => {
            Some(("Starting server".to_owned(), false))
        }
        _ => None,
    }
}
