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
pub mod controls;
pub mod cutter;
pub mod framing;
pub mod gcode_panel;
pub mod job_edit;
pub mod job_panel;
pub mod left_column;
pub mod machine_shape;
pub mod model;
mod model_types;
pub mod net;
pub mod pad_edit;
pub mod pad_field;
pub mod pad_pick;
pub mod pads;
pub mod rack;
pub mod readout;
pub mod scene;
mod scene_input;
pub mod screenshot;
mod screenshot_steps;
pub mod setup_panel;
pub mod stock;
pub mod stock_draw;
pub mod stock_edit;
pub mod stock_mesh;
pub mod stock_pick;
pub mod tool_pick;
pub mod tool_shape;
pub mod trail;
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

/// What `machsim-app` was asked to do.
pub struct AppConfig {
    /// The server's socket.
    pub socket: PathBuf,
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
    let link = net::spawn(net::NetConfig {
        socket: config.socket.clone(),
        retry: RETRY,
    });
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Machine Simulations".to_owned(),
            resolution: config.window.unwrap_or((1280, 800)).into(),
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
    .insert_resource(Sim::new(config.socket))
    .insert_resource(Inbox(Mutex::new(link.events)))
    .insert_resource(Outbox(link.controls))
    .insert_resource(LinkGuard(link.guard))
    .add_plugins((ScenePlugin, visuals::VisualsPlugin))
    .add_systems(EguiPrimaryContextPass, ui::draw);
    if let Some(path) = config.screenshot {
        let mut job = screenshot::ScreenshotJob::new(path, config.screenshot_at);
        job.keys = config.screenshot_keys;
        job.steps = config.screenshot_steps;
        job.line = config.screenshot_line;
        app.insert_resource(job)
            .add_systems(Update, screenshot::drive);
    }
    app.run()
}
