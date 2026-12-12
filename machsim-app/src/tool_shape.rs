//! The tool as the scene knows it: its shape and the solids of its outline, from the server's tool table and the
//! current tool number.

use bevy::prelude::Resource;
use machsim_core::stock::{Tool, ToolKind};
use machsim_core::{Mm, ToolNumber};

use crate::model::Sim;

/// Length of the straight shank above the tip shape, in mm.
pub const SHANK: f32 = 40.0;

/// A solid along the tool axis (Z up, the tip at the origin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Solid {
    /// A cylinder.
    Cylinder {
        /// Radius.
        radius: f32,
        /// Length along Z.
        height: f32,
    },
    /// A sphere.
    Sphere {
        /// Radius.
        radius: f32,
    },
    /// A cone with its apex pointing down.
    Cone {
        /// Radius of the base (at the top).
        radius: f32,
        /// Length along Z.
        height: f32,
    },
}

/// A solid and the Z of its centre above the tip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// The solid.
    pub solid: Solid,
    /// Centre height above the tip.
    pub centre_z: f32,
}

/// What the tool table says beyond the cutting shape: only drawn, never simulated.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ToolDetail {
    /// Number of flutes.
    pub flutes: Option<u32>,
    /// Cutting length.
    pub length: Option<Mm>,
    /// From the spindle's gauge line to the tip: the tool hangs this far below the head (spec n030).
    pub gauge_length: Mm,
}

/// The tool the scene shows now, and its drawn details.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct ShownTool(pub Tool, pub ToolDetail);

impl Default for ShownTool {
    fn default() -> Self {
        ShownTool(Tool::default_flat(), ToolDetail::default())
    }
}

/// The flutes and cutting length of `number` in `Hello.tools`; none for a number without an entry.
#[must_use]
pub fn detail_of(sim: &Sim, number: u32) -> ToolDetail {
    sim.info
        .as_ref()
        .and_then(|info| {
            info.tools
                .iter()
                .find(|entry| entry.number == ToolNumber(number))
        })
        .map_or_else(ToolDetail::default, |entry| ToolDetail {
            flutes: entry.flutes,
            length: entry.length,
            gauge_length: entry.gauge_length,
        })
}

/// The current tool's details (see [`detail_of`]).
#[must_use]
pub fn current_detail(sim: &Sim) -> ToolDetail {
    sim.tool
        .map_or_else(ToolDetail::default, |number| detail_of(sim, number))
}

/// The tool of the current number in `Hello.tools`; a number without an entry, or none yet, is the flat 6 mm.
#[must_use]
pub fn current_tool(sim: &Sim) -> Tool {
    sim.tool
        .map_or_else(Tool::default_flat, |number| tool_of(sim, number))
}

/// The tool of `number` in `Hello.tools`; a number without an entry is the flat 6 mm.
#[must_use]
pub fn tool_of(sim: &Sim, number: u32) -> Tool {
    sim.info
        .as_ref()
        .and_then(|info| {
            info.tools
                .iter()
                .find(|entry| entry.number == ToolNumber(number))
        })
        .and_then(machsim_core::stream::ToolInfo::tool)
        .unwrap_or_else(Tool::default_flat)
}

// Tool sizes are a few mm, far inside f32's exact range.
#[allow(clippy::cast_possible_truncation)]
fn f(value: Mm) -> f32 {
    value.0 as f32
}

/// The solids of `tool`: flat = cylinder, ball = hemisphere tip and cylinder, V = cone tip and cylinder.
#[must_use]
pub fn parts(tool: &Tool) -> Vec<Part> {
    let r = f(tool.radius());
    let shank = |from: f32| Part {
        solid: Solid::Cylinder {
            radius: r,
            height: SHANK,
        },
        centre_z: from + SHANK / 2.0,
    };
    match tool.kind() {
        ToolKind::Flat => vec![shank(0.0)],
        ToolKind::Ball => vec![
            Part {
                solid: Solid::Sphere { radius: r },
                centre_z: r,
            },
            shank(r),
        ],
        ToolKind::V => {
            let half = tool.angle().map_or(45.0, |a| a.0 / 2.0);
            let height = f(Mm(tool.radius().0 / half.to_radians().tan()));
            vec![
                Part {
                    solid: Solid::Cone { radius: r, height },
                    centre_z: height / 2.0,
                },
                shank(height),
            ]
        }
    }
}
