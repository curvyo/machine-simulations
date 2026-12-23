//! The scenario file of the server: reading it, the effective setup of a request and `SaveSetup` (spec 2vw2, part C).
//!
//! The types, the overlay of flags over the file and the TOML writer are `machsim_core::config`; this module reads the
//! file, asks the clock's folder (`cwd`) and writes the saved setup.

use std::io::Write;
use std::path::{Path, PathBuf};

use machsim_core::config::{
    Effective, EffectiveSender, EffectiveSource, Scenario, absolute, is_bare_name, is_setting,
    parse_server_scenario, scenario_toml,
};
use machsim_core::job::{NAME_RULE, valid_name};
use machsim_core::stream::{ControllerId, ErrorCode, SETUP_EXISTS, ServerMessage};

use crate::files::{SCENARIOS, available};
use crate::setup::Request;

/// The scenario file `path`, read and checked; its errors are `<file>:<line>:<column>: <message>`.
///
/// # Errors
/// One line: the file cannot be read, or its first error.
pub fn read(path: &Path) -> Result<(PathBuf, Scenario), String> {
    let file = path.display().to_string();
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("{file}: cannot read the scenario: {error}"))?;
    let scenario = parse_server_scenario(&file, &text).map_err(|error| error.to_string())?;
    Ok((path.to_path_buf(), scenario))
}

/// The effective setup of a running server's request, as `--print-scenario` would write it for the same setup.
pub fn effective_of(request: &Request, cwd: &Path) -> Option<Effective> {
    let run = request.run.as_ref()?;
    let controller = run.controller.unwrap_or(ControllerId::Grblhal);
    let name = |text: &Option<String>| {
        text.as_ref().map(|text| {
            if is_bare_name(text) {
                text.clone()
            } else {
                absolute(cwd, text)
            }
        })
    };
    let source = if let Some(sender) = &run.sender {
        Some(EffectiveSource::Sender(EffectiveSender {
            tcp: sender
                .tcp
                .clone()
                .or_else(|| (!sender.pty).then(|| machsim_core::config::DEFAULT_TCP.to_owned())),
            pty: sender.pty,
            open_to_network: sender.open_to_network,
        }))
    } else if let Some(text) = name(&run.program) {
        Some(EffectiveSource::Program(text))
    } else {
        name(&run.recording).map(EffectiveSource::Recording)
    };
    Some(Effective {
        config: absolute(cwd, &request.dir.display().to_string()),
        machine: request
            .names
            .machine
            .as_deref()
            .map(crate::setup_db::canonical_name),
        tools: request.names.tools.clone(),
        material: request.names.material.clone(),
        job: request.names.job.clone(),
        controller,
        speed: request.speed,
        settings: request
            .setup
            .iter()
            .filter(|line| is_setting(line))
            .cloned()
            .collect(),
        source,
    })
}

/// `SaveSetup`: writes `<config>/scenarios/<name>.toml` for `request` and answers `SetupSaved`, or `Error save`; a file that
/// exists is only overwritten with `replace`, otherwise the text ends in [`SETUP_EXISTS`].
pub fn save(request: &Request, name: &str, replace: bool) -> Vec<ServerMessage> {
    let fail = |text: String| {
        vec![ServerMessage::Error {
            code: ErrorCode::Save,
            text,
        }]
    };
    if !valid_name(name) {
        return fail(format!(
            "`{}` is not a setup name: {NAME_RULE}",
            name.escape_debug()
        ));
    }
    match crate::library::unsaved(request) {
        Ok(false) => {}
        Ok(true) => return fail(crate::library::UNSAVED.to_owned()),
        Err(text) => return fail(text),
    }
    let Ok(cwd) = std::env::current_dir() else {
        return fail("the current folder of the server is gone".to_owned());
    };
    let Some(mut setup) = effective_of(request, &cwd) else {
        return fail("there is no setup to save: open one first".to_owned());
    };
    // The library the machine remembers is what the run uses: the saved setup names it (spec a9j7 criterion 26).
    if let Ok(loaded) = crate::setup::Setup::load(request)
        && loaded.from_memory
    {
        setup.tools = loaded.hello.config.tools;
    }
    let folder = Path::new(&setup.config).join(SCENARIOS);
    let path = folder.join(format!("{name}.toml"));
    let text = scenario_toml(&setup);
    let written = std::fs::create_dir_all(&folder).and_then(|()| {
        if replace {
            std::fs::write(&path, &text)
        } else {
            // Create-new: a file that appeared after the app's last `Hello` is not overwritten.
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .and_then(|mut file| file.write_all(text.as_bytes()))
        }
    });
    match written {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            fail(format!("{}: {SETUP_EXISTS}", path.display()))
        }
        Err(error) => fail(format!("{}: cannot write: {error}", path.display())),
        Ok(()) => vec![ServerMessage::SetupSaved {
            path: path.display().to_string(),
            scenarios: available(Path::new(&setup.config)).scenarios,
        }],
    }
}
