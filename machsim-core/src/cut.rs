//! Firmware events to stock removal: which tool cuts, when it cuts, and the cut vertices along the step path.
//!
//! Positions come from the step counters (never from the firmware's status). Material is removed only while the
//! spindle output is on (Frage d3k4, default A). The tool is the one of the last `ToolChanged`; a number without a
//! table entry, or none yet, is the flat 6 mm end mill. The stock after time t depends only on the events up to t.

use std::collections::BTreeMap;

use crate::stock::{CellRect, Stock, Tool};
use crate::{ApplyError, FirmwareEvent, Machine, MachineState, Mm, StepsPerMm, ToolNumber};

/// Slack (mm) of the vertex spacing test, far below one step.
const SPACING_SLACK: f64 = 1e-9;
/// The path may leave the chord from the last vertex by this fraction of the cell before a vertex is set (Proposal).
const DEVIATION_PER_CELL: f64 = 1.0 / 100.0;

/// What a tool library says about a tool beyond its shape; shown, never simulated.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolDetails {
    /// The tool's name.
    pub name: String,
    /// Number of cutting edges.
    pub flutes: Option<u32>,
    /// Cutting length.
    pub length: Option<Mm>,
    /// From the spindle's gauge line to the tool tip; the tip is at machine Z minus this (spec n030).
    pub gauge_length: Mm,
}

/// Tool numbers to tools; a number without an entry is [`Tool::default_flat`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolTable {
    entries: BTreeMap<ToolNumber, Tool>,
    details: BTreeMap<ToolNumber, ToolDetails>,
}

impl ToolTable {
    /// An empty table: every number is the default flat 6 mm.
    #[must_use]
    pub fn new() -> ToolTable {
        ToolTable::default()
    }

    /// Sets the tool of `number` without details (a `--tool` flag); returns the one it replaces.
    pub fn insert(&mut self, number: ToolNumber, tool: Tool) -> Option<Tool> {
        self.details.remove(&number);
        self.entries.insert(number, tool)
    }

    /// Sets the tool of `number` with its library details; returns the one it replaces.
    pub fn insert_described(
        &mut self,
        number: ToolNumber,
        tool: Tool,
        details: ToolDetails,
    ) -> Option<Tool> {
        self.details.insert(number, details);
        self.entries.insert(number, tool)
    }

    /// Whether `number` has an entry.
    #[must_use]
    pub fn contains(&self, number: ToolNumber) -> bool {
        self.entries.contains_key(&number)
    }

    /// The library details of `number`, if it came from a library.
    #[must_use]
    pub fn details(&self, number: ToolNumber) -> Option<&ToolDetails> {
        self.details.get(&number)
    }

    /// The gauge length of the tool with this number; 0 for none yet, a number without an entry and a tool without one.
    #[must_use]
    pub fn gauge_length(&self, number: Option<ToolNumber>) -> Mm {
        number
            .and_then(|number| self.details.get(&number))
            .map_or(Mm(0.0), |details| details.gauge_length)
    }

    /// The tool for a current tool number (none yet: the default).
    #[must_use]
    pub fn get(&self, number: Option<ToolNumber>) -> Tool {
        number
            .and_then(|number| self.entries.get(&number).copied())
            .unwrap_or_else(Tool::default_flat)
    }

    /// The entries, lowest number first.
    pub fn entries(&self) -> impl ExactSizeIterator<Item = (ToolNumber, Tool)> + '_ {
        self.entries.iter().map(|(number, tool)| (*number, *tool))
    }
}

/// A stock being cut by the events of one run.
#[derive(Clone, Debug)]
pub struct StockRun {
    stock: Stock,
    tools: ToolTable,
    state: MachineState,
    /// A laser's sheet is not cut by the tool path (the dose map of spec qrdr part C does that).
    cuts: bool,
    per_mm: [Option<StepsPerMm>; 3],
    spacing: f64,
    deviation: f64,
    /// The last cut vertex while the spindle runs.
    vertex: Option<[f64; 3]>,
    /// Positions after the vertex that are not vertices yet.
    pending: Vec<[f64; 3]>,
    changed: CellRect,
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// Distance from `q` to the segment `a`..`b` in 3D.
fn off_chord(q: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let aq = [q[0] - a[0], q[1] - a[1], q[2] - a[2]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    let t = if len2 > 0.0 {
        ((aq[0] * ab[0] + aq[1] * ab[1] + aq[2] * ab[2]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    distance(q, [a[0] + t * ab[0], a[1] + t * ab[1], a[2] + t * ab[2]])
}

impl StockRun {
    /// A run on `machine` that cuts `stock` with the tools of `tools`, starting with every output off.
    #[must_use]
    pub fn new(machine: &Machine, stock: Stock, tools: ToolTable) -> StockRun {
        let per_mm = [0_u8, 1, 2].map(|axis| {
            machine
                .axis(crate::Axis(axis))
                .map(|config| config.steps_per_mm)
        });
        let cell = stock.cell().0;
        StockRun {
            state: MachineState::new(machine),
            cuts: machine.laser().is_none(),
            per_mm,
            spacing: cell / 2.0,
            deviation: cell * DEVIATION_PER_CELL,
            stock,
            tools,
            vertex: None,
            pending: Vec::new(),
            changed: CellRect::EMPTY,
        }
    }

    /// The same run with `tool` in the spindle from the start (the start tool of a job, spec hzak part C).
    #[must_use]
    pub fn with_tool(mut self, tool: Option<ToolNumber>) -> StockRun {
        self.state = self.state.with_tool(tool);
        self
    }

    /// The stock as cut so far.
    #[must_use]
    pub fn stock(&self) -> &Stock {
        &self.stock
    }

    /// The tool table.
    #[must_use]
    pub fn tools(&self) -> &ToolTable {
        &self.tools
    }

    /// The tool that cuts now.
    #[must_use]
    pub fn tool(&self) -> Tool {
        self.tools.get(self.state.tool())
    }

    /// The cells lowered since the last call (bounding rectangle).
    pub fn take_changes(&mut self) -> CellRect {
        std::mem::take(&mut self.changed)
    }

    /// Applies events in order.
    ///
    /// # Errors
    /// [`ApplyError`] for an event that does not fit the machine; the events before it are applied.
    pub fn feed(&mut self, events: &[FirmwareEvent]) -> Result<(), ApplyError> {
        events.iter().try_for_each(|event| self.apply(event))
    }

    /// Applies one event: moves, the spindle and tool changes, and the cuts they make.
    ///
    /// # Errors
    /// [`ApplyError`] for an event that does not fit the machine; nothing is changed then.
    pub fn apply(&mut self, event: &FirmwareEvent) -> Result<(), ApplyError> {
        let was_on = self.state.spindle().on;
        let old_tool = self.state.tool();
        self.state.apply(event)?;
        if !self.cuts {
            return Ok(());
        }
        let on = self.state.spindle().on;
        match event {
            FirmwareEvent::Step { .. } if on => self.step(),
            FirmwareEvent::Spindle { .. } if on && !was_on => self.start_chain(),
            FirmwareEvent::Spindle { .. } if !on => {
                self.vertex = None;
                self.pending.clear();
            }
            FirmwareEvent::ToolChanged { .. } if on && self.state.tool() != old_tool => {
                self.start_chain();
            }
            _ => {}
        }
        Ok(())
    }

    fn position(&self) -> [f64; 3] {
        let steps = self.state.steps();
        let mut out = [0.0; 3];
        for (axis, per_mm) in self.per_mm.iter().enumerate() {
            if let (Some(per_mm), Some(steps)) = (per_mm, steps.get(axis)) {
                out[axis] = steps.to_mm(*per_mm).0;
            }
        }
        out
    }

    /// The current position is the first vertex of a new chain and cuts at once.
    fn start_chain(&mut self) {
        let here = self.position();
        self.vertex = Some(here);
        self.pending.clear();
        self.cut(here, here);
    }

    fn step(&mut self) {
        let here = self.position();
        let Some(vertex) = self.vertex else {
            self.start_chain();
            return;
        };
        if distance(vertex, here) >= self.spacing - SPACING_SLACK {
            self.cut(vertex, here);
            self.vertex = Some(here);
            self.pending.clear();
            return;
        }
        // A reversal or a corner: the position farthest off the chord is the turning point and becomes a vertex.
        let farthest = self
            .pending
            .iter()
            .enumerate()
            .map(|(index, q)| (index, off_chord(*q, vertex, here)))
            .filter(|(_, off)| *off > self.deviation)
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((index, _)) = farthest {
            let turn = self.pending[index];
            self.cut(vertex, turn);
            self.vertex = Some(turn);
            self.pending.drain(..=index);
        }
        self.pending.push(here);
    }

    /// Cuts along the path of the tool tip: the machine position minus the gauge length in Z.
    fn cut(&mut self, from: [f64; 3], to: [f64; 3]) {
        let tool = self.tool();
        let gauge = self.tools.gauge_length(self.state.tool()).0;
        let tip = |[x, y, z]: [f64; 3]| [Mm(x), Mm(y), Mm(z - gauge)];
        let rect = self.stock.remove(&tool, tip(from), tip(to));
        self.changed = self.changed.union(rect);
    }
}
