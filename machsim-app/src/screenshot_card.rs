//! `--screenshot-card <png>`: waits for a card (No server, Server stopped), presses the `--screenshot-key` keys once,
//! settles, saves one picture and exits.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy::prelude::*;

use crate::controls::{Intent, Intents};
use crate::model::Sim;
use crate::screenshot::picture;
use crate::server_state;

/// Frames to wait after the keys so that the cards are drawn.
const SETTLE_FRAMES: u32 = 30;
/// Wall time to wait as well (a software renderer is slow to start).
const SETTLE_WALL: Duration = Duration::from_secs(5);
/// How long the run waits for a card before it gives up.
const CARD_WITHIN: Duration = Duration::from_secs(60);

/// The state of the picture of a card.
#[derive(Resource)]
pub struct CardShot {
    path: PathBuf,
    keys: Vec<Intent>,
    started: Instant,
    keys_at: Option<Instant>,
    frames: u32,
    requested: Option<u32>,
}

impl CardShot {
    /// A job that writes `path` once a card is shown and `keys` were pressed.
    #[must_use]
    pub fn new(path: PathBuf, keys: Vec<Intent>) -> CardShot {
        CardShot {
            path,
            keys,
            started: Instant::now(),
            keys_at: None,
            frames: 0,
            requested: None,
        }
    }
}

/// Waits for the card, presses the keys, takes the picture.
pub fn drive(
    mut shot: ResMut<CardShot>,
    sim: Res<Sim>,
    mut intents: ResMut<Intents>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(at) = shot.keys_at else {
        // The Starting card passes by; the pictures are of the cards that stay until someone acts.
        if server_state::card(&sim).is_some_and(|card| card != server_state::Card::Starting) {
            shot.keys_at = Some(Instant::now());
            let keys = shot.keys.clone();
            intents.0.extend(keys);
        } else if shot.started.elapsed() > CARD_WITHIN {
            eprintln!("machsim-app: no card was shown within {CARD_WITHIN:?}");
            exit.write(AppExit::error());
        }
        return;
    };
    shot.frames += 1;
    if shot.frames < SETTLE_FRAMES || at.elapsed() < SETTLE_WALL {
        return;
    }
    let (path, mut requested) = (shot.path.clone(), shot.requested);
    // `picture` keeps its own progress in a `ScreenshotJob`; the card job only needs the same two-step handshake.
    let mut job = crate::screenshot::ScreenshotJob::new(path, None);
    job.set_requested(requested.take());
    picture(&mut job, &mut commands, &mut exit);
    shot.requested = job.requested();
}
