//! The names a run uses and the library a machine's memory file adds to them, as `machsim-server` reads it (spec a9j7 criterion 26).

use std::path::Path;

use machsim_core::catalog::{Catalog, db_id};
use machsim_core::config::{
    ToolsFrom, ToolsNames, memory_key, memory_path, parse_machine, parse_machine_tools,
    parse_tools, resolve_tools,
};
use machsim_core::job::JobValues;

use crate::args::Run;

/// The machine, tool library and material names: the flag, else the job's, else none (then the built-ins apply). A library no
/// flag or job names is the one the machine remembers (spec a9j7 criterion 26: the same function as `machsim-server`).
pub(crate) fn pick_names(
    run: &Run,
    job_values: Option<&JobValues>,
) -> (Option<String>, Option<(String, ToolsFrom)>, Option<String>) {
    let pick = |flag: &Option<String>, of_job: fn(&JobValues) -> &Option<String>| {
        flag.clone()
            .or_else(|| job_values.and_then(|values| of_job(values).clone()))
    };
    let machine = pick(&run.machine, |v| &v.machine);
    let remembered = tools(&run.config, machine.as_deref());
    let tools = resolve_tools(&ToolsNames {
        flag: run.tools.as_deref(),
        job: job_values.and_then(|values| values.tools.as_deref()),
        memory: remembered.as_deref(),
        ..ToolsNames::default()
    });
    (machine, tools, pick(&run.material, |v| &v.material))
}

/// Whether `machine` is a laser: a laser has no memory. A machine that cannot be read counts as a mill here; the run reports it.
fn is_laser(config: &Path, machine: &str) -> bool {
    if let Some(id) = db_id(machine) {
        return Catalog::load()
            .ok()
            .and_then(|catalog| catalog.resolve(id).ok())
            .is_some_and(|mapped| mapped.config.machine.laser().is_some());
    }
    let path = config.join("machines").join(format!("{machine}.toml"));
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| parse_machine(&path.display().to_string(), &text).ok())
        .is_some_and(|parsed| parsed.machine.laser().is_some())
}

/// The library the memory file of `machine` names, when the machine is a mill, the file is valid and the library is there and
/// valid; a laser, a broken file, a missing or broken library is no memory (the server warns about it; `machsim-ctl` writes
/// nothing and runs as if nothing was remembered).
pub fn tools(config: &Path, machine: Option<&str>) -> Option<String> {
    let key = memory_key(machine)?;
    if machine.is_some_and(|machine| is_laser(config, machine)) {
        return None;
    }
    let path = config.join(memory_path(&key));
    let text = std::fs::read_to_string(&path).ok()?;
    let memory = parse_machine_tools(&path.display().to_string(), &text).ok()?;
    let library = config.join("tools").join(format!("{}.toml", memory.tools));
    let text = std::fs::read_to_string(&library).ok()?;
    parse_tools(&library.display().to_string(), &text).ok()?;
    Some(memory.tools)
}
