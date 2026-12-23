//! Changes of the setup a client asks for (`Configure`, `Reload`, `SetJob`, `NewJob`, `SaveJob`), for a recorded run
//! and for a live run that waits in Setup: the request is changed, loaded, and the client's playback replaced.

use std::path::Path;

use machsim_core::FirmwareEvent;
use machsim_core::Mm;
use machsim_core::Program;
use machsim_core::config::{ToolsFrom, ToolsNames, memory_key, resolve_tools};
use machsim_core::job::{JobInfo, JobValues, StockValues};
use machsim_core::mount::with_mount;
use machsim_core::playback::Playback;
use machsim_core::stream::{ClientMessage, ErrorCode, LiveState, ServerMessage};

use crate::change_memory;
use crate::change_tools;
use crate::files::{available, read_job};
use crate::jobs;
use crate::library;
use crate::memory::{self, Memory};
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
    request.job = Some(values.clone());
    apply(current, run, request, How::SetJob, playback)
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

/// Applies the names of a `Configure` to `request`. A job's names replace the explicit ones it gives; the names the
/// message gives win over the job's.
///
/// A new machine, tool library or material changes a job that is read from its file in the same way as an edited
/// one: the job's values are taken from the file first, then the ones the choice makes void are dropped (another
/// machine has other pads, another material another blank).
pub(crate) fn choose(
    request: &mut Request,
    [machine, tools, material]: [&Option<String>; 3],
    job: Option<&str>,
) -> Result<(), String> {
    // The library the machine in use remembers, when a request names no library: it is "chosen so far" once the machine changes.
    let remembered_before =
        (machine.is_some() && tools.is_none() && job.is_none() && request.names.tools.is_none())
            .then(|| Setup::load(request).ok())
            .flatten()
            .filter(|setup| setup.from_memory)
            .and_then(|setup| setup.hello.config.tools);
    if let Some(name) = job {
        let file = read_job(&request.dir, name)?;
        for (given, slot) in [
            (&file.values.machine, &mut request.names.machine),
            (&file.values.tools, &mut request.names.tools),
            (&file.values.material, &mut request.names.material),
        ] {
            if given.is_some() {
                *slot = None;
            }
        }
        request.names.job = Some(name.to_owned());
        request.job = None;
        request.saved = None;
    }
    if (machine.is_some() || tools.is_some() || material.is_some())
        && request.job.is_none()
        && request.names.job.is_some()
    {
        request.job = Some(Setup::load(request)?.values);
    }
    let old_top = match (machine, &request.job) {
        (Some(_), Some(values)) if values.stock.is_some() => Some(
            Setup::load(request)
                .ok()
                .and_then(|setup| setup.machine.table().top_z),
        ),
        _ => None,
    };
    for (name, slot) in [
        (machine, &mut request.names.machine),
        (tools, &mut request.names.tools),
        (material, &mut request.names.material),
    ] {
        if name.is_some() {
            slot.clone_from(name);
        }
    }
    if let Some(values) = &mut request.job {
        if machine.is_some() {
            (values.machine, values.plate, values.setter) = (None, None, None);
        }
        if material.is_some() {
            (values.material, values.stock) = (None, None);
        }
        if tools.is_some() {
            values.tools = None;
        }
    }
    if let Some(old_top) = old_top {
        follow_table(request, old_top);
    }
    remembered_replaces_so_far(
        request,
        machine.as_deref(),
        tools.as_deref(),
        remembered_before,
    );
    Ok(())
}

/// A new machine that remembers a library replaces the library chosen so far, unless a flag pinned it, the request named
/// one, or the job names one (spec a9j7 criterion 26); a machine without a memory keeps it.
fn remembered_replaces_so_far(
    request: &mut Request,
    machine: Option<&str>,
    chosen: Option<&str>,
    before: Option<String>,
) {
    let Some(machine) = machine else {
        return;
    };
    let Some(so_far) = request.names.tools.clone().or(before) else {
        return;
    };
    let laser = Setup::load(request).is_ok_and(|setup| setup.machine.laser().is_some());
    let key = (!laser).then(|| memory_key(Some(machine))).flatten();
    let remembered = key.and_then(|key| match memory::read(&request.dir, &key) {
        Memory::Valid(values) => Some(values.tools),
        _ => None,
    });
    let exists = remembered.as_deref().filter(|name| {
        request
            .dir
            .join("tools")
            .join(format!("{name}.toml"))
            .is_file()
    });
    let job = request
        .job
        .as_ref()
        .and_then(|values| values.tools.as_deref());
    let pinned = request.tools_pinned.then_some(so_far.as_str());
    let keeps = resolve_tools(&ToolsNames {
        flag: pinned,
        job,
        chosen,
        memory: exists,
        so_far: Some(&so_far),
    });
    match keeps.map(|(_, from)| from) {
        Some(ToolsFrom::Memory) => request.names.tools = None,
        Some(ToolsFrom::SoFar) => request.names.tools = Some(so_far),
        _ => {}
    }
}

/// A job stock that lay on the old machine's table (or whose machine had none) lies on the new machine's table: the job
/// values carry its `top_z`, but it was never positioned in Z (spec mr92 part B). A stock above or below the old table
/// was, so it stays where it is.
fn follow_table(request: &mut Request, old_top: Option<Mm>) {
    let Some(values) = request.job.as_ref() else {
        return;
    };
    let Some(stock) = values.stock else {
        return;
    };
    // The job values store `top_z` resolved; only the job file says whether it was given (and an edit of the height
    // makes it the customer's own).
    let file = request
        .names
        .job
        .as_deref()
        .and_then(|name| read_job(&request.dir, name).ok());
    let given = file.as_ref().is_some_and(|file| {
        file.top_given()
            && file
                .values
                .stock
                .is_some_and(|saved| saved.top_z == stock.top_z)
    });
    // Without a table on the old machine nothing says where the stock lay: a job file that gave `top_z` says it was
    // placed; with no file (SetJob, NewJob, `--stock`) or one that left it out, it never was.
    let ungiven = file.as_ref().is_none_or(|file| !file.top_given());
    let rested = match old_top {
        Some(top) => (stock.top_z.0 - stock.thickness.0 - top.0).abs() <= TABLE_REST_TOLERANCE.0,
        None => ungiven,
    };
    if given || !rested {
        return;
    }
    // The new machine's table: the same job with the stock left to the machine's blank.
    let mut probe = request.clone();
    probe.job = Some(JobValues {
        stock: None,
        ..values.clone()
    });
    let Some(new_top) = Setup::load(&probe)
        .ok()
        .and_then(|setup| setup.machine.table().top_z)
    else {
        return;
    };
    if let Some(values) = &mut request.job {
        values.stock = Some(StockValues {
            top_z: Mm(new_top.0 + stock.thickness.0),
            ..stock
        });
    }
}

/// How far (mm) a stock's bottom may be from the table top to count as resting on it.
const TABLE_REST_TOLERANCE: Mm = Mm(1e-6);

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
