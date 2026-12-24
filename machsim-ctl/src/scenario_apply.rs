//! The scenario file of `machsim-ctl run` laid over the flags, and `--print-scenario` (spec 2vw2, part C).
//!
//! The overlay and the text are `machsim_core::config`; the job and the settings stay in `plan.rs` (spec kthx).

use std::path::PathBuf;

use anyhow::{Result, bail};
use machsim_core::config::{
    EffectiveSource, FlagPorts, Flags, Overlaid, ToolsFrom, is_bare_name, overlay, parse_scenario,
    scenario_toml, speed_in_force,
};
use machsim_core::fault::{Fault, faults_toml};

use crate::args::{Controller, Run};

/// The flags of `run` as the overlay takes them.
fn flags_of(run: &Run, file_has_source: bool) -> Flags {
    let given = &run.given;
    let wants_sender = given.tcp.is_some() || run.pty || (run.gcode.is_none() && !file_has_source);
    Flags {
        config: given.config.clone(),
        machine: run.machine.clone(),
        tools: run.tools.clone(),
        material: run.material.clone(),
        job: None,
        controller: given.controller.map(Into::into),
        speed: given.speed,
        setup: run.setup.clone(),
        program: run.gcode.as_ref().map(|path| path.display().to_string()),
        recording: None,
        sender: wants_sender.then(|| FlagPorts {
            tcp: given.tcp.clone(),
            pty: run.pty,
        }),
        open_to_network: run.open_to_network,
        default_speed: 0.0,
    }
}

/// The flags laid over the scenario file (if any).
fn lay(run: &Run) -> Result<(Overlaid, Vec<Fault>)> {
    let file = match &run.scenario {
        Some(path) => {
            let name = path.display().to_string();
            let text = std::fs::read_to_string(path)
                .map_err(|error| anyhow::anyhow!("{name}: cannot read the scenario: {error}"))?;
            Some((path.clone(), parse_scenario(&name, &text)?))
        }
        None => None,
    };
    let source = file.as_ref().is_some_and(|(_, s)| s.source.is_some());
    let cwd = std::env::current_dir()?;
    let mut laid = overlay(
        file.as_ref().map(|(path, s)| (path.as_path(), s)),
        &flags_of(run, source),
        &cwd,
    )
    .map_err(anyhow::Error::msg)?;
    // The job lives in the file only (there is no `--job`); its name is printed with the rest.
    let faults = file
        .as_ref()
        .map_or_else(Vec::new, |(_, s)| s.faults.clone());
    if laid.setup.job.is_none() {
        laid.setup.job = file.and_then(|(_, s)| s.job.map(|(name, _)| name));
    }
    Ok((laid, faults))
}

/// `run` with the scenario's machine, tools, material, controller, speed, program and sender ports where no flag says
/// otherwise.
///
/// # Errors
/// The file cannot be read or has an error, it names a recording, or a sender address breaks the loopback rule.
pub fn apply(run: &Run) -> Result<Run> {
    if run.scenario.is_none() {
        return Ok(run.clone());
    }
    let (laid, _) = lay(run)?;
    let setup = &laid.setup;
    let mut out = run.clone();
    out.config = PathBuf::from(&setup.config);
    out.machine.clone_from(&setup.machine);
    out.tools.clone_from(&setup.tools);
    out.material.clone_from(&setup.material);
    out.controller = Controller::from(setup.controller);
    if laid.explicit_speed {
        out.speed = setup.speed;
        out.given.speed = Some(setup.speed);
    }
    match &setup.source {
        Some(EffectiveSource::Recording(_)) => {
            bail!("machsim-ctl runs a firmware; a recording is for machsim-server")
        }
        Some(EffectiveSource::Program(text)) if run.gcode.is_none() => {
            out.gcode = Some(if is_bare_name(text) {
                out.config.join("programs").join(text)
            } else {
                PathBuf::from(text)
            });
        }
        Some(EffectiveSource::Sender(sender)) if run.gcode.is_none() => {
            out.pty = sender.pty;
            out.open_to_network = sender.open_to_network;
            out.tcp = sender
                .tcp
                .as_deref()
                .map(|text| machsim_firmware_io::checked_address(text, sender.open_to_network))
                .transpose()
                .map_err(|error| {
                    let file = run.scenario.as_ref().map(|p| p.display().to_string());
                    anyhow::anyhow!("{}: tcp {error}", file.unwrap_or_default())
                })?;
        }
        _ => {}
    }
    if run.gcode.is_some()
        && let Some(text) = &run.given.tcp
    {
        // A program replaces the file's sender, so the file's `open_to_network` does not count.
        machsim_firmware_io::checked_address(text, run.open_to_network)
            .map_err(|error| anyhow::anyhow!("--tcp {error}"))?;
    }
    Ok(out)
}

/// The text of `--print-scenario` for `run`: the same function as the server's.
///
/// # Errors
/// As [`apply`] for the file.
pub fn printed(run: &Run) -> Result<String> {
    // The same checks as a run, so that a setup that would not start is not printed either.
    apply(run)?;
    let (laid, faults) = lay(run)?;
    let mut setup = laid.setup;
    setup.speed = speed_in_force(setup.controller, setup.speed);
    // The library the machine remembers is what the run uses, so the printed file gives the same run (spec a9j7 criterion 26).
    if setup.tools.is_none() {
        let mut named = run.clone();
        named.machine.clone_from(&setup.machine);
        named.config = PathBuf::from(&setup.config);
        // A library the job names stays the job's: only the memory's is written, as the server does.
        if let Some((name, ToolsFrom::Memory)) = crate::plan::tools_in_force(&named)? {
            setup.tools = Some(name);
        }
    }
    // The fault script is the file's only: no flag has one.
    Ok(scenario_toml(&setup) + &faults_toml(&faults))
}
