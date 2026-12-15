//! The source the clients are served from, and the `Open` that replaces it (spec s9ke part B).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage};

use crate::args::Controller;
use crate::idle::Idle;
use crate::live_source::LiveSource;
use crate::session::Recorded;
use crate::setup::Request;

/// Where clients get their messages from.
pub enum Source {
    /// The recorded events and the configuration they play with now.
    Recorded(Box<Recorded>),
    /// The live run: its job, and the run once it is started.
    Live(Box<LiveSource>),
    /// No run: the server waits for `Open`.
    Idle(Box<Idle>),
}

impl Source {
    /// The request the source runs with now, edited job included: what `Open` changes names in.
    pub fn request(&self) -> Request {
        match self {
            Source::Recorded(recorded) => recorded.request(),
            Source::Live(live) => live.request(),
            Source::Idle(idle) => idle.current().request.clone(),
        }
    }

    /// Powers a live run off for good.
    pub fn shutdown(&self) {
        if let Source::Live(live) = self {
            live.shutdown();
        }
    }
}

/// What a client's session did when it returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The client left, a write failed or the server stops.
    Done,
    /// `Open` replaced the source: the session starts again with the new one on the same connection.
    Switched,
}

/// The source clients are served from, which `Open` replaces, and what it needs to build the next one.
pub struct Host {
    current: Mutex<Arc<Source>>,
    /// The server started without a run: a run that fails is dropped and the server is idle again.
    pub idle_started: bool,
    /// The `--firmware` of the server and the controller it is for.
    pub firmware: Option<(Controller, PathBuf)>,
}

impl Host {
    pub fn new(
        source: Source,
        idle_started: bool,
        firmware: Option<(Controller, PathBuf)>,
    ) -> Host {
        Host {
            current: Mutex::new(Arc::new(source)),
            idle_started,
            firmware,
        }
    }

    /// The source now.
    pub fn source(&self) -> Arc<Source> {
        Arc::clone(&self.lock())
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Arc<Source>> {
        // A panicked holder leaves a whole value; reading on is better than a second panic.
        self.current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Replaces the source; the old one's firmware is stopped.
    pub fn replace(&self, source: Source) {
        let old = std::mem::replace(&mut *self.lock(), Arc::new(source));
        old.shutdown();
    }

    /// A run of an idle-started server failed: the server has no run again (the same configuration, `Hello.run` null).
    /// Nothing changes for a server started with a run.
    pub fn drop_to_idle(&self) -> bool {
        if !self.idle_started {
            return false;
        }
        let request = self.source().request();
        match Idle::new(request) {
            Ok(idle) => {
                self.replace(Source::Idle(Box::new(idle)));
                true
            }
            Err(_) => false,
        }
    }

    /// `Open`: checks everything, then replaces the run. Err is what the client is told; nothing changed then.
    pub fn open(&self, message: &ClientMessage) -> Result<(), Vec<ServerMessage>> {
        crate::open::open(self, message)
    }
}

/// The `Error open` of a refused `Open`.
pub fn open_error(text: String) -> Vec<ServerMessage> {
    vec![ServerMessage::Error {
        code: ErrorCode::Open,
        text,
    }]
}
