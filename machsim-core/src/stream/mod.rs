//! The state stream's message types, re-exported from one module per group.
//!
//! Spec b9zd; `format_version` 2 adds the stock, spec m585; 3 the configuration and the tool changer, spec ed3f; 4 the probes, the gauge lengths and `Probe`, spec n030; 5 the program, `Line` and `SeekLine`, spec 8s5x; 6 the job, `SetJob`, `SaveJob`, `NewJob`, the live state and the holds, spec hzak; 7 `Catalog` and `Hello.machine_facts`, spec 95sn; 8 `Hello.sender`, `Sender`, `SenderLine`, `SenderAnswer`, `Mount` and the `feed_hold` reason, spec 2vw2 ; 9 `Source::None`, `Hello.run`, `Hello.controllers`, `Hello.programs` and `Open`, spec s9ke part B; 10 `SaveSetup`, `SetupSaved` and `Available.scenarios`, spec 2vw2 part C; 11 `Spindle.s` in thousandths, `Power`, `MachineInfo.kind`, `laser` and `phantom_z`, `Available.laser_machines` and the warnings `z_without_axis` and `tool_change_on_laser`, spec qrdr parts A and B (the number is the next free one at merge, `specs/README.md`); 12 `Hello.sheet`, `DoseDelta`, `Meter` and the warnings `beam_on_still`, `beam_outside_sheet`, `cut_without_air` and `cell_coarser_than_kerf`, spec qrdr parts C and D; 13 the `Catalog` items for placeholders and combinations (`placeholder`, `note`, `base`, `variants`, `default`; `controller` as text or null, `work_area` and `stand_in` may be null), spec mr92 part A; 14 `MachineInfo.table` and the warnings `tool_in_table` and `stock_in_table`, spec mr92 part B; 15 `MachineInfo.switches`, the messages `Switch`, `Firmware`, `Homing`, `Homed` and `Alarm` and the warnings `homing_without_switch` and `switches_not_simulated`, spec anjs part A1; 16 `MachineInfo.switches[].kind` and `contact` and the message `PowerCut`, spec anjs part A2; 17 `Hello.library`, the messages `SetTools`, `NewTools`, `SaveTools` and `Library`, and `Error tools`, spec a9j7 part A; 18 `Hello.machine_tools`, `Available.machine_tools`, `Open.tools`, `SaveTools.use_for_machine`, the messages `UseTools`, `ForgetTools`, `SetSlots` and `MachineTools`, and the warnings `remembered_tools_missing`, `remembered_file_invalid` and `remembered_slot_unknown`, spec a9j7 parts B and C.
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
mod run;
mod sender;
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
pub use run::{ControllerId, ControllerInfo, Pace, PaceKind, Programs, RunInfo, SenderRequest};
pub use sender::{SenderInfo, SenderPeer, SenderVia};
pub use server::{SETUP_EXISTS, ServerMessage};
pub use source::Source;
pub use speed::SpeedFactor;
pub use tool::{
    LibraryInfo, LibraryValues, MachineToolsInfo, MachineToolsName, ToolInfo, ToolShape,
};
pub use warning::{WarningCode, WarningLine};

/// The stream format this build speaks; any change of encoding or field raises it.
pub const FORMAT_VERSION: u32 = 18;
