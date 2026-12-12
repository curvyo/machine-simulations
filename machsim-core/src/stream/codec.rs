//! Converts stream messages to JSON lines, one message per line.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::{ClientMessage, FORMAT_VERSION, ServerMessage};
use crate::stock::CellRect;

/// A line that could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StreamError {
    /// Not a message of this format.
    #[error("stream line {line}: {text}")]
    Line {
        /// 1-based line number, blank lines counted.
        line: usize,
        /// What the JSON reader said.
        text: String,
    },
    /// A `Hello` of another format.
    #[error(
        "stream line {line}: stream format {found} not supported, this build speaks {supported}"
    )]
    Version {
        /// 1-based line number.
        line: usize,
        /// The version the line announces.
        found: u32,
        /// [`FORMAT_VERSION`].
        supported: u32,
    },
}

/// One server message as a line (no line break).
#[must_use]
pub fn encode_server(message: &ServerMessage) -> String {
    encode(message)
}

/// One client message as a line (no line break).
#[must_use]
pub fn encode_client(message: &ClientMessage) -> String {
    encode(message)
}

/// Just the type and version of a line.
#[derive(Deserialize)]
struct VersionProbe {
    t: String,
    format_version: u32,
}

/// Reads a server line; `None` for a blank line. A `StockDelta` must hold `w * h` heights.
///
/// # Errors
/// [`StreamError`] naming `line` (the caller's 1-based count) or the unsupported `format_version`.
pub fn decode_server(line: usize, text: &str) -> Result<Option<ServerMessage>, StreamError> {
    let message: Option<ServerMessage> = decode(line, text).map_err(|error| {
        // A `Hello` of another format may lack fields of this one; its version is the better message.
        match serde_json::from_str::<VersionProbe>(text) {
            Ok(probe) if probe.t == "Hello" && probe.format_version != FORMAT_VERSION => {
                StreamError::Version {
                    line,
                    found: probe.format_version,
                    supported: FORMAT_VERSION,
                }
            }
            _ => error,
        }
    })?;
    match &message {
        Some(ServerMessage::Hello { format_version, .. }) if *format_version != FORMAT_VERSION => {
            Err(StreamError::Version {
                line,
                found: *format_version,
                supported: FORMAT_VERSION,
            })
        }
        Some(ServerMessage::StockDelta {
            w, h, heights_um, ..
        }) if heights_um.len() as u64 != u64::from(*w) * u64::from(*h) => Err(StreamError::Line {
            line,
            text: format!(
                "StockDelta has {} heights, w * h is {}",
                heights_um.len(),
                u64::from(*w) * u64::from(*h)
            ),
        }),
        _ => Ok(message),
    }
}

/// Reads the server lines of one connection: [`decode_server`], and a `StockDelta` must lie inside the grid of the
/// last `Hello` (which must have a stock).
#[derive(Clone, Debug, Default)]
pub struct ServerDecoder {
    grid: Option<(u32, u32)>,
}

impl ServerDecoder {
    /// A decoder that has not seen a `Hello` yet.
    #[must_use]
    pub fn new() -> ServerDecoder {
        ServerDecoder::default()
    }

    /// Reads one line; `None` for a blank line.
    ///
    /// # Errors
    /// [`StreamError`] as [`decode_server`], or a `StockDelta` outside the grid naming `line`.
    pub fn decode(
        &mut self,
        line: usize,
        text: &str,
    ) -> Result<Option<ServerMessage>, StreamError> {
        let message = decode_server(line, text)?;
        match &message {
            Some(ServerMessage::Hello { stock, .. }) => {
                self.grid = stock.map(|stock| (stock.nx, stock.ny));
            }
            Some(ServerMessage::StockDelta { i0, j0, w, h, .. }) => {
                let rect = CellRect {
                    i0: *i0,
                    j0: *j0,
                    w: *w,
                    h: *h,
                };
                if !self.grid.is_some_and(|(nx, ny)| rect.fits(nx, ny)) {
                    return Err(StreamError::Line {
                        line,
                        text: format!(
                            "StockDelta {w} x {h} at ({i0}, {j0}) lies outside the stock grid {}",
                            self.grid
                                .map_or("(none)".to_owned(), |(nx, ny)| format!("{nx} x {ny}"))
                        ),
                    });
                }
            }
            _ => {}
        }
        Ok(message)
    }
}

/// Reads a client line; `None` for a blank line.
///
/// # Errors
/// [`StreamError::Line`] naming `line` (the caller's 1-based count).
pub fn decode_client(line: usize, text: &str) -> Result<Option<ClientMessage>, StreamError> {
    decode(line, text)
}

fn encode<M: Serialize>(message: &M) -> String {
    // invariant: the message types hold only numbers, strings, booleans and finite floats; JSON
    // output of those cannot fail (a NaN or infinite float is written as `null`).
    serde_json::to_string(message).unwrap_or_else(|_| "{}".to_owned())
}

fn decode<M: DeserializeOwned>(line: usize, text: &str) -> Result<Option<M>, StreamError> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    serde_json::from_str(text)
        .map(Some)
        .map_err(|error| StreamError::Line {
            line,
            text: error.to_string(),
        })
}
