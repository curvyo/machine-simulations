//! What a recent setup of the start screen lacks on this server, and the two lines its row shows.
//!
//! Pure, like [`crate::start_open`], whose `shortened` it uses; the names are the list rows' (a combination of an entry
//! with variants belongs to its row).

use machsim_core::recent::RecentSetup;

use crate::model::Sim;
use crate::start_open::shortened;

/// What a recent setup lacks on this server, as the tooltip of its disabled row; `None` when it can be opened.
#[must_use]
pub fn recent_missing(setup: &RecentSetup, sim: &Sim) -> Option<String> {
    let rows = crate::start_machines::rows(sim);
    match rows.iter().find(|row| row.holds(&setup.machine)) {
        None => {
            return Some(format!(
                "the machine {} is not in the server's lists",
                setup.machine
            ));
        }
        Some(row) => {
            let (runnable, why_not) = row.runnable_as(&setup.machine);
            if !runnable {
                return Some(why_not.unwrap_or_else(|| "this machine cannot run".to_owned()));
            }
        }
    }
    if let Some(id) = setup.controller
        && let Some(info) = sim.start.controllers.iter().find(|info| info.name == id)
        && !info.available
    {
        return Some(
            info.reason
                .clone()
                .unwrap_or_else(|| format!("{} is not built", id.label())),
        );
    }
    let programs = &sim.start.programs;
    let listed =
        |file: &str, list: &[String]| file.contains('/') || list.iter().any(|name| name == file);
    if let Some(file) = &setup.program
        && !listed(file, &programs.gcode)
    {
        return Some(format!("{file} is not in programs/"));
    }
    if let Some(file) = &setup.recording
        && !listed(file, &programs.recordings)
    {
        return Some(format!("{file} is not in programs/"));
    }
    None
}

/// The two lines of a recent setup: the machine, then `controller · file · date`.
#[must_use]
pub fn recent_lines(setup: &RecentSetup, sim: &Sim) -> (String, String) {
    let name = crate::start_machines::rows(sim)
        .into_iter()
        .find(|row| row.holds(&setup.machine))
        .map_or_else(|| setup.machine.clone(), |row| row.name);
    let mut parts = vec![match setup.controller {
        Some(id) => id.label().to_owned(),
        None => "Recording".to_owned(),
    }];
    match (&setup.sender, &setup.program, &setup.recording) {
        (Some(_), _, _) => parts.push("sender".to_owned()),
        (None, Some(file), _) | (None, None, Some(file)) => parts.push(shortened(file)),
        _ => {}
    }
    parts.push(crate::clock::stamp(setup.at));
    (name, parts.join(" \u{b7} "))
}
