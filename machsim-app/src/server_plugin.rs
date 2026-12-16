//! Connects the server the app started to Bevy: the keys, the link's socket, the note the panels read, the log drawer.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use bevy::prelude::*;

use crate::controls::{Intent, Intents};
use crate::model::{Connection, Sim};
use crate::net::Target;
use crate::scene::apply_intents;
use crate::server_host::Host;
use crate::server_state::{self, Card, ServerNote};
use crate::start_plugin::LastOpen;

/// How often the link looks for a server the app started: it is expected within a moment.
pub const OWNED_RETRY: Duration = Duration::from_millis(50);

/// The server the app starts or has started, shared with `run` so that it is stopped after the window closed.
#[derive(Resource, Clone)]
pub struct ServerHost(pub Arc<Mutex<Host>>);

impl ServerHost {
    /// The host, also when a panic poisoned the lock.
    pub fn lock(&self) -> MutexGuard<'_, Host> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The link's target, so that Start server can point the link at the new socket.
#[derive(Resource, Clone)]
pub struct LinkTarget(pub Target);

/// The Server log drawer.
#[derive(Resource, Default, Debug)]
pub struct LogDrawer {
    /// The drawer is open.
    pub shown: bool,
}

/// Adds the systems that run the owned server.
pub struct ServerPlugin;

impl Plugin for ServerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LogDrawer>().add_systems(
            Update,
            serve_intents
                .before(apply_intents)
                .after(crate::scene_input::keys_to_intents),
        );
    }
}

/// Handles `Shift+L` and `Enter`, keeps the host going and tells the panels what it knows.
pub(crate) fn serve_intents(
    host: Option<Res<ServerHost>>,
    target: Option<Res<LinkTarget>>,
    mut sim: ResMut<Sim>,
    mut intents: ResMut<Intents>,
    mut drawer: ResMut<LogDrawer>,
    mut last: Option<ResMut<LastOpen>>,
    mut reported: Local<bool>,
) {
    let mine = |intent: &Intent| matches!(intent, Intent::ToggleLog | Intent::ServerPrimary);
    let asked: Vec<Intent> = intents.0.iter().copied().filter(mine).collect();
    intents.0.retain(|intent| !mine(intent));
    // The note first: a key that came with the very first frame must see what the host is.
    sync(host.as_deref(), &mut sim);
    report_format_message(&sim, &mut reported);
    for intent in asked {
        match intent {
            Intent::ToggleLog => drawer.shown = !drawer.shown,
            Intent::ServerPrimary => {
                let restarted = primary(host.as_deref(), target.as_deref(), &mut sim);
                // An idle server that comes back is asked for the setup it had.
                if let (true, Some(last)) = (restarted, last.as_mut()) {
                    last.resend = last.message.is_some();
                }
            }
            _ => {}
        }
    }
}

/// Lets the host take its output and notice its end, and copies what it knows into `Sim`.
fn sync(host: Option<&ServerHost>, sim: &mut Sim) {
    let Some(host) = host else { return };
    let mut host = host.lock();
    // A `Hello` of another format version is an answer too: the server is there, the app cannot read it.
    host.poll(matches!(
        sim.connection,
        Connection::Connected | Connection::Unsupported { .. }
    ));
    if sim.server != host.note {
        sim.server = host.note.clone();
    }
    // The binary is named only for a server the app started.
    let bin = host.note.started().then(|| host.bin());
    if sim.server_bin.as_deref() != bin {
        sim.server_bin = bin.map(Path::to_path_buf);
    }
}

/// Writes the format message (with the server binary's path) to stderr once, besides the window: the window is not
/// where a script or a terminal user looks.
fn report_format_message(sim: &Sim, reported: &mut bool) {
    let unsupported = matches!(sim.connection, Connection::Unsupported { .. });
    if unsupported && !*reported {
        eprintln!("machsim-app: {}", crate::readout::status(sim));
    }
    *reported = unsupported;
}

/// Start server on the No server card, Restart server on the Server stopped card; true when it restarted a server.
fn primary(host: Option<&ServerHost>, target: Option<&LinkTarget>, sim: &mut Sim) -> bool {
    let (Some(host), Some(card)) = (host, server_state::card(sim)) else {
        return false;
    };
    let mut host = host.lock();
    let restart = matches!(card, Card::Stopped { .. });
    match card {
        Card::NoServer { can_start: true } => host.start(),
        Card::Stopped { .. } => host.restart(),
        Card::NoServer { can_start: false } | Card::Starting => return false,
    }
    sim.server = host.note.clone();
    if matches!(host.note, ServerNote::Missing(_)) {
        // Nothing started: the link keeps looking where it looked.
        return false;
    }
    let socket = host.socket();
    sim.socket.clone_from(&socket);
    if let Some(target) = target {
        let mut config = target
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        config.socket = socket;
        config.retry = OWNED_RETRY;
    }
    restart
}

/// How often the watcher looks at the SIGTERM flag.
const SIGTERM_POLL: Duration = Duration::from_millis(50);

/// Makes SIGTERM stop the server and remove its private folder before the app ends (Bevy's own handler covers SIGINT
/// and ends the app through its normal exit, which does the same).
pub fn stop_server_on_sigterm(host: Arc<Mutex<Host>>) {
    let flag = Arc::new(AtomicBool::new(false));
    if signal_hook::flag::register(signal_hook::consts::SIGTERM, Arc::clone(&flag)).is_err() {
        return;
    }
    std::thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            std::thread::sleep(SIGTERM_POLL);
        }
        ServerHost(host).lock().shutdown();
        // 128 + SIGTERM, as a process the signal ended.
        std::process::exit(143);
    });
}
