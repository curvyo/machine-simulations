//! The open machine database as a catalog of machines: a pinned snapshot compiled in, read strictly and mapped to the
//! machine model with the origin of every value (spec 95sn, ADR 9vs7).
//!
//! The snapshot is data of `curvyo/machine-database` (CC0), copied by `scripts/sync_machine_database.py`; nothing here
//! reads a file, a clock or the network.

mod entry;
mod facts;
mod map;
mod read;
mod snapshot;
mod values;
mod wire;

pub use entry::{
    CncValues, ConnectionValues, Entry, EntrySource, LaserValues, Sourced, ToolChangeValues,
};
pub use map::{
    ACCELERATION_XY, ACCELERATION_Z, Acceleration, LASER_Z_TRAVEL, MAX_RATE_XY, MAX_RATE_Z,
    MILL_Z_TRAVEL, Mapped, STAND_IN_LINE, STEPS_PER_MM,
};
pub use wire::{
    CatalogEntry, ControllerKind, FactRow, Kind, MachineFacts, Origin, SnapshotInfo, SourceInfo,
};

use crate::config::ConfigError;
use crate::stream::ServerMessage;
use crate::{MachineError, Mm};

/// The prefix of a machine name that names a database entry.
pub const PREFIX: &str = "db:";

/// The id of a machine name `db:<id>`; `None` for any other name (a machine file).
#[must_use]
pub fn db_id(name: &str) -> Option<&str> {
    name.strip_prefix(PREFIX)
}

/// Why a name could not be turned into a machine.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    /// The id is not in the snapshot.
    #[error(
        "db:{id} is not in the machine database snapshot ({commit}, {date}); machsim-ctl machines lists the {count} machines"
    )]
    Unknown {
        /// The id asked for.
        id: String,
        /// The snapshot's commit, 7 characters.
        commit: String,
        /// The snapshot's day.
        date: String,
        /// How many entries the snapshot has.
        count: usize,
    },
    /// A laser runs once laser support exists.
    #[error("db:{id} is a laser; laser machines run once laser support is built (issue #71)")]
    Laser {
        /// The entry's id.
        id: String,
    },
    /// The entry could not be read or mapped; the pinned snapshot never does this.
    #[error("{0}")]
    Invalid(String),
}

impl From<ConfigError> for ResolveError {
    fn from(error: ConfigError) -> Self {
        ResolveError::Invalid(error.to_string())
    }
}

impl From<MachineError> for ResolveError {
    fn from(error: MachineError) -> Self {
        ResolveError::Invalid(error.to_string())
    }
}

/// The snapshot: its identity and every entry, sorted by id.
#[derive(Clone, Debug, PartialEq)]
pub struct Catalog {
    entries: Vec<Entry>,
}

impl Catalog {
    /// Reads every entry of the compiled-in snapshot.
    ///
    /// # Errors
    /// The first [`ConfigError`] of an entry; the sync script and the golden test keep the snapshot free of them.
    pub fn load() -> Result<Catalog, ConfigError> {
        let entries = snapshot::ENTRIES
            .iter()
            .map(|(id, text)| read::read(id, text))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Catalog { entries })
    }

    /// Reads the text of `<stem>.toml` as an entry of schema 1 (a fixture, or a snapshot file).
    ///
    /// # Errors
    /// The first problem as `<stem>.toml:<line>:<column>: <message>`.
    pub fn read_entry(stem: &str, text: &str) -> Result<Entry, ConfigError> {
        read::read(stem, text)
    }

    /// The database's commit and its day.
    #[must_use]
    pub fn snapshot(&self) -> SnapshotInfo {
        SnapshotInfo {
            commit: snapshot::COMMIT.to_owned(),
            date: snapshot::DATE.to_owned(),
        }
    }

    /// The entries sorted by id.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The entry with this id (without `db:`).
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// The machine a name `db:<id>` stands for.
    ///
    /// # Errors
    /// [`ResolveError::Unknown`] for an id not in the snapshot, [`ResolveError::Laser`] for a laser.
    pub fn resolve(&self, id: &str) -> Result<Mapped, ResolveError> {
        let entry = self.get(id).ok_or_else(|| ResolveError::Unknown {
            id: id.to_owned(),
            commit: snapshot::COMMIT.chars().take(7).collect(),
            date: snapshot::DATE.to_owned(),
            count: self.entries.len(),
        })?;
        let mapped = Mapped::of(entry)?;
        if mapped.kind == Kind::Laser {
            return Err(ResolveError::Laser { id: id.to_owned() });
        }
        Ok(mapped)
    }

    /// The lines of `machsim-ctl machines`: one per entry sorted by id, then one for the snapshot.
    #[must_use]
    pub fn listing(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .entries
            .iter()
            .map(|entry| {
                let controller = match entry.controller.value {
                    ControllerKind::Grblhal => "grblhal".to_owned(),
                    ControllerKind::Grbl => "grbl (on grblhal)".to_owned(),
                };
                let [width, depth] = entry.work_area.value;
                let later = if entry.kind.value == Kind::Laser {
                    " needs issue #71"
                } else {
                    ""
                };
                format!(
                    "{PREFIX}{} {} {controller} {width} x {depth} mm{later}",
                    entry.id,
                    entry.kind.value.name()
                )
            })
            .collect();
        let count = |kind: Kind| self.entries.iter().filter(|e| e.kind.value == kind).count();
        let snapshot = self.snapshot();
        lines.push(format!(
            "snapshot {} {}: {} machines, {} cnc, {} laser",
            snapshot.commit.chars().take(7).collect::<String>(),
            snapshot.date,
            self.entries.len(),
            count(Kind::Cnc),
            count(Kind::Laser)
        ));
        lines
    }

    /// The `Catalog` message: every entry with its facts.
    ///
    /// # Errors
    /// [`ResolveError::Invalid`] when an entry cannot be mapped (never for the pinned snapshot).
    pub fn message(&self) -> Result<ServerMessage, ResolveError> {
        let entries = self
            .entries
            .iter()
            .map(Catalog::summary)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ServerMessage::Catalog {
            snapshot: self.snapshot(),
            entries,
        })
    }

    fn summary(entry: &Entry) -> Result<CatalogEntry, ResolveError> {
        let mapped = Mapped::of(entry)?;
        let laser = ResolveError::Laser {
            id: entry.id.clone(),
        };
        let [width, depth] = entry.work_area.value;
        Ok(CatalogEntry {
            id: format!("{PREFIX}{}", entry.id),
            name: entry.name.clone(),
            vendor: entry.vendor.clone(),
            kind: entry.kind.value,
            controller: entry.controller.value,
            stand_in: ControllerKind::Grblhal,
            work_area: [Mm(width), Mm(depth)],
            sources: entry
                .sources
                .iter()
                .map(|source| SourceInfo {
                    id: source.id.clone(),
                    title: source.title.clone(),
                    url: source.url.clone(),
                })
                .collect(),
            runnable: entry.kind.value == Kind::Cnc,
            why_not: (entry.kind.value == Kind::Laser).then(|| laser.to_string()),
            facts: mapped.facts,
        })
    }
}
