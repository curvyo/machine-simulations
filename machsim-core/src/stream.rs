//! The state stream's messages and their JSON-lines encoding (spec b9zd, `format_version` 1).
//!
//! One JSON object per line, every object has `"t"` (its type). Pure functions: bytes and sockets
//! belong to the callers.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Axis, Machine, Mm, Ns, Rpm, ToolNumber};

/// The stream format this build speaks; any change of encoding or field raises it.
pub const FORMAT_VERSION: u32 = 1;

/// Where the run comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// A finished event file; play, pause, speed and seek work.
    Recorded,
    /// A firmware process that is running now; it can only be watched.
    Live,
}

/// A control message a source accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Control {
    /// Start or continue.
    Play,
    /// Stop the clock.
    Pause,
    /// Change the speed factor.
    Speed,
    /// Jump to a simulated time.
    Seek,
}

/// The travel of one axis.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AxisTravel {
    /// Lowest position.
    pub min: Mm,
    /// Highest position.
    pub max: Mm,
}

/// What the client needs to know about the machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MachineInfo {
    /// The machine's name.
    pub name: String,
    /// Travel per axis in the order X, Y, Z, ...
    pub axes: Vec<AxisTravel>,
}

impl From<&Machine> for MachineInfo {
    fn from(machine: &Machine) -> Self {
        let axes = (0..machine.axis_count())
            .filter_map(|index| u8::try_from(index).ok())
            .filter_map(|index| machine.axis(Axis(index)))
            .map(|axis| AxisTravel {
                min: axis.travel_min,
                max: axis.travel_max,
            })
            .collect();
        MachineInfo {
            name: machine.name().to_owned(),
            axes,
        }
    }
}

/// The playback speed: a factor of real time, or as fast as possible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpeedFactor {
    /// Simulated seconds per wall second; positive and finite.
    Factor(f64),
    /// As fast as the server and the client can go.
    Max,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum SpeedRepr {
    Factor(f64),
    Text(String),
}

impl Serialize for SpeedFactor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            SpeedFactor::Factor(factor) => SpeedRepr::Factor(*factor),
            SpeedFactor::Max => SpeedRepr::Text("max".to_owned()),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SpeedFactor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match SpeedRepr::deserialize(deserializer)? {
            SpeedRepr::Factor(factor) => Ok(SpeedFactor::Factor(factor)),
            SpeedRepr::Text(text) if text == "max" => Ok(SpeedFactor::Max),
            SpeedRepr::Text(text) => Err(serde::de::Error::custom(format!(
                "speed `{text}` is neither a number nor \"max\""
            ))),
        }
    }
}

/// Why the server refused or ended something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Another client is connected.
    Busy,
    /// The source does not accept this control.
    Unsupported,
    /// The message or its values are wrong.
    BadMessage,
    /// The source failed (for a live run: the firmware or its event file).
    Failed,
}

/// A message from the server to the client.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ServerMessage {
    /// Always first.
    Hello {
        /// The stream format.
        format_version: u32,
        /// Recorded or live.
        source: Source,
        /// The machine.
        machine: MachineInfo,
        /// Length of a recorded run.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ns: Option<Ns>,
        /// The control messages the source accepts.
        controls: Vec<Control>,
    },
    /// The tool is at this position (machine coordinates, mm).
    Position {
        /// Simulated time.
        at_ns: Ns,
        /// X.
        x: Mm,
        /// Y.
        y: Mm,
        /// Z.
        z: Mm,
    },
    /// The client clears its trail; the path up to `at_ns` follows.
    Reset {
        /// Simulated time the path runs up to.
        at_ns: Ns,
    },
    /// The spindle output changed.
    Spindle {
        /// When.
        at_ns: Ns,
        /// Running.
        on: bool,
        /// Counter-clockwise.
        ccw: bool,
        /// Programmed speed.
        rpm: Rpm,
    },
    /// The coolant outputs changed.
    Coolant {
        /// When.
        at_ns: Ns,
        /// Flood coolant.
        flood: bool,
        /// Mist coolant.
        mist: bool,
    },
    /// The firmware made a tool current.
    Tool {
        /// When.
        at_ns: Ns,
        /// The tool.
        tool: ToolNumber,
    },
    /// A step left an axis outside its travel.
    OutOfTravel {
        /// When.
        at_ns: Ns,
        /// Which axis.
        axis: Axis,
        /// Where the axis is after the step.
        position: Mm,
    },
    /// The clock after a control message.
    State {
        /// The clock runs.
        playing: bool,
        /// The speed.
        speed: SpeedFactor,
        /// Simulated time.
        at_ns: Ns,
    },
    /// The run is over.
    Ended {
        /// Simulated time of the end.
        at_ns: Ns,
    },
    /// Something was refused or failed.
    Error {
        /// What kind.
        code: ErrorCode,
        /// For people.
        text: String,
    },
}

/// A message from the client to the server.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ClientMessage {
    /// Start or continue the clock.
    Play,
    /// Stop the clock.
    Pause,
    /// Set the speed.
    Speed {
        /// The factor or `"max"`.
        factor: SpeedFactor,
    },
    /// Jump to a simulated time; negative values are refused by the server.
    Seek {
        /// Target time in nanoseconds.
        at_ns: i64,
    },
}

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

/// Reads a server line; `None` for a blank line.
///
/// # Errors
/// [`StreamError`] naming `line` (the caller's 1-based count) or the unsupported `format_version`.
pub fn decode_server(line: usize, text: &str) -> Result<Option<ServerMessage>, StreamError> {
    let message: Option<ServerMessage> = decode(line, text)?;
    if let Some(ServerMessage::Hello { format_version, .. }) = &message
        && *format_version != FORMAT_VERSION
    {
        return Err(StreamError::Version {
            line,
            found: *format_version,
            supported: FORMAT_VERSION,
        });
    }
    Ok(message)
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
