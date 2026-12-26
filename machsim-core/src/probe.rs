//! The probe input's contact model: where a tool setter and a touch plate trigger, as geometry and as integer rules, and
//! the inputs file the tap reads (the probe rules and, since spec anjs part A1, the limit switches).
//!
//! Spec n030, ADR neer. The tool axis (X, Y of the machine position) must be over the pad and the tool tip, which is
//! machine Z minus the tool's gauge length, at or below the pad's top. The rule file is the same test in steps
//! per tool, so the patched firmware simulator only compares integers; [`transitions`] recomputes its levels
//! from an event stream.

use serde::{Deserialize, Serialize};

use crate::cut::ToolTable;
use crate::switch::{Kind, Limit};
use crate::{FirmwareEvent, Machine, MachineState, Mm, Ns, Steps, ToolNumber};

/// Slack (mm) of the geometric comparisons, far below one step.
const TOLERANCE: f64 = 1e-6;
/// The first line of a rule file without switches; the patched simulator checks it.
pub const RULE_HEADER: &str = "machsim-probe 1";
/// The first line of an inputs file that has `limit` lines (spec anjs part A1): the probe lines of [`RULE_HEADER`]'s file
/// unchanged, then the switches.
pub const INPUTS_HEADER: &str = "machsim-inputs 1";
/// The first line of an inputs file that also has `stop` lines, the shut-off switches (spec anjs part A2).
pub const INPUTS_HEADER_STOP: &str = "machsim-inputs 2";
/// The largest disc radius per axis in steps. With it every product of the disc test stays below 2^64, so the
/// patched simulator needs no wider integers: `(rx * ry)^2 <= (2^16 - 1)^4 < 2^64`, and `dx` is bounded by `rx`
/// before it is squared.
pub const DISC_RADIUS_MAX: i64 = 65_535;

/// Why the probe input cannot be evaluated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProbeError {
    /// The machine has fewer than the X, Y and Z axes the contact rules address.
    #[error("the probe rules need the axes X, Y and Z, the machine has {0}")]
    FewerThanThreeAxes(usize),
}

/// A fixed tool setter: a round pad on the table.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolSetter {
    /// Centre X (machine mm).
    pub x: Mm,
    /// Centre Y.
    pub y: Mm,
    /// Pad diameter.
    pub diameter: Mm,
    /// Machine Z of the pad's top.
    pub top_z: Mm,
}

/// A touch plate as the machine file describes it: it lies on the stock, whose top is not known here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlateSpec {
    /// Centre X (machine mm).
    pub x: Mm,
    /// Centre Y.
    pub y: Mm,
    /// Size along X.
    pub width: Mm,
    /// Size along Y.
    pub depth: Mm,
    /// Thickness along Z.
    pub thickness: Mm,
}

impl PlateSpec {
    /// The plate lying on a stock whose top is at `stock_top`.
    #[must_use]
    pub fn on_stock(&self, stock_top: Mm) -> TouchPlate {
        TouchPlate {
            x: self.x,
            y: self.y,
            width: self.width,
            depth: self.depth,
            thickness: self.thickness,
            top_z: Mm(stock_top.0 + self.thickness.0),
        }
    }
}

/// A touch plate on the stock.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TouchPlate {
    /// Centre X (machine mm).
    pub x: Mm,
    /// Centre Y.
    pub y: Mm,
    /// Size along X.
    pub width: Mm,
    /// Size along Y.
    pub depth: Mm,
    /// Thickness along Z.
    pub thickness: Mm,
    /// Machine Z of the plate's top (the stock's top plus the thickness).
    pub top_z: Mm,
}

/// The pads that drive the probe input, wired in parallel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Probes {
    /// The tool setter.
    pub setter: Option<ToolSetter>,
    /// The touch plate.
    pub plate: Option<TouchPlate>,
}

impl Probes {
    /// Whether there is no pad at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.setter.is_none() && self.plate.is_none()
    }
}

/// Where a pad is, in steps of the machine file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Area {
    /// An ellipse in steps (a circle when both axes have the same steps per mm). A radius outside
    /// `1 ..= DISC_RADIUS_MAX` makes it an empty area.
    Disc { xc: i64, yc: i64, rx: i64, ry: i64 },
    /// A rectangle, edges included.
    Box { x0: i64, y0: i64, x1: i64, y1: i64 },
}

/// One rule: for `tool` (0: every tool without rules of its own), the probe is triggered inside `area` with the
/// machine Z step count at or below `z`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rule {
    tool: u32,
    area: Area,
    z: i64,
}

/// The contact rules and the switches in steps; the same values the inputs file carries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    rules: Vec<Rule>,
    limits: Vec<Limit>,
}

impl Rules {
    fn with_rules(&self, rules: Vec<Rule>) -> Rules {
        Rules {
            rules,
            limits: self.limits.clone(),
        }
    }

    /// The inputs file text: [`RULE_HEADER`] (or [`INPUTS_HEADER`] when the machine has switches, [`INPUTS_HEADER_STOP`] with
    /// shut-off switches), then one
    /// `disc <tool> <xc> <yc> <rx> <ry> <z>` or `box <tool> <x0> <y0> <x1> <y1> <z>` line per area and tool, then one
    /// `limit <axis> <min|max> <steps> <no|nc>` or `stop <axis> <min|max> <steps>` line per switch.
    #[must_use]
    pub fn text(&self) -> String {
        let header = if self.limits.is_empty() {
            RULE_HEADER
        } else if self.limits.iter().any(|limit| limit.kind == Kind::Stop) {
            INPUTS_HEADER_STOP
        } else {
            INPUTS_HEADER
        };
        let mut out = format!("{header}\n");
        for rule in &self.rules {
            let line = match rule.area {
                Area::Disc { xc, yc, rx, ry } => {
                    format!("disc {} {xc} {yc} {rx} {ry} {}\n", rule.tool, rule.z)
                }
                Area::Box { x0, y0, x1, y1 } => {
                    format!("box {} {x0} {y0} {x1} {y1} {}\n", rule.tool, rule.z)
                }
            };
            out.push_str(&line);
        }
        for limit in &self.limits {
            out.push_str(&limit.line());
            out.push('\n');
        }
        out
    }

    /// The rules in which a firmware that has tool number `number` gets the thresholds of tool `source` (a tool mounted
    /// instead of the one the program asks for, spec hzak part C): the lines of `number` are replaced by copies of the
    /// lines of `source`, or of tool 0 when `source` has none, as the firmware itself would choose.
    #[must_use]
    pub fn with_tool_as(&self, number: u32, source: u32) -> Rules {
        if number == 0 || number == source {
            return self.clone();
        }
        let of = if self.rules.iter().any(|rule| rule.tool == source) {
            source
        } else {
            0
        };
        let mut rules: Vec<Rule> = self
            .rules
            .iter()
            .filter(|rule| rule.tool != number)
            .copied()
            .collect();
        rules.extend(
            self.rules
                .iter()
                .filter(|rule| rule.tool == of)
                .map(|rule| Rule {
                    tool: number,
                    ..*rule
                }),
        );
        rules.sort_by_key(|rule| rule.tool);
        self.with_rules(rules)
    }

    /// The rules with every pair `(number, source)` of `pairs` applied against these rules, not against each other's
    /// result: mounts that name each other's numbers (T1 for T2 and T2 for T1) each get the original lines. A number
    /// named twice takes its last pair.
    #[must_use]
    pub fn with_tools_as(&self, pairs: &[(u32, u32)]) -> Rules {
        let mut chosen: Vec<(u32, u32)> = Vec::new();
        for &(number, source) in pairs {
            if number == 0 || number == source {
                continue;
            }
            chosen.retain(|(taken, _)| *taken != number);
            chosen.push((number, source));
        }
        if chosen.is_empty() {
            return self.clone();
        }
        let mut rules: Vec<Rule> = self
            .rules
            .iter()
            .filter(|rule| !chosen.iter().any(|(number, _)| *number == rule.tool))
            .copied()
            .collect();
        for (number, source) in chosen {
            let of = if self.rules.iter().any(|rule| rule.tool == source) {
                source
            } else {
                0
            };
            rules.extend(
                self.rules
                    .iter()
                    .filter(|rule| rule.tool == of)
                    .map(|rule| Rule {
                        tool: number,
                        ..*rule
                    }),
            );
        }
        rules.sort_by_key(|rule| rule.tool);
        self.with_rules(rules)
    }

    /// Whether the probe input is triggered with `tool` current and the axes at `steps` (X, Y, Z).
    #[must_use]
    pub fn level(&self, tool: Option<ToolNumber>, steps: [Steps; 3]) -> bool {
        let steps = steps.map(|steps| steps.0);
        let own = tool
            .map(|tool| tool.0)
            .filter(|number| *number != 0 && self.rules.iter().any(|rule| rule.tool == *number));
        let wanted = own.unwrap_or(0);
        self.rules
            .iter()
            .filter(|rule| rule.tool == wanted)
            .any(|rule| steps[2] <= rule.z && contains(rule.area, steps))
    }
}

/// Whether X, Y of `steps` are inside `area`, in `u64` arithmetic only (the C simulator does the same).
fn contains(area: Area, [x, y, _]: [i64; 3]) -> bool {
    match area {
        Area::Disc { xc, yc, rx, ry } => {
            if !(1..=DISC_RADIUS_MAX).contains(&rx) || !(1..=DISC_RADIUS_MAX).contains(&ry) {
                return false;
            }
            let (dx, dy) = (x.abs_diff(xc), y.abs_diff(yc));
            let (rx, ry) = (rx.unsigned_abs(), ry.unsigned_abs());
            if dx > rx || dy > ry {
                return false;
            }
            // dx <= rx and dy <= ry <= 65535: each term is at most (rx * ry)^2 < 2^64.
            let (a, b, limit) = ((dx * ry).pow(2), (dy * rx).pow(2), (rx * ry).pow(2));
            a <= limit && b <= limit - a
        }
        Area::Box { x0, y0, x1, y1 } => x0 <= x && x <= x1 && y0 <= y && y <= y1,
    }
}

/// The geometry of the pads, the machine's steps per mm and the tools' gauge lengths.
#[derive(Clone, Debug, PartialEq)]
pub struct ContactModel {
    probes: Probes,
    per_mm: [f64; 3],
    /// Where X, Y and Z stand at power-on (mm): the rules count steps from there.
    start: [f64; 3],
    /// The machine's switches in steps.
    limits: Vec<Limit>,
    /// Gauge length per tool number of the library, lowest number first.
    gauges: Vec<(ToolNumber, Mm)>,
}

impl ContactModel {
    /// The model of `probes` on `machine` with the gauge lengths of `tools`; `None` without a pad and without a switch, or
    /// without three axes.
    #[must_use]
    pub fn new(machine: &Machine, probes: Probes, tools: &ToolTable) -> Option<ContactModel> {
        if probes.is_empty() && machine.switches().is_empty() {
            return None;
        }
        let per_mm = [0_u8, 1, 2].map(|axis| {
            machine
                .axis(crate::Axis(axis))
                .map(|config| config.steps_per_mm.0)
        });
        let [Some(x), Some(y), Some(z)] = per_mm else {
            return None;
        };
        let gauges = tools
            .entries()
            .map(|(number, _)| (number, tools.gauge_length(Some(number))))
            .collect();
        Some(ContactModel {
            probes,
            per_mm: [x, y, z],
            start: [0_u8, 1, 2].map(|axis| machine.start(crate::Axis(axis)).0),
            limits: machine.limits(),
            gauges,
        })
    }

    /// The pads.
    #[must_use]
    pub fn probes(&self) -> Probes {
        self.probes
    }

    fn gauge(&self, tool: Option<ToolNumber>) -> f64 {
        tool.and_then(|tool| self.gauges.iter().find(|(number, _)| *number == tool))
            .map_or(0.0, |(_, gauge)| gauge.0)
    }

    /// Whether the probe input is triggered with `tool` current (none yet, or one outside the library: gauge 0) and
    /// the spindle's gauge line at `position`.
    #[must_use]
    pub fn triggered(&self, tool: Option<ToolNumber>, position: [Mm; 3]) -> bool {
        let tip = position[2].0 - self.gauge(tool);
        let [x, y] = [position[0].0, position[1].0];
        let setter = self.probes.setter.is_some_and(|setter| {
            let radius = setter.diameter.0 / 2.0;
            let (dx, dy) = (x - setter.x.0, y - setter.y.0);
            dx * dx + dy * dy <= radius * radius + TOLERANCE && tip <= setter.top_z.0 + TOLERANCE
        });
        let plate = self.probes.plate.is_some_and(|plate| {
            (x - plate.x.0).abs() <= plate.width.0 / 2.0 + TOLERANCE
                && (y - plate.y.0).abs() <= plate.depth.0 / 2.0 + TOLERANCE
                && tip <= plate.top_z.0 + TOLERANCE
        });
        setter || plate
    }

    /// The rules in steps: for tool 0 (gauge 0) and for every tool of the library.
    #[must_use]
    pub fn rules(&self) -> Rules {
        let mut tools = vec![(0, 0.0)];
        tools.extend(
            self.gauges
                .iter()
                .map(|(number, gauge)| (number.0, gauge.0)),
        );
        let mut rules = Vec::new();
        for (area, top) in self.areas() {
            for (tool, gauge) in &tools {
                rules.push(Rule {
                    tool: *tool,
                    area,
                    z: steps_floor((top + gauge - self.start[2]) * self.per_mm[2]),
                });
            }
        }
        // Setter lines first, then the plate's, each in tool order.
        Rules {
            rules,
            limits: self.limits.clone(),
        }
    }

    /// The areas of the pads in steps with their top (mm).
    fn areas(&self) -> Vec<(Area, f64)> {
        let [sx, sy, _] = self.per_mm;
        let [ox, oy, _] = self.start;
        let mut out = Vec::new();
        if let Some(setter) = self.probes.setter {
            let radius = setter.diameter.0 / 2.0;
            out.push((
                Area::Disc {
                    xc: round((setter.x.0 - ox) * sx),
                    yc: round((setter.y.0 - oy) * sy),
                    rx: round(radius * sx),
                    ry: round(radius * sy),
                },
                setter.top_z.0,
            ));
        }
        if let Some(plate) = self.probes.plate {
            let (hw, hd) = (plate.width.0 / 2.0, plate.depth.0 / 2.0);
            out.push((
                Area::Box {
                    x0: round((plate.x.0 - hw - ox) * sx),
                    y0: round((plate.y.0 - hd - oy) * sy),
                    x1: round((plate.x.0 + hw - ox) * sx),
                    y1: round((plate.y.0 + hd - oy) * sy),
                },
                plate.top_z.0,
            ));
        }
        out
    }
}

/// The largest step count at or below `value` (steps, with slack for the float error of the product).
fn steps_floor(value: f64) -> i64 {
    // Step counts stay far inside the i64 range; `as` saturates.
    #[allow(clippy::cast_possible_truncation)]
    let steps = (value + TOLERANCE).floor() as i64;
    steps
}

/// The nearest whole step.
fn round(value: f64) -> i64 {
    // Step counts stay far inside the i64 range; `as` saturates.
    #[allow(clippy::cast_possible_truncation)]
    let steps = value.round() as i64;
    steps
}

/// A change of the probe input's level, found at the event with this index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transition {
    /// Index in the event list of the step or tool change that caused it.
    pub index: usize,
    /// The time of that event.
    pub at: Ns,
    /// The new level.
    pub triggered: bool,
}

/// The level changes of `events` on `machine` under `rules`: evaluated after every step, every tool change and every
/// `Mounted` event (the tool the probe model measures with; the latest of it and the tool changes counts, spec zr2q), from
/// the open level at the start. `Probe` events in the list are ignored.
///
/// # Errors
/// [`ProbeError::FewerThanThreeAxes`] when `machine` lacks X, Y or Z.
pub fn transitions(
    rules: &Rules,
    machine: &Machine,
    events: &[FirmwareEvent],
) -> Result<Vec<Transition>, ProbeError> {
    if machine.axis_count() < 3 {
        return Err(ProbeError::FewerThanThreeAxes(machine.axis_count()));
    }
    let mut state = MachineState::new(machine);
    let mut tool = None;
    let mut level = false;
    let mut out = Vec::new();
    for (index, event) in events.iter().enumerate() {
        if state.apply(event).is_err() {
            continue;
        }
        match event {
            FirmwareEvent::ToolChanged { tool: number, .. }
            | FirmwareEvent::Mounted { tool: number, .. } => tool = Some(*number),
            FirmwareEvent::Step { .. } => {}
            _ => continue,
        }
        let steps = state.steps();
        // invariant: the machine has at least three axes (checked above), so the state has three step counts.
        let [x, y, z, ..] = steps[..] else {
            return Err(ProbeError::FewerThanThreeAxes(steps.len()));
        };
        let now = rules.level(tool, [x, y, z]);
        if now != level {
            level = now;
            out.push(Transition {
                index,
                at: event.at(),
                triggered: now,
            });
        }
    }
    Ok(out)
}
