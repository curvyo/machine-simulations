//! `Open`: checks everything first, then builds the new source and replaces the old one (spec s9ke part B, spec 2vw2 part B).
//!
//! A check that fails changes nothing. The order of the checks is the order of the fields on the start screen.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use machsim_core::EventFile;
use machsim_core::open::{OpenField, Play, check_shape, open_error};
use machsim_core::stream::{
    ClientMessage, ControllerId, LiveState, Pace, PaceKind, RunInfo, SenderRequest, ServerMessage,
    Source as RunSource,
};
use machsim_firmware_io::{Ports, PortsConfig, checked_address, network_warning};

use crate::args::Controller;
use crate::change::choose;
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
    let machine = Some(wanted.machine.to_owned());
    if let Some(name) = wanted.job {
        // The job is loaded as the file has it (not dirty); the machine of the message wins over the job's own.
        crate::files::read_job(&request.dir, name)
            .map_err(|text| open_error(OpenField::Job, &text))?;
        request.names.job = Some(name.to_owned());
        request.names.machine = machine;
        request.job = None;
        request.saved = None;
    } else {
        choose(&mut request, [&machine, &None, &None], None)
            .map_err(|text| open_error(OpenField::Job, &text))?;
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
    let EventFile { program, events } = crate::load(file)
        .map_err(|error| open_error(OpenField::Recording, &format!("{error:#}")))?;
    let playback = setup
        .recorded(&events, program.as_ref())
        .map_err(|text| open_error(OpenField::Recording, &format!("{}: {text}", file.display())))?;
    let recorded = Recorded::new(events, program, request, playback);
    Ok(Source::Recorded(Box::new(recorded)))
}

/// The firmware of a live run for `controller` and what the pace comes to.
fn launch(host: &Host, controller: ControllerId, pace: Pace) -> Launch {
    let controller = Controller::from(controller);
    let speed = match controller.into_id().pace() {
        PaceKind::Free if pace == Pace::RealTime => 1.0,
        PaceKind::RealTimeOnly => 1.0,
        PaceKind::Free | PaceKind::FastOnly => 0.0,
    };
    Launch {
        controller,
        firmware: host
            .firmware
            .as_ref()
            .filter(|(given, _)| *given == controller)
            .map(|(_, path)| path.clone()),
        speed,
    }
}

impl Controller {
    fn into_id(self) -> ControllerId {
        self.into()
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
    check_rules(launch.controller, setup.rules.as_ref())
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
    check_rules(launch.controller, setup.rules.as_ref())
        .map_err(|error| open_error(OpenField::Controller, &error.to_string()))?;
    check_firmware(launch.controller, launch.firmware.as_deref())
        .map_err(|error| open_error(OpenField::Controller, &error.to_string()))?;
    let tcp = match asked
        .tcp
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        Some(text) => Some(
            checked_address(text, asked.open_to_network)
                .map_err(|error| open_error(OpenField::Sender, &error.to_string()))?,
        ),
        None if asked.pty => None,
        None => Some(std::net::SocketAddr::from((
            std::net::Ipv4Addr::LOCALHOST,
            0,
        ))),
    };
    let config = PortsConfig {
        tcp,
        pty: asked.pty,
    };
    let ports = match reusable(old, &config) {
        Some(ports) => {
            // The old sender source holds the very address: its firmware goes first, the bound ports stay.
            old.shutdown();
            ports
        }
        None => Arc::new(
            Ports::bind(&config)
                .map_err(|error| open_error(OpenField::Sender, &error.to_string()))?,
        ),
    };
    if ports.network()
        && let Some(address) = ports.tcp()
    {
        eprintln!("machsim-server: {}", network_warning(&address.to_string()));
    }
    ports.starting();
    let live =
        LiveSource::new_sender(launch, request, setup, Arc::clone(&ports)).map_err(|error| {
            ports.detach();
            open_error(OpenField::Sender, &format!("{error:#}"))
        })?;
    drop(ports.announce(&mut std::io::stdout()));
    Ok(Source::Live(Box::new(live)))
}

/// The ports of the old source when it is a sender source on the same fixed address with the same pty choice.
fn reusable(old: &Source, config: &PortsConfig) -> Option<Arc<Ports>> {
    let Source::Live(live) = old else { return None };
    let ports = live.ports()?;
    let same = ports.tcp() == config.tcp
        && config.tcp.is_some_and(|address| address.port() != 0)
        && ports.pty().is_some() == config.pty;
    same.then(|| Arc::clone(ports))
}
