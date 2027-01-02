//! The flags laid over the scenario file (spec 2vw2, part C): what conflicts, what the file adds, what is printed.

use std::path::Path;

use std::path::PathBuf;

use machsim_core::config::{
    EffectiveSender, EffectiveSource, FlagPorts, Flags, Overlaid, is_bare_name, overlay,
    scenario_toml,
};
use machsim_core::stream::SenderRequest;

use crate::args::{
    Args, Controller, Extras, Given, Input, SenderPorts, USAGE, sender_input, tcp_address,
};
use crate::scenario::read;

/// The effective setup and the file it came from.
pub(crate) struct Laid {
    /// Flags over file over defaults.
    pub(crate) overlaid: Overlaid,
    /// The scenario path as given, for the messages about its values.
    pub(crate) file: Option<String>,
    /// The scenario's `settings` with the position of each string, for the messages about a setting.
    pub(crate) settings: Vec<(String, machsim_core::config::At)>,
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
        settings: file
            .as_ref()
            .map_or_else(Vec::new, |(_, scenario)| scenario.settings.clone()),
    })
}

/// Spec zr2q criteria 6 and 8: a run of grblHAL whose `$341` needs more than its machine file has is refused when the setup
/// loads, naming the setting that chose the mode (`<scenario>:<line>:<column>`, or `--setup <line>`) and the machine.
///
/// # Errors
/// `<where>: <what is missing>`.
pub(crate) fn check_tool_change(
    laid: &Laid,
    given_setup: &[String],
    request: &crate::setup::Request,
) -> Result<(), String> {
    use machsim_core::tool_change::{macro_setup, mode_of, setup_line};
    let live = request
        .run
        .as_ref()
        .is_some_and(|run| matches!(run.source, machsim_core::stream::Source::Live));
    if !live || laid.overlaid.setup.controller != machsim_core::stream::ControllerId::Grblhal {
        return Ok(());
    }
    // A setup that does not load is reported where it is started.
    let Ok(setup) = crate::setup::Setup::load(request) else {
        return Ok(());
    };
    let mut lines: Vec<&str> = setup
        .db
        .as_ref()
        .map_or_else(Vec::new, |db| db.lines.iter().map(String::as_str).collect());
    lines.extend(request.setup.iter().map(String::as_str));
    let found = mode_of(lines.iter().copied()).map(|(mode, _)| mode);
    let mode = found.unwrap_or(0);
    let refusal = match macro_setup(setup.file_config.as_ref(), found) {
        Err(refusal) => refusal,
        Ok(Some(_)) => return Ok(()),
        Ok(None) => match setup_line(setup.file_config.as_ref(), mode) {
            Err(refusal) => refusal,
            Ok(_) => return Ok(()),
        },
    };
    let origin = if let Some((_, index)) = mode_of(given_setup.iter().map(String::as_str)) {
        format!("--setup {}", given_setup[index])
    } else if let (Some(file), Some((_, index))) = (
        &laid.file,
        mode_of(laid.settings.iter().map(|(line, _)| line.as_str())),
    ) {
        let (row, column) = laid.settings[index].1;
        format!("{file}:{row}:{column}")
    } else {
        "the setup".to_owned()
    };
    let machine = request
        .names
        .machine
        .as_deref()
        .map_or_else(String::new, |name| format!(" (machine `{name}`)"));
    Err(format!("{origin}: {refusal}{machine}"))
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
    setup.speed = args.request.speed;
    // The library the machine remembers is what the setup uses, so the printed file gives the same `Hello` (spec a9j7
    // criterion 26).
    if let Ok(loaded) = crate::setup::Setup::load(&args.request)
        && loaded.from_memory
    {
        setup.tools = loaded.hello.config.tools;
    }
    scenario_toml(&setup)
}

/// The input of the effective source with what `Hello.run` says of it.
pub(crate) struct Sourced {
    pub(crate) input: Input,
    pub(crate) events_text: Option<String>,
    pub(crate) gcode_text: Option<String>,
    pub(crate) sender: Option<SenderRequest>,
}

/// The input of the effective source, and what `Hello.run` says of it: the program or recording as the effective setup
/// has it: an absolute path, or a bare name of the file that stays a name in `programs/`.
pub(crate) fn source_of(
    laid: &Laid,
    dir: &std::path::Path,
    controller: Controller,
    firmware: Option<PathBuf>,
    speed: f64,
) -> Result<Sourced, String> {
    // A flag's text is already absolute here (the overlay made it so); a bare name is a name in `programs/`.
    let path_of = |text: &str| {
        if is_bare_name(text) {
            dir.join("programs").join(text)
        } else {
            PathBuf::from(text)
        }
    };
    let none = |input| Sourced {
        input,
        events_text: None,
        gcode_text: None,
        sender: None,
    };
    Ok(match &laid.overlaid.setup.source {
        None => none(Input::Idle),
        Some(EffectiveSource::Recording(text)) => Sourced {
            events_text: Some(text.clone()),
            ..none(Input::Events(path_of(text)))
        },
        Some(EffectiveSource::Program(text)) => Sourced {
            gcode_text: Some(text.clone()),
            ..none(Input::Live {
                controller,
                gcode: path_of(text),
                firmware,
                speed,
            })
        },
        Some(EffectiveSource::Sender(sender)) => {
            let ports = ports_of(laid, sender)?;
            Sourced {
                sender: Some(SenderRequest {
                    tcp: sender.tcp.clone(),
                    pty: sender.pty,
                    open_to_network: sender.open_to_network,
                }),
                ..none(sender_input(controller, firmware, speed, ports)?)
            }
        }
    })
}

/// The sender ports of an effective sender; an address that comes from the file is refused with the file's place.
fn ports_of(laid: &Laid, sender: &EffectiveSender) -> Result<SenderPorts, String> {
    let tcp = tcp_address(sender.tcp.as_deref(), sender.pty, sender.open_to_network);
    let tcp = match (tcp, laid.overlaid.tcp_at, &laid.file) {
        (Err(error), Some((line, column)), Some(file)) => {
            return Err(match error {
                machsim_firmware_io::Error::NotLoopback(address) => format!(
                    "{file}:{line}:{column}: tcp {address} is not a loopback address; add open_to_network = true under [sender] (or --open-to-network) to let other computers connect"
                ),
                other => format!("{file}:{line}:{column}: tcp {other}"),
            });
        }
        (tcp, ..) => tcp.map_err(|error| format!("--tcp {error}"))?,
    };
    Ok(SenderPorts {
        tcp,
        pty: sender.pty,
    })
}

/// The flags that no scenario key holds, named when the setup is printed.
pub(crate) fn not_printed(extras: &Extras, other_setup: &[String]) -> Vec<String> {
    let mut notes = Vec::new();
    for (flag, given) in [
        ("--stock", extras.stock.is_some()),
        ("--cell", extras.cell.is_some()),
        ("--no-stock", extras.no_stock),
        ("--tool", !extras.tools.is_empty()),
    ] {
        if given {
            notes.push(format!("{flag} is not printed: a scenario has no key for it (a job holds the stock and the tools)"));
        }
    }
    for line in other_setup {
        notes.push(format!(
            "--setup `{line}` is not printed: a scenario's settings are $<n>=<value> lines"
        ));
    }
    notes
}
