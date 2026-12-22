//! The open machine database as a catalog of machines: a pinned snapshot compiled in, read strictly and mapped to the
//! machine model with the origin of every value (spec 95sn, ADR 9vs7; placeholders, variants and any controller name
//! since spec mr92 part A).
//!
//! The snapshot is data of `curvyo/machine-database` (CC0), copied by `scripts/sync_machine_database.py`; nothing here
//! reads a file, a clock or the network.

mod entry;
mod facts;
mod map;
mod names;
mod read;
mod snapshot;
mod values;
mod wire;

pub use entry::{
    CncValues, ConnectionValues, ControllerName, Entry, EntrySource, LaserValues, Nanometres,
    Sourced, SpindleRpm, ToolChangeValues,
};
pub use map::{
    ACCELERATION_XY, ACCELERATION_Z, Acceleration, HOME_LINES, HOMING_OFF_LINE, LASER_AIR_ASSIST,
    LASER_HOME_LINES, LASER_POWER_W, LASER_S_MAX, LASER_Z_TRAVEL, MAX_RATE_XY, MAX_RATE_Z,
    MILL_Z_TRAVEL, Mapped, STAND_IN_LINE, STEPS_PER_MM, homing_off_line, stand_in_line_for,
    switch_positions_text,
};
pub use wire::{
    CatalogEntry, ControllerKind, FactRow, Kind, MachineFacts, Origin, SnapshotInfo, SourceInfo,
    VariantChoice,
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
        /// How many machines and placeholders the snapshot lists.
        count: usize,
    },
    /// The entry is a placeholder: known to exist, never driven.
    #[error("db:{id} is known but not yet described in the machine database: {note}")]
    Placeholder {
        /// The entry's id.
        id: String,
        /// Its note.
        note: String,
    },
    /// The name chooses a variant the axis does not have.
    #[error("db:{name}: {entry} has no variant `{variant}` on axis `{axis}` ({ids})")]
    NoSuchVariant {
        /// The name asked for.
        name: String,
        /// The entry.
        entry: String,
        /// The variant id asked for.
        variant: String,
        /// The axis it was asked on.
        axis: String,
        /// The axis's variant ids, comma separated.
        ids: String,
    },
    /// The name has more or fewer variant ids than the entry has axes.
    #[error("db:{name}: {entry} has {count} variant axes{axes}")]
    VariantCount {
        /// The name asked for.
        name: String,
        /// The entry.
        entry: String,
        /// The number of axes.
        count: usize,
        /// ` (<axis>, <axis>); name one variant of each`, or `; it takes no variant id` without axes.
        axes: String,
    },
    /// The combination states no work area.
    #[error("db:{name}: the work area of this combination is not known{why}")]
    NoWorkArea {
        /// The combination's name.
        name: String,
        /// ` (the variants <a> and <b> state different ones)`, or empty.
        why: String,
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

/// The snapshot: its identity and every machine and placeholder, sorted by name.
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
        let mut entries = Vec::new();
        for (id, text) in snapshot::ENTRIES {
            entries.extend(read::read(id, text)?);
        }
        entries.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Catalog { entries })
    }

    /// Reads the text of `<stem>.toml` as an entry of schema 1 and returns its default combination (the entry itself
    /// when it has no variants; a fixture, or a snapshot file).
    ///
    /// # Errors
    /// The first problem as `<stem>.toml:<line>:<column>: <message>`.
    pub fn read_entry(stem: &str, text: &str) -> Result<Entry, ConfigError> {
        let all = read::read(stem, text)?;
        // invariant: the reader returns at least one machine, and an entry with variants marks one default.
        Ok(all
            .iter()
            .find(|entry| entry.default)
            .unwrap_or(&all[0])
            .clone())
    }

    /// Reads the text of `<stem>.toml` as the machines it stands for: one for an entry without variants or a
    /// placeholder, otherwise its combinations in the order of the database's `machines.py`.
    ///
    /// # Errors
    /// The first problem as `<stem>.toml:<line>:<column>: <message>`.
    pub fn read_machines(stem: &str, text: &str) -> Result<Vec<Entry>, ConfigError> {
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

    /// Every machine (an entry without variants or one combination) and placeholder, sorted by name.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The machine or placeholder with exactly this name (without `db:`).
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// The machine a name `db:<name>` stands for; `db:<entry>` of an entry with variants is its default combination.
    ///
    /// # Errors
    /// A [`ResolveError`] naming what is wrong with the name or why the machine cannot run.
    pub fn resolve(&self, name: &str) -> Result<Mapped, ResolveError> {
        Mapped::of(self.lookup(name)?)
    }

    /// The machine or placeholder `name` (without `db:`) stands for.
    ///
    /// # Errors
    /// [`ResolveError::Unknown`], [`ResolveError::VariantCount`] or [`ResolveError::NoSuchVariant`].
    pub fn lookup(&self, name: &str) -> Result<&Entry, ResolveError> {
        names::lookup(&self.entries, name).map_err(|error| match error {
            names::Failure::Unknown => ResolveError::Unknown {
                id: name.to_owned(),
                commit: snapshot::COMMIT.chars().take(7).collect(),
                date: snapshot::DATE.to_owned(),
                count: self.entries.len(),
            },
            names::Failure::Error(error) => error,
        })
    }

    /// The lines of `machsim-ctl machines`: one per machine and placeholder sorted by name, then one for the snapshot.
    #[must_use]
    pub fn listing(&self) -> Vec<String> {
        let mut lines: Vec<String> = self.entries.iter().map(Catalog::line).collect();
        let entries = self.entries.iter().filter(|e| e.default).count();
        let placeholders = self.entries.iter().filter(|e| e.is_placeholder()).count();
        let machines = self.entries.len() - placeholders;
        let runnable = self
            .entries
            .iter()
            .filter(|e| !e.is_placeholder() && e.work_area.is_some())
            .count();
        let snapshot = self.snapshot();
        lines.push(format!(
            "snapshot {} {}: {entries} entries ({} described, {placeholders} placeholders), {machines} machines ({runnable} runnable)",
            snapshot.commit.chars().take(7).collect::<String>(),
            snapshot.date,
            entries - placeholders,
        ));
        lines
    }

    fn line(entry: &Entry) -> String {
        let name = format!("{PREFIX}{}", entry.id);
        let kind = entry.kind.value.name();
        let Some(controller) = entry
            .controller
            .as_ref()
            .map(|c| &c.value)
            .filter(|_| !entry.is_placeholder())
        else {
            return format!("{name} {kind} - known, not yet described");
        };
        let on = if controller.is_grblhal() {
            ""
        } else {
            " (on grblhal)"
        };
        match &entry.work_area {
            Some(area) => {
                let [Mm(width), Mm(depth)] = area.value;
                format!(
                    "{name} {kind} {}{on} {width} x {depth} mm",
                    controller.as_str()
                )
            }
            None => format!(
                "{name} {kind} {}{on} work area not known",
                controller.as_str()
            ),
        }
    }

    /// The `Catalog` message: every machine and placeholder with its facts.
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
        let (facts, refusal) = match Mapped::of(entry) {
            Ok(mapped) => (mapped.facts, None),
            Err(error @ (ResolveError::Placeholder { .. } | ResolveError::NoWorkArea { .. })) => {
                (Mapped::stated_facts(entry), Some(error))
            }
            Err(error) => return Err(error),
        };
        let placeholder = entry.is_placeholder();
        let why_not = match (&refusal, &entry.note) {
            (_, Some(note)) => Some(format!("Known, not yet described: {note}")),
            (Some(error), None) => Some(error.to_string()),
            (None, None) => None,
        };
        Ok(CatalogEntry {
            id: format!("{PREFIX}{}", entry.id),
            name: entry.name.clone(),
            vendor: entry.vendor.clone(),
            kind: entry.kind.value,
            controller: entry.controller.as_ref().map(|c| c.value.clone()),
            stand_in: (!placeholder).then_some(ControllerKind::Grblhal),
            work_area: entry.work_area.as_ref().map(|area| area.value),
            sources: entry
                .sources
                .iter()
                .map(|source| SourceInfo {
                    id: source.id.clone(),
                    title: source.title.clone(),
                    url: source.url.clone(),
                })
                .collect(),
            runnable: why_not.is_none(),
            why_not,
            facts,
            placeholder,
            note: entry.note.clone(),
            base: entry.base.as_ref().map(|base| format!("{PREFIX}{base}")),
            variants: entry.variants.clone(),
            default: entry.default,
        })
    }
}
