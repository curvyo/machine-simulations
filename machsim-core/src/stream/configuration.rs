//! Configuration facts a run announces in `Hello`.

use serde::{Deserialize, Serialize};

use crate::Ns;
use crate::changer::{Changer, ChangerKind, Rack, Slot};

/// The configuration files a run uses, by name (file stem); `None` is the built-in one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigNames {
    /// The machine file.
    pub machine: Option<String>,
    /// The tool library.
    pub tools: Option<String>,
    /// The material.
    pub material: Option<String>,
    /// The job file (spec hzak); `None` without one.
    #[serde(default)]
    pub job: Option<String>,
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
    /// In `jobs/` (spec hzak).
    #[serde(default)]
    pub jobs: Vec<String>,
    /// In `scenarios/` (spec 2vw2, part C): the setups saved from the app.
    #[serde(default)]
    pub scenarios: Vec<String>,
    /// The kind of each file in `machines/` that is not a mill, by name; a file not listed is a mill (spec qrdr).
    #[serde(default)]
    pub laser_machines: Vec<String>,
    /// The machines that remember a library (spec a9j7 part B), sorted by machine; a memory file with an error is left out.
    #[serde(default)]
    pub machine_tools: Vec<super::MachineToolsName>,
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
