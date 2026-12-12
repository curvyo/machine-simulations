//! `--screenshot <png>`: plays the run at full speed to its end (or seeks to `--screenshot-at`), saves one picture
//! and exits.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use machsim_core::Ns;
use machsim_core::stream::{ClientMessage, Control, SpeedFactor};

use crate::model::{Connection, Sim};
use crate::scene::Outbox;

/// Frames to wait after the end so that the last positions are drawn.
const SETTLE_FRAMES: u32 = 30;
/// Wall time to wait as well: a software renderer (lavapipe) compiles the mesh pipelines over seconds while frames
/// keep coming, and a picture taken earlier misses the machine and the stock.
const SETTLE_WALL: std::time::Duration = std::time::Duration::from_secs(5);
/// How long a screenshot run waits for a server to answer before it gives up.
pub const NO_SERVER_AFTER: std::time::Duration = std::time::Duration::from_secs(5);
/// Frames to wait for the file after asking for the picture.
const WRITE_FRAMES: u32 = 600;

/// The state of the screenshot run.
#[derive(Resource)]
pub struct ScreenshotJob {
    /// Where the PNG goes.
    pub path: PathBuf,
    /// Seek here instead of playing to the end.
    pub at: Option<Ns>,
    /// Give up when no server has answered within this time.
    pub no_server_after: std::time::Duration,
    started: bool,
    settled: u32,
    ready_since: Option<std::time::Instant>,
    requested: Option<u32>,
    waiting_since: Option<std::time::Instant>,
}

impl ScreenshotJob {
    /// A job that writes `path` at the end of the run, or at `at`.
    #[must_use]
    pub fn new(path: PathBuf, at: Option<Ns>) -> Self {
        ScreenshotJob {
            path,
            at,
            no_server_after: NO_SERVER_AFTER,
            waiting_since: None,
            started: false,
            settled: 0,
            ready_since: None,
            requested: None,
        }
    }
}

/// Starts the run, waits for its end, takes the picture, ends the app.
pub fn drive(
    mut job: ResMut<ScreenshotJob>,
    sim: Res<Sim>,
    outbox: Res<Outbox>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    if sim.info.is_none() && !matches!(sim.connection, Connection::Connected) {
        let since = *job
            .waiting_since
            .get_or_insert_with(std::time::Instant::now);
        if since.elapsed() >= job.no_server_after {
            if job.started {
                eprintln!(
                    "machsim-app: the server at {} went away",
                    sim.socket.display()
                );
            } else {
                eprintln!("machsim-app: no server at {}", sim.socket.display());
            }
            exit.write(AppExit::error());
            return;
        }
    } else {
        job.waiting_since = None;
    }
    if job.started && !matches!(sim.connection, Connection::Connected) {
        eprintln!(
            "machsim-app: the server at {} went away",
            sim.socket.display()
        );
        exit.write(AppExit::error());
        return;
    }
    if !job.started {
        if sim.info.is_some() {
            job.started = true;
            if let Some(at) = job.at
                && sim.supports(Control::Seek)
            {
                drop(outbox.0.send(ClientMessage::Seek {
                    at_ns: i64::try_from(at.0).unwrap_or(i64::MAX),
                }));
            } else if sim.supports(Control::Play) {
                drop(outbox.0.send(ClientMessage::Speed {
                    factor: SpeedFactor::Max,
                }));
                drop(outbox.0.send(ClientMessage::Play));
            }
        }
        return;
    }
    let ready = match job.at {
        Some(at) => sim.at >= at,
        None => sim.ended,
    };
    if !ready {
        return;
    }
    job.settled += 1;
    let since = *job.ready_since.get_or_insert_with(std::time::Instant::now);
    if job.settled < SETTLE_FRAMES || since.elapsed() < SETTLE_WALL {
        return;
    }
    match job.requested {
        None => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(job.path.clone()));
            job.requested = Some(0);
        }
        Some(waited) => {
            if job.path.metadata().is_ok_and(|meta| meta.len() > 0) {
                exit.write(AppExit::Success);
            } else if waited > WRITE_FRAMES {
                eprintln!(
                    "machsim-app: the screenshot {} was not written",
                    job.path.display()
                );
                exit.write(AppExit::error());
            } else {
                job.requested = Some(waited + 1);
            }
        }
    }
}
