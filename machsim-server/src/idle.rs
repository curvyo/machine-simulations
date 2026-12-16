//! The idle source: a server that waits for `Open` (spec s9ke part B). Its `Hello` has source `none`; the configuration
//! of its flags can change as for a recorded run, without a run to restart.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use machsim_core::playback::Playback;
use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage};

use crate::change::{self, Current, Run, bad_job, bad_message, is_change};
use crate::conn::{Conn, Inbound};
use crate::host::{Host, Outcome};
use crate::setup::{Request, Setup};

/// How often the stop flag is looked at while nobody writes.
const POLL: Duration = Duration::from_millis(50);

/// The configuration and playback a client of the idle server starts with.
pub struct Idle {
    current: Mutex<Current>,
}

impl Idle {
    /// The idle server of `request`.
    ///
    /// # Errors
    /// The configuration does not load: the text says why.
    pub fn new(mut request: Request) -> Result<Idle, String> {
        request.run = None;
        let setup = Setup::load(&request)?;
        request.saved.clone_from(&setup.saved);
        let playback = setup.idle();
        Ok(Idle {
            current: Mutex::new(Current { request, playback }),
        })
    }

    pub fn current(&self) -> MutexGuard<'_, Current> {
        // A panicked holder leaves a whole value; reading on is better than a second panic.
        self.current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn unsupported() -> Vec<ServerMessage> {
    vec![ServerMessage::Error {
        code: ErrorCode::Unsupported,
        text: "no run is open; Open one first".to_owned(),
    }]
}

/// Serves one client of the idle server: `Hello`, the `Catalog` (once per connection), then the configuration and `Open`.
pub fn session(
    conn: &mut Conn,
    source: &Idle,
    stop: &AtomicBool,
    host: &Host,
    first: bool,
) -> std::io::Result<Outcome> {
    let mut playback = source.current().playback.clone();
    conn.send(&[playback.hello()])?;
    if first {
        drop(conn.send_catalog());
    }
    while !stop.load(Ordering::Relaxed) {
        match conn.inbox.recv_timeout(POLL) {
            Ok(Inbound::Message(message @ ClientMessage::Open { .. })) => match host.open(&message)
            {
                Ok(()) => return Ok(Outcome::Switched),
                Err(out) => conn.send(&out)?,
            },
            Ok(Inbound::Message(ClientMessage::SaveSetup { name, replace })) => {
                conn.send(&crate::scenario::save(
                    &host.source().request(),
                    &name,
                    replace,
                ))?;
            }
            Ok(Inbound::Message(message)) if is_change(&message) => {
                let out =
                    change::change(&mut source.current(), &Run::Idle, &message, &mut playback);
                conn.send(&out)?;
            }
            Ok(Inbound::Message(_)) => conn.send(&unsupported())?,
            Ok(Inbound::Bad(text)) => conn.send(&[bad_message(text)])?,
            Ok(Inbound::BadJob(text)) => conn.send(&[bad_job(text)])?,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(Outcome::Done),
        }
    }
    Ok(Outcome::Done)
}

impl Setup {
    /// The playback of the idle server: this configuration and no run.
    pub fn idle(&self) -> Playback {
        Playback::idle(self.machine.clone())
            .with_changer(self.changer.clone())
            .with_config(self.hello.clone())
    }
}
