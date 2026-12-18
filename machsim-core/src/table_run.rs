//! The tool going into the table: a mill's events checked against its table top (spec mr92 part B).
//!
//! The tip is the machine Z minus the current tool's gauge length (spec n030). One warning per episode: the first step
//! that puts the tip more than [`TOLERANCE`] below the table top while X and Y are over the table starts it, a step
//! that leaves it (back at or above the top, or off the table) ends it. The run goes on and the stock is cut as before.
//! Pure: the state follows the events and nothing else.

use crate::cut::ToolTable;
use crate::table::Table;
use crate::{FirmwareEvent, Machine, MachineState, Mm, Ns, ToolNumber};

/// The tip must be this far (mm) below the table top to count.
pub const TOLERANCE: f64 = 0.001;

/// One `tool_in_table` warning: where and when the tip went below the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableWarning {
    /// The step that started the episode.
    pub at: Ns,
    /// X there.
    pub x: Mm,
    /// Y there.
    pub y: Mm,
    /// Machine Z of the tip there.
    pub tip_z: Mm,
    /// Machine Z of the table top.
    pub top_z: Mm,
}

/// A number with at most three decimals and no trailing zeros.
fn number(value: f64) -> String {
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.to_owned()
}

impl TableWarning {
    /// How far the tip is below the table top (mm).
    #[must_use]
    pub fn depth(&self) -> Mm {
        Mm(self.top_z.0 - self.tip_z.0)
    }

    /// The text for people.
    #[must_use]
    pub fn text(&self) -> String {
        format!(
            "Tool in the table at X {} Y {}: tip Z {} is {} mm below the table top {}",
            number(self.x.0),
            number(self.y.0),
            number(self.tip_z.0),
            number(self.depth().0),
            number(self.top_z.0),
        )
    }
}

/// A mill running the events of one run over its table.
#[derive(Clone, Debug)]
pub struct TableRun {
    table: Table,
    top: f64,
    per_mm: [f64; 3],
    state: MachineState,
    tools: ToolTable,
    inside: bool,
    warnings: Vec<TableWarning>,
}

impl TableRun {
    /// The check of `machine` with the tools of `tools` and `start` in the spindle; `None` for a laser (its bed has no top).
    #[must_use]
    pub fn new(machine: &Machine, tools: ToolTable, start: Option<ToolNumber>) -> Option<TableRun> {
        let table = machine.table();
        let top = table.top_z?.0;
        let per_mm = [0_u8, 1, 2].map(|axis| {
            machine
                .axis(crate::Axis(axis))
                .map_or(1.0, |config| config.steps_per_mm.0)
        });
        Some(TableRun {
            table,
            top,
            per_mm,
            state: MachineState::new(machine).with_tool(start),
            tools,
            inside: false,
            warnings: Vec::new(),
        })
    }

    /// Every warning so far, in the order they arose.
    #[must_use]
    pub fn warnings(&self) -> &[TableWarning] {
        &self.warnings
    }

    /// Takes one event. An event the machine cannot apply is skipped, as the dump does.
    pub fn apply(&mut self, event: &FirmwareEvent) {
        if self.state.apply(event).is_err() {
            return;
        }
        let FirmwareEvent::Step { at, .. } = *event else {
            return;
        };
        let steps = self.state.steps();
        let at_mm = |axis: usize| {
            // Step counts are far below 2^53.
            #[allow(clippy::cast_precision_loss)]
            let steps = steps.get(axis).map_or(0.0, |steps| steps.0 as f64);
            steps / self.per_mm[axis]
        };
        let (x, y, z) = (at_mm(0), at_mm(1), at_mm(2));
        let tip = z - self.tools.gauge_length(self.state.tool()).0;
        let below = tip < self.top - TOLERANCE && self.table.covers(x, y);
        if below && !self.inside {
            self.warnings.push(TableWarning {
                at,
                x: Mm(x),
                y: Mm(y),
                tip_z: Mm(tip),
                top_z: Mm(self.top),
            });
        }
        self.inside = below;
    }
}
