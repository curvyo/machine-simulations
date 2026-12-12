//! `--screenshot <png>`: plays the run at full speed to its end (or seeks to `--screenshot-at`), saves one picture
//! and exits.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use machsim_core::Ns;
use machsim_core::stream::{ClientMessage, Control, SpeedFactor};

use crate::model::Sim;
use crate::scene::Outbox;

/// Frames to wait after the end so that the last positions are drawn.
const SETTLE_FRAMES: u32 = 30;
/// Frames to wait for the file after asking for the picture.
const WRITE_FRAMES: u32 = 600;

/// The state of the screenshot run.
#[derive(Resource)]
pub struct ScreenshotJob {
    /// Where the PNG goes.
    pub path: PathBuf,
    /// Seek here instead of playing to the end.
    pub at: Option<Ns>,
    started: bool,
    settled: u32,
    requested: Option<u32>,
}

impl ScreenshotJob {
    /// A job that writes `path` at the end of the run, or at `at`.
    #[must_use]
    pub fn new(path: PathBuf, at: Option<Ns>) -> Self {
        ScreenshotJob {
            path,
            at,
            started: false,
            settled: 0,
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
    if job.settled < SETTLE_FRAMES {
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
