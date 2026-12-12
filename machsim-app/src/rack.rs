//! The tool magazine in the scene: one slot entity per magazine slot at the rack position, marked while its change runs.

use bevy::prelude::*;
use machsim_core::ToolNumber;
use machsim_core::stock::Tool;

use crate::model::Sim;
use crate::tool_shape::{ToolDetail, detail_of, tool_of};

/// One magazine slot; its origin is the tool tip of the tool it holds. `visuals` draws its tool.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct RackSlot {
    /// The slot number.
    pub slot: u32,
    /// The tool in it.
    pub tool: ToolNumber,
    /// That tool's shape from `Hello.tools`.
    pub shape: Tool,
    /// That tool's flutes and cutting length.
    pub detail: ToolDetail,
    /// The machine waits for a change to this slot's tool.
    pub highlighted: bool,
}

// Rack positions are a few hundred mm, far inside f32's exact range.
#[allow(clippy::cast_possible_truncation)]
fn at(position: [machsim_core::Mm; 3]) -> Vec3 {
    Vec3::new(
        position[0].0 as f32,
        position[1].0 as f32,
        position[2].0 as f32,
    )
}

/// Every new `Hello` replaces the slots: one per magazine slot, none for a manual changer.
pub fn sync_rack(
    mut commands: Commands,
    sim: Res<Sim>,
    slots: Query<Entity, With<RackSlot>>,
    mut seen: Local<u32>,
) {
    if *seen == sim.hello_serial {
        return;
    }
    *seen = sim.hello_serial;
    for entity in &slots {
        commands.entity(entity).despawn();
    }
    let Some(info) = &sim.info else { return };
    let Some(rack) = info.changer.rack else {
        return;
    };
    for slot in &info.changer.slots {
        commands.spawn((
            RackSlot {
                slot: slot.slot,
                tool: slot.tool,
                shape: tool_of(sim.as_ref(), slot.tool.0),
                detail: detail_of(sim.as_ref(), slot.tool.0),
                highlighted: false,
            },
            Transform::from_translation(at(rack.slot_position(slot.slot))),
            Visibility::default(),
        ));
    }
}

/// The slot of the running change is highlighted, every other one not.
pub fn highlight_rack(sim: Res<Sim>, mut slots: Query<&mut RackSlot>) {
    let wanted = sim.change.and_then(|change| change.slot);
    for mut slot in &mut slots {
        let highlighted = wanted == Some(slot.slot);
        if slot.highlighted != highlighted {
            slot.highlighted = highlighted;
        }
    }
}
