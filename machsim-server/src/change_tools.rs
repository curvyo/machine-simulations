//! `SetTools`, `NewTools` and `SaveTools` (spec a9j7): the working copy of the tool library, the restart it causes and the file it
//! is written to. The messages are answered like the job's: whole values in, the effect out.

use machsim_core::config::{check_library, new_library};
use machsim_core::job::JobValues;
use machsim_core::playback::Playback;
use machsim_core::stream::{ErrorCode, LibraryValues, ServerMessage};

use crate::change::{Current, How, Run, apply};
use crate::change_memory;
use crate::library::{self, LibraryWork};
use crate::setup::{Request, Setup};

fn refuse(code: ErrorCode, text: impl Into<String>) -> Vec<ServerMessage> {
    vec![ServerMessage::Error {
        code,
        text: text.into(),
    }]
}

/// `SetTools`: checks the values, then restarts the run with them, or sends `Library` when only the title changed, or sends
/// nothing for values that equal the working copy.
pub fn set(
    current: &mut Current,
    run: &Run<'_>,
    values: &LibraryValues,
    playback: &mut Playback,
) -> Vec<ServerMessage> {
    if let Err(issue) = check_library(values) {
        return refuse(ErrorCode::Tools, issue.text(values));
    }
    let working = match Setup::load(&current.request) {
        Ok(setup) => setup.library,
        Err(text) => return refuse(ErrorCode::Tools, text),
    };
    let Some(working) = working else {
        return refuse(ErrorCode::Tools, "no library: start one with New");
    };
    if working.values.same_as(values) {
        return Vec::new();
    }
    let mut request = current.request.clone();
    request.library = Some(LibraryWork {
        values: values.clone(),
        saved: working.saved,
    });
    let how = if working.values.same_tools(values) {
        How::Title
    } else {
        How::Tools
    };
    apply(current, run, request, how, playback)
}

/// `NewTools`: a library of one tool, unsaved and without a name; the job no longer names a library.
pub fn new(current: &mut Current, run: &Run<'_>, playback: &mut Playback) -> Vec<ServerMessage> {
    let mut request = current.request.clone();
    request.names.tools = None;
    request.library = Some(LibraryWork {
        values: new_library(),
        saved: None,
    });
    let job = playback.job();
    if job.name.is_some() || request.job.is_some() {
        request.job = Some(JobValues {
            tools: None,
            ..request.job.clone().unwrap_or_else(|| job.values.clone())
        });
    }
    apply(current, run, request, How::Tools, playback)
}

/// `SaveTools`: writes the working copy as `tools/<name>.toml`; the library then has that name and is not dirty, and a job that
/// names a library names this one.
pub fn save(
    current: &mut Current,
    name: &str,
    (replace, use_for_machine): (bool, bool),
    playback: &mut Playback,
) -> Vec<ServerMessage> {
    let setup = match Setup::load(&current.request) {
        Ok(setup) => setup,
        Err(text) => return refuse(ErrorCode::Save, text),
    };
    let Some(state) = setup.library else {
        return refuse(
            ErrorCode::Save,
            "there is no tool library to save: start one with New",
        );
    };
    if let Err(text) = library::save(&current.request.dir, name, replace, &state.values) {
        return refuse(ErrorCode::Save, text);
    }
    let mut request = current.request.clone();
    request.names.tools = Some(name.to_owned());
    // The file holds the values now: the next load reads it.
    request.library = None;
    name_in_job(&mut request, playback, name);
    let Ok(saved) = Setup::load(&request) else {
        return refuse(
            ErrorCode::Save,
            "the library was saved but cannot be read back",
        );
    };
    let Some(library) = saved.hello.library.clone() else {
        return Vec::new();
    };
    let tools = saved.hello.available.tools.clone();
    let mut out = vec![ServerMessage::Library {
        library: library.clone(),
        tools: tools.clone(),
    }];
    playback.set_library(library.clone(), tools.clone());
    current.playback.set_library(library, tools);
    // A job that named another library, or none, now names this one and is unsaved (spec a9j7 criterion 10).
    if saved.hello.job != *playback.job() {
        let jobs = saved.hello.available.jobs.clone();
        playback.set_job(saved.hello.job.clone(), jobs.clone());
        current
            .playback
            .set_job(saved.hello.job.clone(), jobs.clone());
        out.push(ServerMessage::Job {
            job: saved.hello.job.clone(),
            jobs,
        });
    }
    current.request = request;
    current.request.saved.clone_from(&saved.saved);
    if use_for_machine {
        // The library file is written; the memory file follows, and a failure of it does not undo the library.
        match change_memory::remember(current, playback) {
            Ok(message) => out.push(message),
            Err((_, text)) => out.push(ServerMessage::Error {
                code: ErrorCode::Save,
                text: format!("the library was saved; remembering it failed: {text}"),
            }),
        }
    }
    out
}

/// The job's `tools` becomes `name`: its values are edited values from now on, so the job file on disk is unchanged and the job
/// shows as unsaved, also for a job without a file (spec a9j7 criterion 10).
fn name_in_job(request: &mut Request, playback: &Playback, name: &str) {
    let mut values = request
        .job
        .clone()
        .unwrap_or_else(|| playback.job().values.clone());
    if values.tools.as_deref() != Some(name) {
        values.tools = Some(name.to_owned());
        request.job = Some(values);
    }
}
