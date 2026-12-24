//! The components and resources of the scene: its moving parts, the stock geometry and the channels to the link.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender};

use bevy::prelude::*;
use machsim_core::stock::CellRect;
use machsim_core::stream::ClientMessage;

use crate::machine_shape::MachineShape;
use crate::net::NetEvent;
use crate::stock_mesh::{SideMesh, TopMesh};

/// The base and table; never moves.
#[derive(Component)]
pub struct Base;
/// The bridge: moves with Y.
#[derive(Component)]
pub struct Bridge;
/// The carriage on the bridge: moves with X.
#[derive(Component)]
pub struct Carriage;
/// The spindle head on the carriage: moves with Z.
#[derive(Component)]
pub struct Head;
/// The tool on the head; its origin is the tool tip. It turns about Z while the spindle runs, with the collet and the
/// nut drawn on it.
#[derive(Component)]
pub struct Tool;

/// Whether the machine frame (gantry, carriage, Z plate and spindle body) is drawn; off by default (issue 32, `M`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameShown(pub bool);

/// The stock block on the table, in machine coordinates (its meshes are children; hidden without a stock).
#[derive(Component)]
pub struct StockBlock;

/// The stock's mesh data as the scene keeps it; `visuals` copies it into Bevy meshes when `revision` changes.
#[derive(Resource, Default, Debug)]
pub struct StockGeometry {
    /// The top surface.
    pub top: Option<TopMesh>,
    /// The sides and the bottom.
    pub sides: Option<SideMesh>,
    /// Raised whenever the data changes.
    pub revision: u64,
    /// Raised whenever the top mesh is built anew (a new grid): its chunks are made anew too.
    pub generation: u64,
    /// The top vertices written by the last change (positions, colours or normals).
    pub last_written: CellRect,
}

/// Where the moving parts are, in scene coordinates (mm), for a tool position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The bridge moves with Y.
    pub bridge: Vec3,
    /// The carriage rides on the bridge and moves with X.
    pub carriage: Vec3,
    /// The spindle head rides on the carriage and moves with Z.
    pub head: Vec3,
    /// The tool tip: the tool hangs on the head and its origin is the tip.
    pub tool_tip: Vec3,
}

/// The parts for a machine position (Z up, one unit is 1 mm); the base never moves.
#[must_use]
pub fn placement(position: Vec3) -> Placement {
    Placement {
        bridge: Vec3::new(0.0, position.y, 0.0),
        carriage: Vec3::new(position.x, position.y, 0.0),
        head: position,
        tool_tip: position,
    }
}

/// Events from the link, to be folded into [`crate::model::Sim`].
#[derive(Resource)]
pub struct Inbox(pub Mutex<Receiver<NetEvent>>);

/// Controls to the server.
#[derive(Resource)]
pub struct Outbox(pub Sender<ClientMessage>);

/// What egui says about the pointer and keyboard, set by the UI each frame.
#[derive(Resource, Default, Debug)]
pub struct UiHover {
    /// The pointer is over a panel or a widget uses it.
    pub pointer: bool,
    /// A text field has the keyboard.
    pub keyboard: bool,
}

/// The part of the window between the panels, in physical pixels (position, size); the 3D view draws only there.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct ViewRect(pub Option<(UVec2, UVec2)>);

/// Width over height of the 3D viewport.
#[derive(Resource, Debug)]
pub struct ViewAspect(pub f32);

/// The corners of the travel box in mm, once `Hello` has said them.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct TravelBox(pub Option<(Vec3, Vec3)>);

/// The machine's parts for the current `Hello`; `visuals` draws them.
#[derive(Resource, Default, Debug)]
pub struct Machine(pub Option<MachineShape>);

/// The camera entity the orbit camera drives.
#[derive(Component)]
pub struct MainCamera;
