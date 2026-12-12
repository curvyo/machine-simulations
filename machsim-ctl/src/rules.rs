//! The contact rules of a run: the machine, tool library and material files named by flags, as the rule text for `-P`.

use std::path::Path;

use anyhow::{Result, bail};
use machsim_core::config::{parse_machine, parse_material, parse_tools, probes_of};
use machsim_core::cut::ToolTable;
use machsim_core::probe::ContactModel;
use machsim_core::stock::StockBox;

use crate::args::Run;

/// The rule file text for the files `run` names; `None` without `--machine` or when the machine has no setter and no
/// plate. An unknown name or an invalid file is an error (`<file>:<line>:<column>: <message>` for the latter).
pub fn rules_of(run: &Run) -> Result<Option<String>> {
    let Some(name) = &run.machine else {
        return Ok(None);
    };
    let (file, text) = read(&run.config, "machines", "machine", name)?;
    let config = parse_machine(&file, &text)?;
    let tools = match &run.tools {
        Some(name) => {
            let (file, text) = read(&run.config, "tools", "tool library", name)?;
            parse_tools(&file, &text)?.tools
        }
        None => ToolTable::new(),
    };
    let stock_top = match &run.material {
        Some(name) => {
            let (file, text) = read(&run.config, "materials", "material", name)?;
            parse_material(&file, &text)?.bounds.top_z
        }
        None => StockBox::default_box().top_z,
    };
    let (probes, _warnings) = probes_of(&file, &config, Some(stock_top));
    Ok(ContactModel::new(&config.machine, probes, &tools).map(|model| model.rules().text()))
}

/// The text of `<dir>/<folder>/<name>.toml` and the name errors carry.
fn read(dir: &Path, folder: &str, what: &str, name: &str) -> Result<(String, String)> {
    let path = dir.join(folder).join(format!("{name}.toml"));
    if name.contains(['/', '\\']) || !path.is_file() {
        bail!(
            "{what} `{name}`: there is no {name}.toml in {}",
            dir.join(folder).display()
        );
    }
    let file = path.display().to_string();
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok((file, text)),
        Err(error) => bail!("{file}: cannot read: {error}"),
    }
}
