//! The 3D view of the machine state stream: a Bevy scene with egui controls, a client of `machsim-server`.
//!
//! The scene logic (`scene`, `model`, `camera`, `controls`, `cutter`, `framing`, `gcode_panel`, `machine_shape`, `pads`, `rack`, `readout`,
//! `setup_panel`, `stock`, `stock_mesh`, `tool_shape`, and the job editing of spec hzak: `job_edit`, `stock_pick`, `stock_edit`; part B: `pad_pick`, `pad_edit`, `pad_field`, `trail`) runs without a window;
//! `visuals`, `stock_draw` and `ui` add what needs one.

// Bevy systems take their parameters (`Res`, `Query`, `Commands`) by value, and some need many of them.
#![allow(
    clippy::needless_pass_by_value,
    clippy::type_complexity,
    clippy::too_many_arguments
)]

pub mod camera;
pub mod cli;
pub mod clock;
pub mod controls;
pub mod cutter;
mod edit_history;
pub mod framing;
pub mod gcode_panel;
pub mod homing_view;
pub mod job_edit;
pub mod job_panel;
pub mod laser_head;
pub mod laser_view;
mod laser_visuals;
pub mod left_column;
pub mod machine_shape;
pub mod model;
mod model_fold;
mod model_types;
pub mod net;
pub mod pad_edit;
pub mod pad_field;
pub mod pad_pick;
pub mod pads;
pub mod rack;
pub mod readout;
pub mod received_panel;
pub mod recent_file;
mod render_idle;
pub mod scene;
mod scene_input;
mod scene_parts;
pub mod screenshot;
mod screenshot_card;
mod screenshot_file;
mod screenshot_ghost;
pub mod screenshot_start;
mod screenshot_steps;
pub mod server_child;
pub mod server_host;
pub mod server_log;
pub mod server_plugin;
pub mod server_state;
pub mod setup_panel;
pub mod setup_save;
pub mod sheet_draw;
pub mod start_data;
pub mod start_machines;
pub mod start_open;
pub mod start_plugin;
pub mod start_recent;
pub mod start_rows;
pub mod start_screen;
pub mod start_switch;
pub mod start_tools;
pub mod stock;
pub mod stock_draw;
pub mod stock_edit;
pub mod stock_mesh;
pub mod stock_pick;
mod stock_systems;
pub mod tool_pick;
pub mod tool_preview;
pub mod tool_shape;
pub mod tools_edit;
pub mod tools_fields;
pub mod trail;
pub mod travel_box;
pub mod ui;
pub mod visuals;

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use bevy::prelude::*;
use bevy_egui::{EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass};

use crate::model::Sim;
use crate::scene::{Inbox, Outbox, ScenePlugin};

/// How often the link looks for the server while it is not there.
const RETRY: Duration = Duration::from_secs(1);

/// Keeps the link thread alive for as long as the app runs.
#[derive(Resource)]
struct LinkGuard(#[allow(dead_code)] net::Guard);

/// Whether and how the app starts a server of its own (spec s9ke).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerMode {
    /// `--socket`: a server the user names; the app only waits for it.
    Attach,
    /// No flag: the default socket is watched, and the No server card offers to start a server.
    Offer {
        /// `--server-bin`.
        server_bin: Option<PathBuf>,
    },
    /// `--serve`: the app starts the server at once, with these flags.
    Serve {
        /// What follows `--`, passed to the server unchanged.
        flags: Vec<String>,
        /// `--server-bin`.
        server_bin: Option<PathBuf>,
    },
}

/// What `machsim-app` was asked to do.
#[derive(Debug)]
pub struct AppConfig {
    /// The server's socket (for an owned server: replaced by its private socket).
    pub socket: PathBuf,
    /// Whether the app starts a server.
    pub server: ServerMode,
    /// Take the picture of the card that is shown (No server, Server stopped) instead of playing a run.
    pub screenshot_card: bool,
    /// The steps of `--screenshot-start`: what a person does on the start screen before the picture.
    pub screenshot_start: Option<Vec<screenshot_start::StartStep>>,
    /// Play the run to its end, save a picture here and exit.
    pub screenshot: Option<PathBuf>,
    /// Take the picture at this simulated time instead of at the end.
    pub screenshot_at: Option<machsim_core::Ns>,
    /// Keys pressed just before the picture.
    pub screenshot_keys: Vec<controls::Intent>,
    /// Job edits made just before the picture (spec hzak).
    pub screenshot_steps: Vec<screenshot::JobStep>,
    /// Play the run to its end, then seek to the start of this program line and take the picture there.
    pub screenshot_line: Option<u32>,
    /// The window's size in pixels; `None`: 1280 x 800 (test tooling, for the pictures of other window sizes).
    pub window: Option<(u32, u32)>,
}

/// `$XDG_RUNTIME_DIR/machsim.sock`, else `/tmp/machsim-<uid>.sock` (the server's default).
#[must_use]
pub fn default_socket() -> PathBuf {
    use std::os::unix::fs::MetadataExt;
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir).join("machsim.sock"),
        _ => {
            let uid = std::fs::metadata("/proc/self").map_or(0, |meta| meta.uid());
            PathBuf::from(format!("/tmp/machsim-{uid}.sock"))
        }
    }
}

/// Opens the window and runs until it is closed (or the screenshot is taken).
pub fn run(config: AppConfig) -> AppExit {
    let (host, socket, retry) = start_server(&config);
    if let Some(host) = &host {
        server_plugin::stop_server_on_sigterm(std::sync::Arc::clone(host));
    }
    let link = net::spawn(net::NetConfig {
        socket: socket.clone(),
        retry,
    });
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Machine Simulations".to_owned(),
            resolution: config.window.unwrap_or((1280, 800)).into(),
            // The start screen's columns have fixed parts and no scrolling across: below this they would be cut off.
            resize_constraints: WindowResizeConstraints {
                min_width: 1100.0,
                min_height: 640.0,
                ..default()
            },
            ..default()
        }),
        ..default()
    }))
    .add_plugins(EguiPlugin::default())
    // `visuals` gives egui its own overlay camera.
    .insert_resource(EguiGlobalSettings {
        auto_create_primary_context: false,
        ..default()
    })
    .insert_resource(initial_sim(socket, host.as_ref()))
    .insert_resource(server_plugin::LinkTarget(std::sync::Arc::clone(
        &link.target,
    )))
    .insert_resource(Inbox(Mutex::new(link.events)))
    .insert_resource(Outbox(link.controls))
    .insert_resource(LinkGuard(link.guard))
    .insert_resource(start_plugin::RecentPath(recent_file::default_path()))
    .add_plugins((
        ScenePlugin,
        visuals::VisualsPlugin,
        laser_visuals::LaserVisualsPlugin,
        sheet_draw::SheetDrawPlugin,
        server_plugin::ServerPlugin,
        start_plugin::StartPlugin,
    ))
    .add_systems(EguiPrimaryContextPass, ui::draw);
    if let Some(host) = &host {
        app.insert_resource(server_plugin::ServerHost(std::sync::Arc::clone(host)));
    }
    if let (Some(path), Some(steps)) = (&config.screenshot, config.screenshot_start.clone()) {
        app.add_plugins(screenshot::RenderIdlePlugin)
            .insert_resource(screenshot_start::StartShot::new(path.clone(), steps))
            .add_systems(
                Update,
                screenshot_start::drive.before(server_plugin::serve_intents),
            );
    } else if let (Some(path), true) = (&config.screenshot, config.screenshot_card) {
        app.add_plugins(screenshot::RenderIdlePlugin)
            .insert_resource(screenshot_card::CardShot::new(
                path.clone(),
                config.screenshot_keys.clone(),
            ))
            .add_systems(Update, screenshot_card::drive);
    } else if let Some(path) = config.screenshot {
        let mut job = screenshot::ScreenshotJob::new(path, config.screenshot_at);
        job.keys = config.screenshot_keys;
        job.steps = config.screenshot_steps;
        job.line = config.screenshot_line;
        app.add_plugins(screenshot::RenderIdlePlugin)
            .insert_resource(job)
            .add_systems(Update, screenshot::drive);
    }
    let exit = app.run();
    // The window is closed: the server the app started stops now, not when the process memory goes.
    if let Some(host) = host {
        server_plugin::ServerHost(host).lock().shutdown();
    }
    exit
}

/// The state before the first frame: what the host already knows, so that no card flashes for a server that is starting.
fn initial_sim(socket: PathBuf, host: Option<&std::sync::Arc<Mutex<server_host::Host>>>) -> Sim {
    let mut sim = Sim::new(socket);
    if let Some(host) = host {
        let host = server_plugin::ServerHost(std::sync::Arc::clone(host));
        let host = host.lock();
        sim.server = host.note.clone();
        sim.server_bin = host.note.started().then(|| host.bin().to_path_buf());
    }
    sim
}

/// Starts the server of `--serve` (and prepares the one of the No server card); the host, the socket the link looks at
/// and how often it looks.
fn start_server(
    config: &AppConfig,
) -> (
    Option<std::sync::Arc<Mutex<server_host::Host>>>,
    PathBuf,
    Duration,
) {
    let (flags, server_bin, now) = match &config.server {
        ServerMode::Attach => return (None, config.socket.clone(), RETRY),
        ServerMode::Offer { server_bin } => (Vec::new(), server_bin, false),
        ServerMode::Serve { flags, server_bin } => (flags.clone(), server_bin, true),
    };
    server_child::remove_stale(
        &[
            std::env::var_os("XDG_RUNTIME_DIR").map_or_else(PathBuf::new, PathBuf::from),
            PathBuf::from("/tmp"),
        ],
        server_child::current_uid(),
        server_child::pid_alive,
    );
    let mut host = server_host::Host::new(server_host::Spec::for_this_process(
        flags,
        server_bin.as_deref(),
    ));
    if !now {
        return (
            Some(std::sync::Arc::new(Mutex::new(host))),
            config.socket.clone(),
            RETRY,
        );
    }
    host.start();
    let socket = host.socket();
    (
        Some(std::sync::Arc::new(Mutex::new(host))),
        socket,
        server_plugin::OWNED_RETRY,
    )
}
