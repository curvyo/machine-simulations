//! The catalog's values as the state stream carries them: entry summaries, fact rows and the snapshot's identity.

use serde::{Deserialize, Serialize};

use crate::Mm;

/// What kind of machine an entry is (the database's `machine.kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A mill (`cnc`).
    Cnc,
    /// A laser cutter.
    Laser,
}

impl Kind {
    /// The database's word.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Kind::Cnc => "cnc",
            Kind::Laser => "laser",
        }
    }
}

/// The controller family an entry names (the database's `machine.controller`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControllerKind {
    /// GRBL 1.1 line protocol; simulated by the grblHAL simulator as the GRBL-family stand-in.
    Grbl,
    /// grblHAL.
    Grblhal,
}

impl ControllerKind {
    /// The database's word.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            ControllerKind::Grbl => "grbl",
            ControllerKind::Grblhal => "grblhal",
        }
    }
}

/// Where a value of a machine comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Stated by the vendor's document.
    Vendor,
    /// The database maintainer's own measurement (the source `own`).
    Own,
    /// Ours: a named constant, because the database does not know the value.
    Assumed,
    /// The entry leaves it out and the simulation needs no value.
    Unstated,
}

/// One value of a machine with its origin: a row of the facts panel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FactRow {
    /// What the value is (`travel_x`, `max_rate_x`, ...).
    pub key: String,
    /// The value as text with its unit.
    pub value: String,
    /// Where it comes from.
    pub origin: Origin,
    /// `vendor` and `own`: the entry's source id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// `vendor` and `own`: the source's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `vendor`: the source's URL; `own` has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// `vendor` and `own`: where in the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// `assumed`: the constant's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constant: Option<String>,
}

/// What `Hello` says about a machine from the database.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MachineFacts {
    /// `db:<id>`.
    pub id: String,
    /// The line that tells a GRBL machine runs on the grblHAL simulator; `null` when the controller is the simulated one.
    pub stand_in_line: Option<String>,
    /// One row per value of the mapping, in its order.
    pub facts: Vec<FactRow>,
}

/// A source of an entry, as the picker lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceInfo {
    /// The id the entry's values name.
    pub id: String,
    /// The document's title.
    pub title: String,
    /// Its URL; `null` for the maintainer's own measurements.
    pub url: Option<String>,
}

/// One machine of the catalog.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CatalogEntry {
    /// `db:<id>`.
    pub id: String,
    /// The machine's name.
    pub name: String,
    /// The maker.
    pub vendor: String,
    /// Mill or laser.
    pub kind: Kind,
    /// The controller the database names.
    pub controller: ControllerKind,
    /// The controller that simulates it (`grblhal` for every entry).
    pub stand_in: ControllerKind,
    /// X and Y of the work area in mm.
    pub work_area: [Mm; 2],
    /// Where the values come from.
    pub sources: Vec<SourceInfo>,
    /// Whether the machine can run now.
    pub runnable: bool,
    /// Why not, as text; `null` when it runs.
    pub why_not: Option<String>,
    /// The rows `Hello.machine_facts` carries for this machine.
    pub facts: Vec<FactRow>,
}

/// The pinned copy of the database.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotInfo {
    /// The database's commit (40 hex characters).
    pub commit: String,
    /// The day of that commit (`2026-12-14`).
    pub date: String,
}
