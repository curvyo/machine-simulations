//! The memory file of a machine: the tool library it uses and the magazine slots the customer changed, where the file lives, and
//! which library a run uses when a flag, a job, a request and the memory all have a say (spec a9j7 parts B and C). Pure: the caller
//! reads and writes the file.

use serde::Deserialize;
use serde::de::IgnoredAny;
use toml::Spanned;

use super::{ConfigError, Source};
use crate::ToolNumber;
use crate::changer::Slot;
use crate::job::{NAME_RULE, valid_name};

/// The folder of the memory files inside the configuration folder.
pub const MACHINE_TOOLS_DIR: &str = "machine-tools";

/// The key of the built-in machine's memory file.
pub const BUILT_IN_KEY: &str = "generic-3axis";

/// The slot numbers and tool numbers a memory file may hold: 1 to 99.
const NUMBER: (u32, u32) = (1, 99);

/// What a machine remembers: its library and the slots that differ from its machine file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineTools {
    /// A name in `tools/`.
    pub tools: String,
    /// The slots the customer changed, in slot order; none when the magazine is as the machine file has it.
    pub slots: Vec<Slot>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(rename = "format_version")]
    _format_version: IgnoredAny,
    tools: Spanned<String>,
    #[serde(default)]
    slot: Vec<Spanned<RawSlot>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSlot {
    slot: Spanned<i64>,
    tool: Spanned<i64>,
}

/// Reads a memory file; `file` is the name the errors carry.
///
/// # Errors
/// The first [`ConfigError`] in file order: a missing `tools`, a library name that breaks the name rule, an unknown key, a wrong
/// type, another `format_version`, a syntax error, a slot or tool outside 1 to 99, a slot twice.
pub fn parse_machine_tools(file: &str, text: &str) -> Result<MachineTools, ConfigError> {
    let source = Source::new(file, text);
    let raw: Raw = source.parse()?;
    if !valid_name(raw.tools.get_ref()) {
        return Err(source.error(
            &raw.tools.span(),
            format!(
                "`tools` is `{}`: a library name is {NAME_RULE}",
                raw.tools.get_ref().escape_debug()
            ),
        ));
    }
    let mut slots: Vec<Slot> = Vec::with_capacity(raw.slot.len());
    for entry in &raw.slot {
        let entry = entry.get_ref();
        let slot = source.whole(&entry.slot, "slot", NUMBER)?;
        let tool = source.whole(&entry.tool, "tool", NUMBER)?;
        if slots.iter().any(|seen| seen.slot == slot) {
            return Err(source.error(
                &entry.slot.span(),
                format!("`slot` {slot} appears twice; a slot is remembered once"),
            ));
        }
        slots.push(Slot {
            slot,
            tool: ToolNumber(tool),
        });
    }
    slots.sort_by_key(|slot| slot.slot);
    Ok(MachineTools {
        tools: raw.tools.get_ref().clone(),
        slots,
    })
}

/// The text of a memory file: `format_version`, `tools`, then one `[[slot]]` per remembered slot in slot order.
#[must_use]
pub fn machine_tools_toml(memory: &MachineTools) -> String {
    let mut slots = memory.slots.clone();
    slots.sort_by_key(|slot| slot.slot);
    // A library name is `[a-z0-9_-]`: nothing to escape.
    let mut blocks = vec![format!(
        "format_version = 1\ntools = \"{}\"\n",
        memory.tools
    )];
    blocks.extend(
        slots
            .iter()
            .map(|slot| format!("[[slot]]\nslot = {}\ntool = {}\n", slot.slot, slot.tool.0)),
    );
    blocks.join("\n")
}

/// Whether `part` is a plain file name: it cannot make a path leave the folder.
fn plain(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 128
        && !part.starts_with('.')
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !part.contains("..")
}

/// The key of the memory file of `machine` (a machine file's stem, `db:<id>` or none for the built-in machine): the file is
/// `machine-tools/<key>.toml`. A catalog entry's combinations share the entry's file. `None` for a name that is no plain file
/// name; a laser has no memory, which the caller knows.
#[must_use]
pub fn memory_key(machine: Option<&str>) -> Option<String> {
    let Some(name) = machine else {
        return Some(BUILT_IN_KEY.to_owned());
    };
    if let Some(id) = crate::catalog::db_id(name) {
        // An entry id has no `--`; a combination is `<entry>--<variant>--<variant>`.
        let entry = id.split_once("--").map_or(id, |(entry, _)| entry);
        return plain(entry).then(|| format!("db/{entry}"));
    }
    plain(name).then(|| name.to_owned())
}

/// The path of the memory file of `key`, relative to the configuration folder.
#[must_use]
pub fn memory_path(key: &str) -> String {
    format!("{MACHINE_TOOLS_DIR}/{key}.toml")
}

/// The machine name a memory key stands for: `db/<id>` is `db:<id>`.
#[must_use]
pub fn machine_of_key(key: &str) -> String {
    key.strip_prefix("db/")
        .map_or_else(|| key.to_owned(), |id| format!("db:{id}"))
}

/// Where a library name comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolsFrom {
    /// `--tools` or a scenario file.
    Flag,
    /// The job's `tools`.
    Job,
    /// What `Configure` or `Open` named.
    Chosen,
    /// What the machine remembers.
    Memory,
    /// The library chosen so far.
    SoFar,
}

/// The names that can say which library a run uses.
#[derive(Clone, Copy, Debug, Default)]
pub struct ToolsNames<'a> {
    /// `--tools` or the scenario file's `tools`.
    pub flag: Option<&'a str>,
    /// The job's `tools`.
    pub job: Option<&'a str>,
    /// What `Configure` or `Open` named in this request.
    pub chosen: Option<&'a str>,
    /// The library the machine remembers, when its file is there, valid and names a library that exists.
    pub memory: Option<&'a str>,
    /// The library chosen so far, which a machine's memory replaces.
    pub so_far: Option<&'a str>,
}

/// The library a run uses and where its name comes from: the flag, then the job, then what `Configure` or `Open` named, then the
/// machine's memory, then the library chosen so far; `None` for the built-in (no library). The one function that `machsim-server`
/// and `machsim-ctl` ask (spec a9j7 criterion 26).
#[must_use]
pub fn resolve_tools(names: &ToolsNames<'_>) -> Option<(String, ToolsFrom)> {
    [
        (names.flag, ToolsFrom::Flag),
        (names.job, ToolsFrom::Job),
        (names.chosen, ToolsFrom::Chosen),
        (names.memory, ToolsFrom::Memory),
        (names.so_far, ToolsFrom::SoFar),
    ]
    .into_iter()
    .find_map(|(name, from)| name.map(|name| (name.to_owned(), from)))
}
