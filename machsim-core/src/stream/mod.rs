//! The state stream's message types, re-exported from one module per group.
//!
//! Spec b9zd; `format_version` 2 adds the stock, spec m585; 3 the configuration and the tool changer, spec ed3f; 4 the probes, the gauge lengths and `Probe`, spec n030; 5 the program, `Line` and `SeekLine`, spec 8s5x; 6 the job, `SetJob`, `SaveJob`, `NewJob`, the live state and the holds, spec hzak; 7 `Catalog` and `Hello.machine_facts`, spec 95sn.
//!
//! One JSON object per line, every object has `"t"` (its type). Pure functions: bytes and sockets
//! belong to the callers.

mod client;
mod codec;
mod configuration;
mod control;
mod error;
mod live;
mod machine;
mod program;
mod server;
mod source;
mod speed;
mod tool;
mod warning;

pub use crate::catalog::{
    CatalogEntry, ControllerKind, FactRow, Kind, MachineFacts, Origin, SnapshotInfo, SourceInfo,
};
pub use client::ClientMessage;
pub use codec::{
    ServerDecoder, StreamError, decode_client, decode_server, encode_client, encode_server,
};
pub use configuration::{Available, ChangerInfo, ConfigNames, MaterialInfo};
pub use control::Control;
pub use error::ErrorCode;
pub use live::{HoldReason, LiveState};
pub use machine::{AxisTravel, MachineInfo, StockInfo};
pub use program::{PROGRAM_CHUNK, ProgramInfo};
pub use server::ServerMessage;
pub use source::Source;
pub use speed::SpeedFactor;
pub use tool::{ToolInfo, ToolShape};
pub use warning::{WarningCode, WarningLine};

/// The stream format this build speaks; any change of encoding or field raises it.
pub const FORMAT_VERSION: u32 = 7;
