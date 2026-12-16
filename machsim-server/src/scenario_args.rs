//! The flags laid over the scenario file (spec 2vw2, part C): what conflicts, what the file adds, what is printed.

use std::path::Path;

use machsim_core::config::{FlagPorts, Flags, Overlaid, overlay, scenario_toml};

use crate::args::{Args, Given, Input, USAGE};
use crate::scenario::read;

/// The effective setup and the file it came from.
pub(crate) struct Laid {
    /// Flags over file over defaults.
    pub(crate) overlaid: Overlaid,
    /// The scenario path as given, for the messages about its values.
    pub(crate) file: Option<String>,
}

/// Reads `scenario` and lays the flags of `given` over it.
///
/// # Errors
/// Flags that exclude each other (each named), a scenario file that cannot be read or has an error, or
/// `--open-to-network` without a sender.
pub(crate) fn lay(given: &Given, scenario: Option<&Path>) -> Result<Laid, String> {
    check_flags(given)?;
    let file = scenario.map(read).transpose()?;
    let file_source = file.as_ref().is_some_and(|(_, s)| s.source.is_some());
    let live_alone = given.live && given.gcode.is_none() && given.events.is_none() && !file_source;
    let wants_sender = given.sender || given.tcp.is_some() || given.pty || live_alone;
    let flags = Flags {
        config: given.config.clone(),
        machine: given.names.machine.clone(),
        tools: given.names.tools.clone(),
        material: given.names.material.clone(),
        job: given.names.job.clone(),
        controller: given.controller.map(Into::into),
        speed: given.speed,
        setup: given.setup.clone(),
        program: given.gcode.clone(),
        recording: given.events.clone(),
        sender: wants_sender.then(|| FlagPorts {
            tcp: given.tcp.clone(),
            pty: given.pty,
        }),
        open_to_network: given.open_to_network,
        default_speed: 1.0,
    };
    let cwd = std::env::current_dir().map_err(|error| format!("the current folder: {error}"))?;
    let overlaid = overlay(
        file.as_ref().map(|(path, s)| (path.as_path(), s)),
        &flags,
        &cwd,
    )?;
    Ok(Laid {
        overlaid,
        file: scenario.map(|path| path.display().to_string()),
    })
}

/// The flag combinations that cannot go together, whatever the file says.
fn check_flags(given: &Given) -> Result<(), String> {
    let named = [
        ("--sender", given.sender),
        ("--tcp", given.tcp.is_some()),
        ("--pty", given.pty),
    ];
    for (flag, on) in named {
        if on && given.gcode.is_some() {
            return Err(format!(
                "{flag} cannot be used with --gcode: the sender source has no program of its own"
            ));
        }
        if on && given.events.is_some() {
            return Err(format!(
                "{flag} cannot be used with --events: a recorded run has no sender"
            ));
        }
    }
    if given.open_to_network && given.gcode.is_some() {
        return Err(
            "--open-to-network cannot be used with --gcode: the sender source has no program of its own"
                .to_owned(),
        );
    }
    if given.open_to_network && given.events.is_some() {
        return Err(
            "--open-to-network cannot be used with --events: a recorded run has no sender"
                .to_owned(),
        );
    }
    if given.events.is_some() && (given.live || given.gcode.is_some()) {
        return Err(format!("--events and --live exclude each other; {USAGE}"));
    }
    if given.gcode.is_some() && !given.live {
        return Err(format!("--gcode needs --live; {USAGE}"));
    }
    Ok(())
}

/// The text of `--print-scenario`: the effective setup with the speed the controller really runs at.
pub(crate) fn printed(laid: &Laid, args: &Args) -> String {
    let mut setup = laid.overlaid.setup.clone();
    if let Input::Live { speed, .. } | Input::Sender { speed, .. } = &args.input {
        setup.speed = *speed;
    }
    scenario_toml(&setup)
}
