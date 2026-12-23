//! The preview of spec a9j7: while the Tools tab is shown and the run is not moving, the spindle's tool is the selected tool
//! of the library, with the values typed so far. What is drawn is what the run draws (`ShownTool`), so there is one cutter.

use bevy::math::Vec3;
use bevy::prelude::{Res, ResMut, Resource};
use machsim_core::Mm;
use machsim_core::stream::{Source, ToolInfo};

use crate::left_column::{LeftColumn, LeftTab};
use crate::model::{Connection, Sim};
use crate::tool_shape::ToolDetail;
use crate::tools_edit::ToolsUi;

/// The tool the 3D view previews, if any.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct ToolPreview(pub Option<ToolInfo>);

/// Whether the run stands still: a recorded run that is not playing, a live run in Setup or Ended, a server without a run.
#[must_use]
pub fn at_rest(sim: &Sim) -> bool {
    let (Connection::Connected, Some(info)) = (&sim.connection, &sim.info) else {
        return false;
    };
    if sim.hold.is_some() {
        return false;
    }
    match info.source {
        Source::Recorded => !sim.playing,
        Source::Live => matches!(
            sim.live,
            Some(machsim_core::stream::LiveState::Setup | machsim_core::stream::LiveState::Ended)
        ),
        Source::None => true,
    }
}

/// The tool to preview now.
#[must_use]
pub fn previewed(sim: &Sim, ui: &ToolsUi, column: &LeftColumn) -> Option<ToolInfo> {
    if !column.shows(sim, LeftTab::Tools) || !at_rest(sim) {
        return None;
    }
    ui.previewed(sim).filter(|tool| tool.tool().is_some())
}

/// The drawn details of a previewed tool.
#[must_use]
pub fn detail_of(tool: &ToolInfo) -> ToolDetail {
    ToolDetail {
        flutes: tool.flutes,
        length: tool.length,
        gauge_length: tool.gauge_length,
    }
}

/// The text of the chip over the previewed cutter.
#[must_use]
pub fn chip_text(tool: &ToolInfo) -> String {
    format!("Preview T{}", tool.number.0)
}

/// The tip of a previewed tool when the spindle's gauge line is at `position` (mm): the gauge length below it.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn tip(position: Vec3, tool: &ToolInfo) -> Vec3 {
    let Mm(gauge) = tool.gauge_length;
    position - Vec3::new(0.0, 0.0, gauge as f32)
}

/// Keeps [`ToolPreview`] up to date.
pub fn update(
    sim: Res<Sim>,
    ui: Res<ToolsUi>,
    column: Res<LeftColumn>,
    mut preview: ResMut<ToolPreview>,
) {
    let wanted = previewed(&sim, &ui, &column);
    if preview.0 != wanted {
        preview.0 = wanted;
    }
}
