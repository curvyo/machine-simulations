//! One client's session: Hello, then the playback or the live feed until the client leaves.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use std::path::Path;

use machsim_core::job::{JobInfo, JobValues};
use machsim_core::playback::Playback;
use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage};
use machsim_core::{FirmwareEvent, Ns, Program};

use crate::conn::{Conn, Inbound};
use crate::files::{available, read_job};
use crate::jobs;
use crate::live::Live;
use crate::setup::{Request, Setup};

/// One wall tick: 1/60 s.
const TICK: Duration = Duration::from_nanos(16_666_667);
/// How often the live event list is looked at.
const LIVE_POLL: Duration = Duration::from_millis(20);

fn bad_job(text: String) -> ServerMessage {
    ServerMessage::Error {
        code: ErrorCode::Job,
        text,
    }
}

fn bad_message(text: String) -> ServerMessage {
    ServerMessage::Error {
        code: ErrorCode::BadMessage,
        text,
    }
}

/// The configuration and playback a new client starts with.
struct Current {
    request: Request,
    playback: Playback,
}

/// What a request to change the setup is, which decides its error code and whether a change of `confirm` alone is
/// answered with `Job`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Config,
    SetJob,
    NewJob,
}

impl How {
    fn error(self) -> ErrorCode {
        match self {
            How::Config => ErrorCode::Config,
            How::SetJob | How::NewJob => ErrorCode::Job,
        }
    }
}

/// A recorded run: its events, and the configuration and playback a new client starts with (the last good
/// `Configure`, `Reload` or job change changes them for later clients too).
pub struct Recorded {
    events: Vec<FirmwareEvent>,
    program: Option<Program>,
    current: Mutex<Current>,
}

impl Recorded {
    pub fn new(
        events: Vec<FirmwareEvent>,
        program: Option<Program>,
        request: Request,
        playback: Playback,
    ) -> Recorded {
        Recorded {
            events,
            program,
            current: Mutex::new(Current { request, playback }),
        }
    }

    fn current(&self) -> MutexGuard<'_, Current> {
        // A panicked holder leaves a whole value; reading on is better than a second panic.
        self.current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Answers a message that changes the setup; `playback` is the client's.
    fn change(&self, message: &ClientMessage, playback: &mut Playback) -> Vec<ServerMessage> {
        match message {
            ClientMessage::Configure { .. } | ClientMessage::Reload => {
                self.reconfigure(message, playback)
            }
            ClientMessage::SetJob { job } => self.set_job(job, playback),
            ClientMessage::NewJob => self.new_job(playback),
            ClientMessage::SaveJob { name } => self.save_job(name, playback),
            // invariant: the session passes only the messages above.
            _ => Vec::new(),
        }
    }

    /// `Configure` or `Reload`: reads the files again; if all are valid, `playback` starts over paused at 0 with the
    /// same speed (`Hello`, `Reset`, the whole grid, `State`), else `Error config` and nothing changes.
    fn reconfigure(&self, message: &ClientMessage, playback: &mut Playback) -> Vec<ServerMessage> {
        let mut current = self.current();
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
        self.apply(&mut current, request, How::Config, playback)
    }

    /// `SetJob`: checks the values, then restarts the run, or sends `Job` when only `confirm` changed.
    fn set_job(&self, values: &JobValues, playback: &mut Playback) -> Vec<ServerMessage> {
        if let Err(error) = values.validate() {
            return vec![ServerMessage::Error {
                code: ErrorCode::Job,
                text: error.to_string(),
            }];
        }
        let mut current = self.current();
        let mut request = current.request.clone();
        // The command line's stock (`--stock`, `--no-stock`) outranks the job's, so an edit of it cannot take effect.
        if (request.stock.is_some() || request.no_stock)
            && values.stock != playback.job().values.stock
        {
            return vec![bad_job(
                "the stock comes from --stock or --no-stock on the command line; start the server without it to \
                 edit the block"
                    .to_owned(),
            )];
        }
        request.job = Some(values.clone());
        self.apply(&mut current, request, How::SetJob, playback)
    }

    /// `NewJob`: the job of the current files, unsaved, with `confirm` on.
    fn new_job(&self, playback: &mut Playback) -> Vec<ServerMessage> {
        let mut current = self.current();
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
        self.apply(&mut current, request, How::NewJob, playback)
    }

    /// `SaveJob`: writes the values in force as `jobs/<name>.toml`; the job then has that name and is not dirty.
    fn save_job(&self, name: &str, playback: &mut Playback) -> Vec<ServerMessage> {
        let mut current = self.current();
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
    fn apply(
        &self,
        current: &mut Current,
        mut request: Request,
        how: How,
        playback: &mut Playback,
    ) -> Vec<ServerMessage> {
        let loaded = Setup::load(&request).and_then(|setup| {
            let fresh = setup.recorded(&self.events, self.program.as_ref())?;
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
        if how == How::SetJob && only_confirm_differs(&playback.job().values, &setup.values) {
            let (job, jobs) = (fresh.job().clone(), setup.hello.available.jobs.clone());
            playback.set_job(job.clone(), jobs.clone());
            return vec![ServerMessage::Job { job, jobs }];
        }
        drop(fresh.handle(&ClientMessage::Speed {
            factor: playback.speed(),
        }));
        let mut out = vec![fresh.hello()];
        out.extend(fresh.program_messages());
        out.extend(fresh.handle(&ClientMessage::Seek { at_ns: 0 }));
        *playback = fresh;
        out
    }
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
fn choose(
    request: &mut Request,
    [machine, tools, material]: [&Option<String>; 3],
    job: Option<&str>,
) -> Result<(), String> {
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
    Ok(())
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

/// `SaveJob` of a live run: the job it started with, under a name.
fn save_live(setup: &Mutex<Setup>, name: &str, playback: &mut Playback) -> Vec<ServerMessage> {
    let mut setup = setup
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match save(&setup.dir, name, &setup.values.clone(), playback) {
        Err(text) => vec![ServerMessage::Error {
            code: ErrorCode::Save,
            text,
        }],
        Ok(message) => {
            if let ServerMessage::Job { job, jobs } = &message {
                setup.hello.job = job.clone();
                setup.hello.config.job.clone_from(&job.name);
                setup.hello.available.jobs.clone_from(jobs);
                setup.saved = Some(setup.values.clone());
            }
            vec![message]
        }
    }
}

/// Plays a recorded run to one client; returns when it leaves, a write fails or `stop` is set.
pub fn recorded(mut conn: Conn, source: &Recorded, stop: &AtomicBool) -> std::io::Result<()> {
    let mut playback = source.current().playback.clone();
    conn.send(&[playback.hello()])?;
    conn.send(&playback.program_messages())?;
    conn.send(&playback.begin())?;
    let mut last = Instant::now();
    let mut next = last + TICK;
    while !stop.load(Ordering::Relaxed) {
        let wait = if playback.wants_immediate() {
            Duration::ZERO
        } else {
            next.saturating_duration_since(Instant::now())
        };
        match conn.inbox.recv_timeout(wait) {
            Ok(Inbound::Message(
                message @ (ClientMessage::Configure { .. }
                | ClientMessage::Reload
                | ClientMessage::SetJob { .. }
                | ClientMessage::NewJob
                | ClientMessage::SaveJob { .. }),
            )) => {
                let out = source.change(&message, &mut playback);
                conn.send(&out)?;
            }
            Ok(Inbound::Message(message)) => conn.send(&playback.handle(&message))?,
            Ok(Inbound::Bad(text)) => conn.send(&[bad_message(text)])?,
            Ok(Inbound::BadJob(text)) => conn.send(&[bad_job(text)])?,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
        let now = Instant::now();
        if playback.wants_immediate() || now >= next {
            let wall = now.duration_since(last);
            last = now;
            next = now + TICK;
            // A wall delta of this tick is far below 2^64 ns.
            let nanos = u64::try_from(wall.as_nanos()).unwrap_or(u64::MAX);
            conn.send(&playback.advance(Ns(nanos)))?;
        }
    }
    Ok(())
}

/// Follows a live run for one client: the path so far, then what the firmware does.
pub fn live(
    mut conn: Conn,
    mut playback: Playback,
    source: &Live,
    setup: &Mutex<Setup>,
    stop: &AtomicBool,
) -> std::io::Result<()> {
    conn.send(&[playback.hello()])?;
    conn.send(&playback.program_messages())?;
    let history = source.since(0);
    let mut taken = history.events.len();
    // A late client: `Reset`, the stock so far as one whole grid and a running tool change; the path so far follows.
    conn.send(&playback.late_join(&history.events))?;
    conn.send(&playback.begin())?;
    let mut ended = false;
    let mut update = history;
    while !stop.load(Ordering::Relaxed) {
        let fed = playback
            .push(&update.events)
            .map_err(std::io::Error::other)?;
        conn.send(&fed)?;
        if update.ended && !ended {
            ended = true;
            conn.send(&playback.end_live())?;
        }
        if let Some(text) = update.failed.take() {
            conn.send(&[ServerMessage::Error {
                code: ErrorCode::Failed,
                text,
            }])?;
            return Ok(());
        }
        match conn.inbox.recv_timeout(LIVE_POLL) {
            Ok(Inbound::Message(ClientMessage::SaveJob { name })) => {
                conn.send(&save_live(setup, &name, &mut playback))?;
            }
            Ok(Inbound::Message(message)) => conn.send(&playback.handle(&message))?,
            Ok(Inbound::Bad(text)) => conn.send(&[bad_message(text)])?,
            Ok(Inbound::BadJob(text)) => conn.send(&[bad_job(text)])?,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
        update = source.since(taken);
        taken += update.events.len();
    }
    Ok(())
}
