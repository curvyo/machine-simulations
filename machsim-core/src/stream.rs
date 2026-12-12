//! The state stream's messages and their JSON-lines encoding (spec b9zd; `format_version` 2 adds the stock, spec m585;
//! 3 the configuration and the tool changer, spec ed3f).
//!
//! One JSON object per line, every object has `"t"` (its type). Pure functions: bytes and sockets
//! belong to the callers.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::changer::{Changer, ChangerKind, Rack, Slot};
use crate::cut::ToolDetails;
use crate::stock::{CellRect, Stock, StockBox, Tool, ToolKind};
use crate::{Axis, Degrees, Machine, Mm, Ns, Rpm, ToolNumber, Um};

/// The stream format this build speaks; any change of encoding or field raises it.
pub const FORMAT_VERSION: u32 = 3;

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

/// The stock grid of a run: box, cell size and cell counts.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StockInfo {
    /// Lowest X.
    pub x0: Mm,
    /// Lowest Y.
    pub y0: Mm,
    /// Highest X.
    pub x1: Mm,
    /// Highest Y.
    pub y1: Mm,
    /// The uncut top.
    pub top_z: Mm,
    /// The bottom.
    pub bottom_z: Mm,
    /// Cell size.
    pub cell: Mm,
    /// Cells along X.
    pub nx: u32,
    /// Cells along Y.
    pub ny: u32,
}

impl From<&Stock> for StockInfo {
    fn from(stock: &Stock) -> Self {
        let bounds = stock.bounds();
        StockInfo {
            x0: bounds.x0,
            y0: bounds.y0,
            x1: bounds.x1,
            y1: bounds.y1,
            top_z: bounds.top_z,
            bottom_z: bounds.bottom_z,
            cell: stock.cell(),
            nx: stock.nx(),
            ny: stock.ny(),
        }
    }
}

impl StockInfo {
    /// A flat stock of this grid, or `None` when the values do not make the announced grid.
    #[must_use]
    pub fn flat_stock(&self) -> Option<Stock> {
        let bounds = StockBox {
            x0: self.x0,
            y0: self.y0,
            x1: self.x1,
            y1: self.y1,
            top_z: self.top_z,
            bottom_z: self.bottom_z,
        };
        Stock::new(bounds, self.cell)
            .ok()
            .filter(|stock| stock.nx() == self.nx && stock.ny() == self.ny)
    }
}

/// The tip shape of a tool table entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolShape {
    /// Flat end mill.
    Flat,
    /// Ball end mill.
    Ball,
    /// V-bit.
    V,
}

/// One entry of the server's tool table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolInfo {
    /// The tool number.
    pub number: ToolNumber,
    /// The tip shape.
    pub kind: ToolShape,
    /// The diameter.
    pub diameter: Mm,
    /// The included angle of a V-bit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<Degrees>,
    /// The library's name of the tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Number of cutting edges (shown, not simulated).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flutes: Option<u32>,
    /// Cutting length (shown, not simulated).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<Mm>,
}

impl ToolInfo {
    /// The entry of `number` for `tool`.
    #[must_use]
    pub fn new(number: ToolNumber, tool: &Tool) -> ToolInfo {
        ToolInfo {
            number,
            kind: match tool.kind() {
                ToolKind::Flat => ToolShape::Flat,
                ToolKind::Ball => ToolShape::Ball,
                ToolKind::V => ToolShape::V,
            },
            diameter: tool.diameter(),
            angle: tool.angle(),
            name: None,
            flutes: None,
            length: None,
        }
    }

    /// The entry of `number` for `tool` with the library's details.
    #[must_use]
    pub fn described(number: ToolNumber, tool: &Tool, details: Option<&ToolDetails>) -> ToolInfo {
        let mut info = ToolInfo::new(number, tool);
        if let Some(details) = details {
            info.name = Some(details.name.clone());
            info.flutes = details.flutes;
            info.length = details.length;
        }
        info
    }

    /// The tool, or `None` for values no tool has.
    #[must_use]
    pub fn tool(&self) -> Option<Tool> {
        match (self.kind, self.angle) {
            (ToolShape::Flat, _) => Tool::flat(self.diameter).ok(),
            (ToolShape::Ball, _) => Tool::ball(self.diameter).ok(),
            (ToolShape::V, Some(angle)) => Tool::v(self.diameter, angle).ok(),
            (ToolShape::V, None) => None,
        }
    }
}

/// The configuration files a run uses, by name (file stem); `None` is the built-in one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigNames {
    /// The machine file.
    pub machine: Option<String>,
    /// The tool library.
    pub tools: Option<String>,
    /// The material.
    pub material: Option<String>,
}

/// The names (file stems) the server found in its configuration folders, sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Available {
    /// In `machines/`.
    pub machines: Vec<String>,
    /// In `tools/`.
    pub tools: Vec<String>,
    /// In `materials/`.
    pub materials: Vec<String>,
}

/// The tool changer as the client sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangerInfo {
    /// Manual or magazine.
    pub kind: ChangerKind,
    /// How long one change takes.
    pub change_time_ns: Ns,
    /// The magazine slots (empty for a manual changer).
    pub slots: Vec<Slot>,
    /// Where the magazine is drawn; `null` for a manual changer.
    pub rack: Option<Rack>,
}

impl From<&Changer> for ChangerInfo {
    fn from(changer: &Changer) -> Self {
        ChangerInfo {
            kind: changer.kind(),
            change_time_ns: changer.change_time(),
            slots: changer.slots().to_vec(),
            rack: changer.rack(),
        }
    }
}

/// The material of the stock: its name and colour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialInfo {
    /// The material's name.
    pub name: String,
    /// `#rrggbb`.
    pub color: String,
}

/// What a warning is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningCode {
    /// A magazine slot holds a tool the loaded library does not contain.
    UnknownSlotTool,
    /// The program changed to a tool that is in no magazine slot.
    NotInMagazine,
    /// The program changed to a tool the library does not contain.
    UnknownTool,
}

/// A warning about the configuration, sent in `Hello`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarningLine {
    /// What kind.
    pub code: WarningCode,
    /// For people.
    pub text: String,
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
    /// A configuration file is missing or invalid; the old configuration stays.
    Config,
}

/// A message from the server to the client.
// `Hello` is large (format 3 added the configuration); it is sent once per connection and every message is encoded
// and dropped right after it is made, so boxing its fields would only cost readability at every construction site.
#[allow(clippy::large_enum_variant)]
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
        /// The stock grid; `null` when the server runs without stock.
        stock: Option<StockInfo>,
        /// The tool table; a number without an entry is a flat 6 mm end mill.
        tools: Vec<ToolInfo>,
        /// The configuration files in use.
        config: ConfigNames,
        /// The configuration files there are.
        available: Available,
        /// The tool changer.
        changer: ChangerInfo,
        /// The material of the stock; `null` for the built-in stock.
        material: Option<MaterialInfo>,
        /// Warnings about the configuration (for example `unknown_slot_tool`).
        warnings: Vec<WarningLine>,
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
    /// New absolute heights of a rectangle of stock cells (the bounding rectangle of the cells that changed).
    StockDelta {
        /// Simulated time.
        at_ns: Ns,
        /// First column.
        i0: u32,
        /// First row.
        j0: u32,
        /// Columns.
        w: u32,
        /// Rows.
        h: u32,
        /// Heights in micrometres, row-major (`h` rows of `w`).
        heights_um: Vec<Um>,
    },
    /// The client clears its trail and sets every stock cell to `top_z`; the path up to `at_ns` follows.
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
    /// The machine stops for a tool change; `Tool` follows at `at_ns + duration_ns`.
    ToolChange {
        /// When the wait begins (after a seek or for a late client: now).
        at_ns: Ns,
        /// The tool before, if any.
        from: Option<ToolNumber>,
        /// The new tool.
        to: ToolNumber,
        /// The magazine slot of `to`; `null` for a manual changer or a tool outside the magazine.
        slot: Option<u32>,
        /// How long the wait lasts from `at_ns`.
        duration_ns: Ns,
    },
    /// Something worth telling; the run goes on.
    Warning {
        /// When.
        at_ns: Ns,
        /// What kind.
        code: WarningCode,
        /// For people.
        text: String,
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
    /// Use other configuration files (names as in `Hello.available`); a missing field keeps the current one.
    Configure {
        /// The machine file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
        /// The tool library.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tools: Option<String>,
        /// The material.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material: Option<String>,
    },
    /// Read the current configuration files again.
    Reload,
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
