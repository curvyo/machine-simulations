//! The tools of the machine chosen on the start screen (spec a9j7 part B): the library it remembers, the row "Tools  my-tools
//! saved" in its details, and the drop-down that picks another library for this `Open` only.
//!
//! Pure: no egui, no Bevy resources.

use crate::model::Sim;
use crate::start_machines::{Detail, Tag};
use crate::start_rows::Row;
use machsim_core::catalog::Kind;

/// The machine name `Available.machine_tools` lists for `machine`: a file stem as it is, `db:<entry id>` for an entry or any
/// of its combinations.
#[must_use]
pub fn memory_name(machine: &str) -> String {
    match machine.split_once("--") {
        Some((entry, _)) if machine.starts_with("db:") => entry.to_owned(),
        _ => machine.to_owned(),
    }
}

/// Whether a machine of `row` can remember tools: a mill that can be opened. A laser and a placeholder have none.
#[must_use]
pub fn can_remember(row: &Row) -> bool {
    row.kind != Kind::Laser && !row.placeholder && row.runnable
}

/// The library `machine` (a row's machine, or its combination) remembers, if the server lists one.
#[must_use]
pub fn remembered(row: &Row, machine: Option<&str>, sim: &Sim) -> Option<String> {
    if !can_remember(row) {
        return None;
    }
    let wanted = memory_name(machine.unwrap_or_else(|| row.default_machine()));
    // A name the row holds as an entry with variants is listed under its entry's id.
    sim.info
        .as_ref()?
        .available
        .machine_tools
        .iter()
        .find(|entry| entry.machine == wanted)
        .map(|entry| entry.tools.clone())
}

/// The details row "Tools", the library and the tag `saved` of a machine that remembers one.
#[must_use]
pub fn saved_row(row: &Row, machine: Option<&str>, sim: &Sim) -> Option<Detail> {
    remembered(row, machine, sim).map(|name| Detail {
        label: "Tools".to_owned(),
        value: name,
        tag: Tag::Saved,
        hover: Some("the library saved for this machine".to_owned()),
    })
}

/// The libraries the drop-down offers: every file of `tools/`.
#[must_use]
pub fn choices(sim: &Sim) -> Vec<String> {
    sim.info
        .as_ref()
        .map_or_else(Vec::new, |info| info.available.tools.clone())
}

/// What the drop-down shows when nothing was picked: the library the machine remembers, else the one in use now, else none.
#[must_use]
pub fn shown(row: &Row, machine: Option<&str>, sim: &Sim, pick: Option<&str>) -> String {
    pick.map(str::to_owned)
        .or_else(|| remembered(row, machine, sim))
        .or_else(|| sim.info.as_ref().and_then(|info| info.config.tools.clone()))
        .unwrap_or_else(|| "none (built-in)".to_owned())
}
