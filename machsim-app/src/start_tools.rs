//! The tools of the machine chosen on the start screen (spec a9j7 part B): the library it remembers, the row "Tools  my-tools
//! saved" in its details, and the drop-down that picks another library for this `Open` only.
//!
//! Pure: no egui, no Bevy resources.

use crate::model::Sim;
use crate::start_machines::{Detail, Tag};
use crate::start_rows::Row;
use machsim_core::catalog::Kind;
use machsim_core::config::ToolsFrom;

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
    let available = &sim.info.as_ref()?.available;
    // A library that is not in `tools/` is not used by the Open (the server warns); the screen does not offer it either.
    available
        .machine_tools
        .iter()
        .find(|entry| entry.machine == wanted)
        .map(|entry| entry.tools.clone())
        .filter(|name| available.tools.contains(name))
}

/// The library in use that the server keeps whatever machine is opened: one a flag, a scenario or the job names (it outranks
/// any machine's memory, spec a9j7 criterion 26).
fn pinned(sim: &Sim) -> Option<String> {
    let info = sim.info.as_ref()?;
    let from = sim.machine_tools.as_ref()?.tools_from?;
    matches!(from, ToolsFrom::Flag | ToolsFrom::Job)
        .then(|| info.config.tools.clone())
        .flatten()
}

/// The library in use, when `machine` is the machine in use: an `Open` or a `Configure` of the same machine keeps it (a library
/// chosen by hand included), where another machine's memory would replace it (spec s9ke part C).
fn kept_for_same_machine(row: &Row, machine: Option<&str>, sim: &Sim) -> Option<String> {
    let info = sim.info.as_ref()?;
    let same = machine
        .zip(info.config.machine.as_deref())
        // Another combination of one catalog entry is a machine change for the server, which then uses the entry's memory.
        .is_some_and(|(wanted, in_use)| wanted == in_use);
    if can_remember(row) && same {
        info.config.tools.clone()
    } else {
        None
    }
}

/// What picking `name` in the drop-down asks of the `Open`: nothing when it is what the `Open` uses anyway, else that library.
#[must_use]
pub fn pick_for(name: &str, row: &Row, machine: Option<&str>, sim: &Sim) -> Option<String> {
    (shown(row, machine, sim, None) != name).then(|| name.to_owned())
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

/// What the drop-down shows when nothing was picked: the library the server will use for this `Open`. It is the one a flag or the
/// job pinned, else the one the machine remembers, else the one in use now, else none.
#[must_use]
pub fn shown(row: &Row, machine: Option<&str>, sim: &Sim, pick: Option<&str>) -> String {
    pick.map(str::to_owned)
        .or_else(|| pinned(sim).filter(|_| can_remember(row)))
        .or_else(|| kept_for_same_machine(row, machine, sim))
        .or_else(|| remembered(row, machine, sim))
        .or_else(|| sim.info.as_ref().and_then(|info| info.config.tools.clone()))
        .unwrap_or_else(|| "none (built-in)".to_owned())
}
