//! One client connection: a reader thread that decodes control lines, and a writer for stream lines.

use std::io::{BufRead, BufReader, Read};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use machsim_core::catalog::Catalog;
use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage, decode_client};

use crate::outbox::{LIMITS, Outbox};

/// A control line is a few dozen bytes; longer lines are refused.
const MAX_LINE: u64 = 4096;

/// What the client sent.
pub enum Inbound {
    /// A control message.
    Message(ClientMessage),
    /// A line that could not be read; the text says why.
    Bad(String),
    /// A `SetJob` whose values could not be read (an unknown `anchor`, a wrong type): an invalid job (`Error job`).
    BadJob(String),
}

/// The two halves of a client connection.
pub struct Conn {
    out: Outbox,
    /// Lines from the client; disconnected when it has gone.
    pub inbox: Receiver<Inbound>,
}

impl Conn {
    /// Starts the reader thread.
    pub fn new(stream: UnixStream) -> std::io::Result<Conn> {
        stream.set_nonblocking(false)?;
        let reader = BufReader::new(stream.try_clone()?);
        let (sender, inbox) = mpsc::channel();
        thread::spawn(move || read_lines(reader, &sender));
        Ok(Conn {
            out: Outbox::new(stream, LIMITS)?,
            inbox,
        })
    }

    /// Sends the `Catalog` (spec 95sn): once per connection, right after `Hello` and its `Program` lines.
    pub fn send_catalog(&mut self) -> std::io::Result<()> {
        let message = Catalog::load()
            .map_err(|error| error.to_string())
            .and_then(|catalog| catalog.message().map_err(|error| error.to_string()))
            .unwrap_or_else(|text| ServerMessage::Error {
                code: ErrorCode::Failed,
                text,
            });
        self.send(&[message])
    }

    /// Queues the messages, one line each, for a client that must have them in full: waits for room, and fails when the
    /// client takes nothing for [`crate::outbox::Limits::stall`] or has gone.
    pub fn send(&mut self, messages: &[ServerMessage]) -> std::io::Result<()> {
        self.out.send(messages)
    }

    /// Queues the messages of a live run and never waits for the client (see [`crate::outbox`]); fails when the client
    /// has gone or is too far behind.
    pub fn send_live(&mut self, messages: &[ServerMessage]) -> std::io::Result<()> {
        self.out.send_live(messages)
    }
}

fn read_lines(mut reader: BufReader<UnixStream>, sender: &mpsc::Sender<Inbound>) {
    let mut number = 0;
    let mut line = String::new();
    loop {
        line.clear();
        number += 1;
        let read = (&mut reader).take(MAX_LINE).read_line(&mut line);
        let inbound = match read {
            Ok(0) | Err(_) => return,
            Ok(read) if !line.ends_with('\n') && read as u64 >= MAX_LINE => {
                drop(sender.send(Inbound::Bad(format!("line {number} is too long"))));
                return;
            }
            Ok(_) => match decode_client(number, &line) {
                Ok(Some(message)) => Inbound::Message(message),
                Ok(None) => continue,
                Err(error) if is_set_job(&line) => Inbound::BadJob(error.to_string()),
                Err(error) => Inbound::Bad(error.to_string()),
            },
        };
        if sender.send(inbound).is_err() {
            return;
        }
    }
}

/// Whether the line is a `SetJob` message (whatever is wrong with its values).
fn is_set_job(line: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(line)
        .is_ok_and(|value| value.get("t").and_then(serde_json::Value::as_str) == Some("SetJob"))
}
