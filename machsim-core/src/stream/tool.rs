//! The tool table entries a run announces in `Hello`.

use serde::{Deserialize, Serialize};

use crate::changer::Slot;
use crate::cut::ToolDetails;
use crate::stock::{Tool, ToolKind};
use crate::{Degrees, Mm, ToolNumber};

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
    /// From the spindle's gauge line to the tip (spec n030); 0 for a tool without one.
    #[serde(default)]
    pub gauge_length: Mm,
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
            gauge_length: Mm(0.0),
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
            info.gauge_length = details.gauge_length;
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

/// The values of a tool library the app edits and the server holds as the working copy (spec a9j7): the library's title and its
/// tools, whole, as `SetJob` carries a whole job.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LibraryValues {
    /// The library's own name, the title in the panel (`name` in the file).
    pub name: String,
    /// The tools, in any order; the file is written in the order of the numbers.
    pub tools: Vec<ToolInfo>,
}

impl LibraryValues {
    /// Whether both have the same tools, whatever the order they are listed in: the file is in the order of the file, the app's
    /// values are in the order of the numbers, and neither is a change (spec a9j7 criteria 5, 10 and 19).
    #[must_use]
    pub fn same_tools(&self, other: &LibraryValues) -> bool {
        fn sorted(library: &LibraryValues) -> Vec<&ToolInfo> {
            let mut tools: Vec<&ToolInfo> = library.tools.iter().collect();
            tools.sort_by_key(|tool| tool.number);
            tools
        }
        sorted(self) == sorted(other)
    }

    /// Whether both have the same title and the same tools, whatever the order of the tools.
    #[must_use]
    pub fn same_as(&self, other: &LibraryValues) -> bool {
        self.name == other.name && self.same_tools(other)
    }
}

/// What `Hello` and `Library` say about the tool library in use (spec a9j7); `null` for a run with no library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryInfo {
    /// The file stem it was loaded from or saved as; `null` for a library that was never saved.
    pub name: Option<String>,
    /// The library's own name, the title.
    pub title: String,
    /// The working copy differs from the file, or has none.
    pub dirty: bool,
}

/// What a machine remembers of its tools (spec a9j7 parts B and C), in `Hello` and in `MachineTools`; `null` for a laser.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineToolsInfo {
    /// The memory file's key: `hobby-router`, `db/<entry id>` or `generic-3axis`.
    pub key: String,
    /// The library the machine remembers; `null` when it remembers none.
    pub tools: Option<String>,
    /// The magazine as the machine remembers it: the machine file's slots with the remembered ones laid over; empty for a
    /// manual machine.
    #[serde(default)]
    pub slots: Vec<Slot>,
    /// The magazine in force differs from `slots`.
    #[serde(default)]
    pub slots_dirty: bool,
    /// Where the library in force comes from (a flag, the job, a choice, this memory); `null` for none. A start screen reads it to
    /// tell which library an `Open` of another machine keeps.
    #[serde(default)]
    pub tools_from: Option<crate::config::ToolsFrom>,
}

/// One machine with a valid memory file, as `Available.machine_tools` lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineToolsName {
    /// A machine file's name or `db:<entry id>`.
    pub machine: String,
    /// The library it remembers.
    pub tools: String,
}
