//! `Open`: checks everything first, then builds the new source and replaces the old one (spec s9ke part B, spec 2vw2 part B).
//!
//! A check that fails changes nothing. The order of the checks is the order of the fields on the start screen.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use machsim_core::open::{OpenField, Play, check_shape, open_error};
use machsim_core::stream::{
    ClientMessage, ControllerId, LiveState, Pace, RunInfo, SenderRequest, ServerMessage,
    Source as RunSource,
};
use machsim_firmware_io::{Ports, PortsConfig};

use crate::args::{Controller, speed_for, tcp_address};
use crate::change_choose::choose;
use crate::controllers;
use crate::files::PROGRAMS;
use crate::host::{Host, Source, open_error as refused};
use crate::live::{Launch, check_firmware, check_rules, read_program};
use crate::live_source::LiveSource;
use crate::session::Recorded;
use crate::setup::{Request, Setup};

/// What an `Open` asks for, as the message carries it.
struct Wanted<'a> {
    machine: &'a str,
    controller: Option<ControllerId>,
    program: Option<&'a str>,
    recording: Option<&'a str>,
    sender: Option<&'a SenderRequest>,
    pace: Pace,
    job: Option<&'a str>,
    tools: Option<&'a str>,
}

/// Opens the setup `message` names on `host`.
///
/// # Errors
/// The messages for the client: one `Error open` naming the field and the reason, or `Error running` while a live run
/// runs or holds. Nothing changed then.
pub fn open(host: &Host, message: &ClientMessage) -> Result<(), Vec<ServerMessage>> {
    let ClientMessage::Open {
        machine,
        controller,
        program,
        recording,
        sender,
        pace,
        job,
        tools,
    } = message
    else {
        return Err(refused("machine: not an Open message".to_owned()));
    };
    let wanted = Wanted {
        machine,
        controller: *controller,
        program: program.as_deref(),
        recording: recording.as_deref(),
        sender: sender.as_ref(),
        pace: pace.unwrap_or_default(),
        job: job.as_deref(),
        tools: tools.as_deref(),
    };
    let old = host.source();
    if let Source::Live(live) = &*old
        && matches!(live.state(), LiveState::Running | LiveState::Held)
    {
        return Err(vec![ServerMessage::Error {
            code: machsim_core::stream::ErrorCode::Running,
            text: "stop the run to change the setup".to_owned(),
        }]);
    }
    if let Some(name) = wanted.tools {
        // A library that does not exist is refused as `Configure` refuses it, before anything changes.
        let base = old.request();
        let checked = crate::files::read(&base.dir, crate::files::Kind::Tools, name).and_then(
            |(file, text)| {
                machsim_core::config::parse_tools(&file, &text)
                    .map(drop)
                    .map_err(|error| error.to_string())
            },
        );
        if let Err(text) = checked {
            return Err(vec![ServerMessage::Error {
                code: machsim_core::stream::ErrorCode::Config,
                text,
            }]);
        }
    }
    build(host, &old, &wanted).map_err(refused)
}

/// Checks, builds and swaps; the error is the text of `Error open`.
fn build(host: &Host, old: &Source, wanted: &Wanted<'_>) -> Result<(), String> {
    let play = check_shape(
        wanted.machine,
        wanted.controller,
        wanted.program,
        wanted.recording,
        wanted.sender,
    )?;
    let base = old.request();
    let file = match (play, wanted.program, wanted.recording) {
        (Play::Program, Some(name), _) => Some(resolve(&base.dir, name, OpenField::Program)?),
        (Play::Recording, _, Some(name)) => Some(resolve(&base.dir, name, OpenField::Recording)?),
        _ => None,
    };
    if let Some(id) = wanted.controller {
        let list = controllers::list(host.firmware.as_ref());
        if let Some(info) = list.iter().find(|info| info.name == id)
            && !info.available
        {
            let reason = info.reason.clone().unwrap_or_default();
            return Err(open_error(OpenField::Controller, &reason));
        }
    }
    let request = request_for(&base, wanted)?;
    let setup = Setup::load(&request).map_err(|text| load_error(wanted, &text))?;
    let mut request = request;
    request.saved.clone_from(&setup.saved);
    let source = match play {
        Play::Recording => recorded(file.as_deref(), request, &setup)?,
        Play::Program => program(host, file.as_deref(), request, &setup, wanted)?,
        Play::Sender => sender(host, old, request, &setup, wanted)?,
    };
    host.replace(source);
    Ok(())
}

/// The request the new setup starts from: the current one with the machine (and the job, if given) of the message.
fn request_for(base: &Request, wanted: &Wanted<'_>) -> Result<Request, String> {
    let mut request = base.clone();
    // The library and the magazine the files say, not an edit of the setup that is left (the app asked "Discard changes?").
    request.library = None;
    request.slots = None;
    let machine = Some(wanted.machine.to_owned());
    if let Some(name) = wanted.job {
        // The job is loaded as the file has it (not dirty); the machine of the message wins over the job's own.
        crate::files::read_job(&request.dir, name)
            .map_err(|text| open_error(OpenField::Job, &text))?;
        request.names.job = Some(name.to_owned());
        // Explicit names of an earlier `Configure` would win over the job's own: the file is loaded as it is.
        (request.names.tools, request.names.material) = (wanted.tools.map(str::to_owned), None);
        request.names.machine = machine;
        request.job = None;
        request.saved = None;
    } else {
        // The machine already in use is no change: the job's values stay.
        let same = request
            .names
            .machine
            .as_deref()
            .map(crate::setup_db::canonical_name)
            == Some(crate::setup_db::canonical_name(wanted.machine));
        let changed = (!same).then_some(machine);
        let tools = wanted.tools.map(str::to_owned);
        choose(&mut request, [&changed.flatten(), &tools, &None], None)
            .map_err(|text| open_error(OpenField::Job, &text))?;
    }
    if let Some(id) = wanted.controller {
        request.speed = speed_for(Controller::from(id), wanted.pace);
    }
    request.run = Some(RunInfo {
        source: if wanted.recording.is_some() {
            RunSource::Recorded
        } else {
            RunSource::Live
        },
        controller: wanted.controller,
        program: wanted.program.map(str::to_owned),
        recording: wanted.recording.map(str::to_owned),
        pace: wanted.pace,
        sender: wanted.sender.cloned(),
    });
    Ok(request)
}

/// A setup that does not load is the machine's fault unless a job was named and the text is not about the machine.
fn load_error(wanted: &Wanted<'_>, text: &str) -> String {
    let field = if wanted.job.is_some() && !text.contains(wanted.machine) {
        OpenField::Job
    } else {
        OpenField::Machine
    };
    open_error(field, text)
}

/// A name in `programs/` or an absolute path that exists.
fn resolve(dir: &Path, name: &str, field: OpenField) -> Result<PathBuf, String> {
    let path = if name.contains(['/', '\\']) {
        let path = PathBuf::from(name);
        if !path.is_absolute() {
            return Err(open_error(
                field,
                &format!("`{name}` is neither a name in {PROGRAMS}/ nor an absolute path"),
            ));
        }
        path
    } else {
        dir.join(PROGRAMS).join(name)
    };
    if path.is_file() {
        Ok(path)
    } else {
        Err(open_error(
            field,
            &format!("there is no file {}", path.display()),
        ))
    }
}

/// The recorded source of `file`, paused at 0 on the new setup.
fn recorded(file: Option<&Path>, request: Request, setup: &Setup) -> Result<Source, String> {
    let file = file.ok_or_else(|| open_error(OpenField::Recording, "no file"))?;
    let recorded = Recorded::from_file(file, request, setup)
        .map_err(|error| open_error(OpenField::Recording, &format!("{error:#}")))?;
    Ok(Source::Recorded(Box::new(recorded)))
}

/// The firmware of a live run for `controller` and what the pace comes to.
fn launch(host: &Host, controller: ControllerId, pace: Pace) -> Launch {
    let controller = Controller::from(controller);
    Launch {
        controller,
        firmware: host
            .firmware
            .as_ref()
            .filter(|(given, _)| *given == controller)
            .map(|(_, path)| path.clone()),
        speed: speed_for(controller, pace),
    }
}

/// A live source for a program that waits for `Start`.
fn program(
    host: &Host,
    file: Option<&Path>,
    request: Request,
    setup: &Setup,
    wanted: &Wanted<'_>,
) -> Result<Source, String> {
    let (Some(file), Some(id)) = (file, wanted.controller) else {
        return Err(open_error(OpenField::Program, "no file"));
    };
    let launch = launch(host, id, wanted.pace);
    check_rules(
        launch.controller,
        setup.rules.as_ref(),
        setup.machine.first_stall_key(),
    )
    .map_err(|error| open_error(OpenField::Controller, &error.to_string()))?;
    check_firmware(launch.controller, launch.firmware.as_deref())
        .map_err(|error| open_error(OpenField::Controller, &error.to_string()))?;
    read_program(launch.controller, file)
        .map_err(|error| open_error(OpenField::Program, &format!("{error:#}")))?;
    let live = LiveSource::new(launch, file, request, setup)
        .map_err(|error| open_error(OpenField::Program, &format!("{error:#}")))?;
    Ok(Source::Live(Box::new(live)))
}

/// A live source for an outside sender: the ports are bound (or taken over from the old sender source on the same address)
/// and the controller is on.
fn sender(
    host: &Host,
    old: &Source,
    request: Request,
    setup: &Setup,
    wanted: &Wanted<'_>,
) -> Result<Source, String> {
    let (Some(asked), Some(id)) = (wanted.sender, wanted.controller) else {
        return Err(open_error(OpenField::Sender, "no sender request"));
    };
    let launch = launch(host, id, wanted.pace);
    check_rules(
        launch.controller,
        setup.rules.as_ref(),
        setup.machine.first_stall_key(),
    )
    .map_err(|error| open_error(OpenField::Controller, &error.to_string()))?;
    check_firmware(launch.controller, launch.firmware.as_deref())
        .map_err(|error| open_error(OpenField::Controller, &error.to_string()))?;
    let tcp = tcp_address(
        asked
            .tcp
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty()),
        asked.pty,
        asked.open_to_network,
    )
    .map_err(|error| open_error(OpenField::Sender, &error.to_string()))?;
    let ports = ports_for(
        old,
        &PortsConfig {
            tcp,
            pty: asked.pty,
        },
    )
    .map_err(|error| open_error(OpenField::Sender, &error.to_string()))?;
    let live = LiveSource::start_sender(launch, &ports, request, setup)
        .map_err(|error| open_error(OpenField::Sender, &format!("{error:#}")))?;
    Ok(Source::Live(Box::new(live)))
}

/// The ports the new sender source listens on. An address the old sender source holds is taken over: with the same pty
/// choice its bound ports stay (the old firmware is powered off by the replace, once the new one is on), otherwise the
/// listener stays and only the pty is switched (a pty that cannot be opened leaves the old run untouched). Anything else
/// is bound new.
fn ports_for(old: &Source, config: &PortsConfig) -> Result<Arc<Ports>, machsim_firmware_io::Error> {
    let held = match old {
        Source::Live(live) => live.ports().filter(|ports| {
            ports.tcp() == config.tcp && config.tcp.is_some_and(|address| address.port() != 0)
        }),
        _ => None,
    };
    let Some(held) = held else {
        return Ports::bind(config).map(Arc::new);
    };
    if held.pty().is_some() == config.pty {
        return Ok(Arc::clone(held));
    }
    // Only the pty changes: the TCP listener stays bound, so a pty that cannot be opened leaves the old run as it was.
    held.with_pty(config.pty).map(Arc::new)
}
