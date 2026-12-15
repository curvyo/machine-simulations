//! The link to `machsim-server`: a thread that connects (retrying), reads stream lines and writes controls.

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use machsim_core::stream::{
    ClientMessage, ServerDecoder, ServerMessage, StreamError, encode_client,
};

/// How often the thread looks at the socket and at the controls to send.
const POLL: Duration = Duration::from_millis(20);

/// What the link tells the app.
// A `Hello` makes `Message` large; one event per stream line is made and folded right away.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum NetEvent {
    /// There is no server at the socket (sent at every retry).
    Waiting,
    /// A connection is open.
    Connected,
    /// A stream message.
    Message(ServerMessage),
    /// The connection ended.
    Closed,
    /// The server's `Hello` has another `format_version`; the link stops.
    Unsupported {
        /// The server's version.
        found: u32,
        /// This app's version.
        supported: u32,
    },
    /// A line that is not a message of this format (the text says why).
    BadLine(String),
}

/// How to reach the server.
#[derive(Clone, Debug)]
pub struct NetConfig {
    /// The socket path.
    pub socket: PathBuf,
    /// Pause between two connection attempts.
    pub retry: Duration,
}

/// Where the link looks for the server now; the app changes it when it starts a server of its own.
pub type Target = Arc<Mutex<NetConfig>>;

/// Stops the link thread when dropped.
pub struct Guard {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// The app's end of the link.
pub struct Link {
    /// Events from the server.
    pub events: Receiver<NetEvent>,
    /// Controls to the server; dropped while not connected.
    pub controls: Sender<ClientMessage>,
    /// Keeps the thread running.
    pub guard: Guard,
    /// The socket and the retry pause the thread uses; changing it takes effect at the next attempt.
    pub target: Target,
}

/// Starts the link thread.
#[must_use]
pub fn spawn(config: NetConfig) -> Link {
    let (event_sender, events) = mpsc::channel();
    let (controls, outbox) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let target: Target = Arc::new(Mutex::new(config));
    let thread = {
        let stop = Arc::clone(&stop);
        let target = Arc::clone(&target);
        thread::spawn(move || run(&target, &event_sender, &outbox, &stop))
    };
    Link {
        events,
        controls,
        guard: Guard {
            stop,
            thread: Some(thread),
        },
        target,
    }
}

fn run(
    target: &Target,
    events: &Sender<NetEvent>,
    outbox: &Receiver<ClientMessage>,
    stop: &AtomicBool,
) {
    while !stop.load(Ordering::Relaxed) {
        // A poisoned lock only means a panic elsewhere; the value is still a whole `NetConfig`.
        let config = target
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Ok(connection) = UnixStream::connect(&config.socket) {
            if events.send(NetEvent::Connected).is_err() {
                return;
            }
            let ended = session(connection, events, outbox, stop);
            if ended == Session::Unsupported || events.send(NetEvent::Closed).is_err() {
                return;
            }
        } else {
            // Controls sent while nobody listens must not be replayed to the next server.
            while outbox.try_recv().is_ok() {}
            if events.send(NetEvent::Waiting).is_err() {
                return;
            }
            sleep_unless_stopped(&config, target, stop);
        }
    }
}

/// Waits `config.retry`, or less when the app stops the link or points it at another socket.
fn sleep_unless_stopped(config: &NetConfig, target: &Target, stop: &AtomicBool) {
    let mut left = config.retry;
    while !left.is_zero() && !stop.load(Ordering::Relaxed) {
        let moved = target
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .socket
            != config.socket;
        if moved {
            return;
        }
        let nap = left.min(POLL);
        thread::sleep(nap);
        left -= nap;
    }
}

#[derive(PartialEq, Eq)]
enum Session {
    Closed,
    Unsupported,
}

fn session(
    stream: UnixStream,
    events: &Sender<NetEvent>,
    outbox: &Receiver<ClientMessage>,
    stop: &AtomicBool,
) -> Session {
    if stream.set_read_timeout(Some(POLL)).is_err() {
        return Session::Closed;
    }
    let Ok(mut writer) = stream.try_clone() else {
        return Session::Closed;
    };
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    let mut number = 0;
    let mut decoder = ServerDecoder::new();
    while !stop.load(Ordering::Relaxed) {
        while let Ok(message) = outbox.try_recv() {
            let text = format!("{}\n", encode_client(&message));
            if writer.write_all(text.as_bytes()).is_err() {
                return Session::Closed;
            }
        }
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => return Session::Closed,
            Ok(_) if line.ends_with(b"\n") => {
                number += 1;
                let text = String::from_utf8_lossy(&line).into_owned();
                line.clear();
                let event = match decoder.decode(number, &text) {
                    Ok(Some(message)) => NetEvent::Message(message),
                    Ok(None) => continue,
                    Err(StreamError::Version {
                        found, supported, ..
                    }) => {
                        drop(events.send(NetEvent::Unsupported { found, supported }));
                        return Session::Unsupported;
                    }
                    Err(error) => NetEvent::BadLine(error.to_string()),
                };
                if events.send(event).is_err() {
                    return Session::Unsupported;
                }
            }
            Ok(_) => {}
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return Session::Closed,
        }
    }
    Session::Closed
}
