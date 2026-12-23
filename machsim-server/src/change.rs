//! Changes of the setup a client asks for (`Configure`, `Reload`, `SetJob`, `NewJob`, `SaveJob`), for a recorded run
//! and for a live run that waits in Setup: the request is changed, loaded, and the client's playback replaced.

use std::path::Path;

use machsim_core::FirmwareEvent;
use machsim_core::Program;
use machsim_core::job::{JobInfo, JobValues};
use machsim_core::mount::with_mount;
use machsim_core::playback::Playback;
use machsim_core::stream::{ClientMessage, ErrorCode, LiveState, ServerMessage};

use crate::change_choose::choose;
use crate::change_memory;
use crate::change_tools;
use crate::files::available;
use crate::jobs;
use crate::library;
use crate::setup::{Request, Setup};

pub fn bad_job(text: String) -> ServerMessage {
    ServerMessage::Error {
        code: ErrorCode::Job,
        text,
    }
}

pub fn bad_message(text: String) -> ServerMessage {
    ServerMessage::Error {
        code: ErrorCode::BadMessage,
        text,
    }
}

/// The configuration and playback a new client starts with.
#[derive(Clone)]
pub struct Current {
    pub request: Request,
    pub playback: Playback,
}

/// What the run is that the setup is changed for.
pub enum Run<'a> {
    /// A recorded run: every change starts it over, paused at 0.
    Recorded {
        events: &'a [FirmwareEvent],
        program: Option<&'a Program>,
    },
    /// The idle server: no run, so nothing restarts; the client gets the new `Hello`.
    Idle,
    /// A live run in Setup or Ended: the stock is fresh and nothing plays.
    Live {
        program: Option<&'a Program>,
        holds: bool,
        sender: Option<machsim_core::stream::SenderInfo>,
    },
}

impl Run<'_> {
    fn playback(&self, setup: &Setup) -> Result<Playback, String> {
        match self {
            Run::Recorded { events, program } => setup.recorded(events, *program),
            Run::Idle => Ok(setup.idle()),
            Run::Live {
                program,
                holds,
                sender,
            } => {
                let playback = setup
                    .live()
                    .with_program(program.map(Clone::clone))
                    .with_sender(sender.clone())
                    .with_live_state(LiveState::Setup);
                Ok(if *holds {
                    playback.with_live_holds()
                } else {
                    playback
                })
            }
        }
    }

    /// What follows `Hello` and the program when a client starts over with `fresh`.
    fn restart(
        &self,
        fresh: &mut Playback,
        speed: machsim_core::stream::SpeedFactor,
    ) -> Vec<ServerMessage> {
        match self {
            Run::Recorded { .. } => {
                drop(fresh.handle(&ClientMessage::Speed { factor: speed }));
                fresh.handle(&ClientMessage::Seek { at_ns: 0 })
            }
            Run::Idle => Vec::new(),
            Run::Live { .. } => fresh.setup_messages(),
        }
    }
}

/// Whether the message changes the setup.
pub fn is_change(message: &ClientMessage) -> bool {
    matches!(
        message,
        ClientMessage::Configure { .. }
            | ClientMessage::Reload
            | ClientMessage::SetJob { .. }
            | ClientMessage::NewJob
            | ClientMessage::SaveJob { .. }
            | ClientMessage::SetTools { .. }
            | ClientMessage::NewTools
            | ClientMessage::SaveTools { .. }
            | ClientMessage::UseTools
            | ClientMessage::ForgetTools
            | ClientMessage::SetSlots { .. }
    )
}

/// What a request to change the setup is, which decides its error code and whether a change of `confirm` alone is
/// answered with `Job`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum How {
    Config,
    SetJob,
    NewJob,
    /// `SetTools` and `NewTools`: the run restarts with the new library.
    Tools,
    /// `SetTools` that changed only the library's title: nothing restarts, `Library` is the answer.
    Title,
}

impl How {
    fn error(self) -> ErrorCode {
        match self {
            How::Config => ErrorCode::Config,
            How::SetJob | How::NewJob => ErrorCode::Job,
            How::Tools | How::Title => ErrorCode::Tools,
        }
    }
}

/// Answers a message that changes the setup; `playback` is the client's.
pub fn change(
    current: &mut Current,
    run: &Run<'_>,
    message: &ClientMessage,
    playback: &mut Playback,
) -> Vec<ServerMessage> {
    match message {
        ClientMessage::Configure { .. } | ClientMessage::Reload => {
            reconfigure(current, run, message, playback)
        }
        ClientMessage::SetJob { job } => set_job(current, run, job, playback),
        ClientMessage::NewJob => new_job(current, run, playback),
        ClientMessage::SaveJob { name } => save_job(current, name, playback),
        ClientMessage::SetTools { library } => change_tools::set(current, run, library, playback),
        ClientMessage::NewTools => change_tools::new(current, run, playback),
        ClientMessage::SaveTools {
            name,
            replace,
            use_for_machine,
        } => change_tools::save(current, name, (*replace, *use_for_machine), playback),
        ClientMessage::UseTools => change_memory::use_tools(current, playback),
        ClientMessage::ForgetTools => change_memory::forget_tools(current, playback),
        ClientMessage::SetSlots { slots } => {
            change_memory::set_slots(current, run, slots, playback)
        }
        // invariant: the sessions pass only the messages of `is_change`.
        _ => Vec::new(),
    }
}

/// `Configure` or `Reload`: reads the files again; if all are valid, `playback` starts over paused at 0 with the
/// same speed (`Hello`, `Reset`, the whole grid, `State`), else `Error config` and nothing changes.
fn reconfigure(
    current: &mut Current,
    run: &Run<'_>,
    message: &ClientMessage,
    playback: &mut Playback,
) -> Vec<ServerMessage> {
    let mut request = current.request.clone();
    if let ClientMessage::Configure {
        machine,
        tools,
        material,
        job,
    } = message
    {
        if let Err(text) = choose(&mut request, [machine, tools, material], job.as_deref()) {
            return vec![ServerMessage::Error {
                code: ErrorCode::Config,
                text,
            }];
        }
    } else {
        // Reading the files again drops edited job values: the file is what is on disk.
        request.job = None;
        request.saved = None;
    }
    // The files are what is on disk: an edited library and an edited assignment are dropped (the app asked "Discard changes?"
    // before).
    request.library = None;
    request.slots = None;
    apply(current, run, request, How::Config, playback)
}

/// `SetJob`: checks the values, then restarts the run, or sends `Job` when only `confirm` changed.
fn set_job(
    current: &mut Current,
    run: &Run<'_>,
    values: &JobValues,
    playback: &mut Playback,
) -> Vec<ServerMessage> {
    if let Err(error) = values.validate() {
        return vec![ServerMessage::Error {
            code: ErrorCode::Job,
            text: error.to_string(),
        }];
    }
    let mut request = current.request.clone();
    // The command line's stock (`--stock`, `--no-stock`) outranks the job's, so an edit of it cannot take effect.
    if (request.stock.is_some() || request.no_stock) && values.stock != playback.job().values.stock
    {
        return vec![bad_job(
            "the stock comes from --stock or --no-stock on the command line; start the server without it to \
             edit the block"
                .to_owned(),
        )];
    }
    // A job that names another library than the one in force reads that library's file; the working copy of the first is not it.
    let named = values.tools.as_ref();
    let in_force = playback.library().and_then(|library| library.name.as_ref());
    if request.library.is_some() && named.is_some_and(|name| Some(name) != in_force) {
        match library::unsaved(&request) {
            Ok(false) => {}
            Ok(true) => return vec![bad_job(library::UNSAVED.to_owned())],
            Err(text) => return vec![bad_job(text)],
        }
        request.library = None;
    }
    let machine_before = machine_of(&request);
    request.job = Some(values.clone());
    // Another machine has another magazine: an assignment of the old one is dropped (spec a9j7 criterion 38), as `Configure` and
    // `Open` drop it. The job's own machine wins over the explicit one, so it is the loaded setup that tells.
    if machine_of(&request) != machine_before {
        request.slots = None;
    }
    apply(current, run, request, How::SetJob, playback)
}

/// The machine a request loads, as `Hello.config.machine` names it; `None` for the built-in or a request that does not load.
fn machine_of(request: &Request) -> Option<String> {
    Setup::load(request)
        .ok()
        .and_then(|setup| setup.hello.config.machine)
}

/// `NewJob`: the job of the current files, unsaved, with `confirm` on.
fn new_job(current: &mut Current, run: &Run<'_>, playback: &mut Playback) -> Vec<ServerMessage> {
    let mut request = current.request.clone();
    let values = &playback.job().values;
    request.names.job = None;
    request.names.machine.clone_from(&values.machine);
    request.names.tools.clone_from(&values.tools);
    request.names.material.clone_from(&values.material);
    request.job = Some(JobValues {
        confirm: true,
        ..JobValues::default()
    });
    request.saved = None;
    request.library = None;
    request.slots = None;
    apply(current, run, request, How::NewJob, playback)
}

/// `Continue` with a tool other than the one the hold suggests, in a recorded run: the tool is mounted for the program's
/// number, the run starts over with that mount and goes on from the hold, so the picture equals a run that had the mount
/// from the start.
pub fn mount(
    current: &mut Current,
    run: &Run<'_>,
    tool: u32,
    playback: &mut Playback,
) -> Vec<ServerMessage> {
    let Some(hold) = playback.hold() else {
        return vec![ServerMessage::Error {
            code: ErrorCode::NotHeld,
            text: "nothing is held".to_owned(),
        }];
    };
    let mut request = current.request.clone();
    request.job = Some(with_mount(&playback.job().values, hold.programmed.0, tool));
    let loaded = Setup::load(&request).and_then(|setup| {
        let fresh = run.playback(&setup)?;
        Ok((setup, fresh))
    });
    let (setup, mut fresh) = match loaded {
        Ok(loaded) => loaded,
        Err(text) => return vec![bad_job(text)],
    };
    request.saved.clone_from(&setup.saved);
    *current = Current {
        request,
        playback: fresh.clone(),
    };
    drop(fresh.handle(&ClientMessage::Speed {
        factor: playback.speed(),
    }));
    let mut out = vec![ServerMessage::Job {
        job: fresh.job().clone(),
        jobs: setup.hello.available.jobs.clone(),
    }];
    out.extend(fresh.resume_after_hold(hold.at));
    *playback = fresh;
    out
}

/// `SaveJob`: writes the values in force as `jobs/<name>.toml`; the job then has that name and is not dirty.
fn save_job(current: &mut Current, name: &str, playback: &mut Playback) -> Vec<ServerMessage> {
    match library::unsaved(&current.request) {
        Ok(false) => {}
        Ok(true) => {
            return vec![ServerMessage::Error {
                code: ErrorCode::Save,
                text: library::UNSAVED.to_owned(),
            }];
        }
        Err(text) => {
            return vec![ServerMessage::Error {
                code: ErrorCode::Save,
                text,
            }];
        }
    }
    let values = playback.job().values.clone();
    match save(&current.request.dir, name, &values, playback) {
        Err(text) => vec![ServerMessage::Error {
            code: ErrorCode::Save,
            text,
        }],
        Ok(message) => {
            current.request.names.job = Some(name.to_owned());
            current.request.job = None;
            current.request.saved = Some(values);
            if let ServerMessage::Job { job, jobs } = &message {
                current.playback.set_job(job.clone(), jobs.clone());
            }
            vec![message]
        }
    }
}

/// Loads `request`; if it is valid the client's `playback` starts over (or only the job changes), else the
/// error for `how` and nothing changes.
pub(crate) fn apply(
    current: &mut Current,
    run: &Run<'_>,
    mut request: Request,
    how: How,
    playback: &mut Playback,
) -> Vec<ServerMessage> {
    let loaded = Setup::load(&request).and_then(|setup| {
        let fresh = run.playback(&setup)?;
        Ok((setup, fresh))
    });
    let (setup, mut fresh) = match loaded {
        Ok(loaded) => loaded,
        Err(text) => {
            return vec![ServerMessage::Error {
                code: how.error(),
                text,
            }];
        }
    };
    request.saved.clone_from(&setup.saved);
    *current = Current {
        request,
        playback: fresh.clone(),
    };
    if how == How::Title
        && let Some(library) = fresh.library().cloned()
    {
        let tools = setup.hello.available.tools.clone();
        playback.set_library(library.clone(), tools.clone());
        return vec![ServerMessage::Library { library, tools }];
    }
    if how == How::SetJob && only_confirm_differs(&playback.job().values, &setup.values) {
        let (job, jobs) = (fresh.job().clone(), setup.hello.available.jobs.clone());
        playback.set_job(job.clone(), jobs.clone());
        return vec![ServerMessage::Job { job, jobs }];
    }
    let mut out = vec![fresh.hello()];
    out.extend(fresh.program_messages());
    out.extend(run.restart(&mut fresh, playback.speed()));
    *playback = fresh;
    out
}

/// Whether `new` is `old` with another `confirm` and nothing else: the run does not change.
fn only_confirm_differs(old: &JobValues, new: &JobValues) -> bool {
    let mut same = old.clone();
    same.confirm = new.confirm;
    same == *new
}

/// Writes the job and answers with the `Job` message; the client's `playback` takes the new name.
fn save(
    dir: &Path,
    name: &str,
    values: &JobValues,
    playback: &mut Playback,
) -> Result<ServerMessage, String> {
    jobs::save(dir, name, values)?;
    let jobs = available(dir).jobs;
    let job = JobInfo {
        name: Some(name.to_owned()),
        dirty: false,
        ..playback.job().clone()
    };
    playback.set_job(job.clone(), jobs.clone());
    Ok(ServerMessage::Job { job, jobs })
}
