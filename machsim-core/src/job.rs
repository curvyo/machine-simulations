//! The job: the values that set up a run (stock box, work zero, pads, tool settings) and what follows from them.
//!
//! Spec hzak, part A. A job is values only; reading and writing its file is `config::job`, the server applies it.

use serde::{Deserialize, Serialize};

use crate::Mm;
use crate::stock::{JOB_CELL_MAX, MAX_CELLS, StockBox, cell_counts};

/// The range of a coordinate in a job, as in every configuration file (mm).
pub const COORDINATE: (f64, f64) = (-100_000.0, 100_000.0);
/// The largest length or width of a stock (mm).
pub const SIZE_MAX: f64 = 100_000.0;
/// The largest thickness of a stock (mm).
pub const THICKNESS_MAX: f64 = 1_000.0;
/// The tool numbers a job may name.
pub const TOOL: (u32, u32) = (1, 99);
/// The cell sizes a job's stock grows through, in steps of 1/20 mm.
const CELL_STEPS_PER_MM: f64 = 20.0;
/// Slack (mm) of the comparison of a cell size with a multiple of 0.05 mm and of a stock edge with the travel.
const SLACK: f64 = 1e-9;

/// Where the work zero sits (spec hzak): the machine origin, or a point of the stock's top face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    /// The machine origin; nothing is sent to the firmware.
    #[default]
    Machine,
    /// Lowest X and Y of the stock's top.
    FrontLeft,
    /// Highest X, lowest Y.
    FrontRight,
    /// Lowest X, highest Y.
    BackLeft,
    /// Highest X and Y.
    BackRight,
    /// The middle of the top face.
    Centre,
}

impl Anchor {
    /// The names a job file and the stream use, in the order the picker shows them.
    pub const NAMES: [&'static str; 6] = [
        "machine",
        "front-left",
        "front-right",
        "back-left",
        "back-right",
        "centre",
    ];

    /// The anchor a name stands for.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Anchor> {
        Some(match name {
            "machine" => Anchor::Machine,
            "front-left" => Anchor::FrontLeft,
            "front-right" => Anchor::FrontRight,
            "back-left" => Anchor::BackLeft,
            "back-right" => Anchor::BackRight,
            "centre" => Anchor::Centre,
            _ => return None,
        })
    }

    /// The name in a job file and in the stream.
    #[must_use]
    pub fn name(self) -> &'static str {
        Anchor::NAMES[self as usize]
    }
}

/// The longest job name.
pub const NAME_MAX: usize = 64;
/// What a job name may be, said to the person when it is not.
pub const NAME_RULE: &str =
    "1 to 64 characters of a-z, 0-9, - and _, starting with a letter or digit";

/// Whether `name` is a job name: `[a-z0-9][a-z0-9_-]{0,63}`.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && name.len() <= NAME_MAX
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// A point on the table (machine mm).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// X.
    pub x: Mm,
    /// Y.
    pub y: Mm,
}

/// The work zero in machine coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OriginPoint {
    /// X.
    pub x: Mm,
    /// Y.
    pub y: Mm,
    /// Z (the stock's top).
    pub z: Mm,
}

/// The stock block: its corner with the lowest X and Y, its size and the height of its top face.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StockValues {
    /// Lowest X.
    pub x: Mm,
    /// Lowest Y.
    pub y: Mm,
    /// Size along X.
    pub length: Mm,
    /// Size along Y.
    pub width: Mm,
    /// Size along Z.
    pub thickness: Mm,
    /// The top face; the bottom is `thickness` below it.
    pub top_z: Mm,
}

impl StockValues {
    /// The box in machine coordinates.
    #[must_use]
    pub fn to_box(&self) -> StockBox {
        StockBox {
            x0: self.x,
            y0: self.y,
            x1: Mm(self.x.0 + self.length.0),
            y1: Mm(self.y.0 + self.width.0),
            top_z: self.top_z,
            bottom_z: Mm(self.top_z.0 - self.thickness.0),
        }
    }

    /// The values of a box.
    #[must_use]
    pub fn from_box(bounds: &StockBox) -> StockValues {
        StockValues {
            x: bounds.x0,
            y: bounds.y0,
            length: Mm(bounds.x1.0 - bounds.x0.0),
            width: Mm(bounds.y1.0 - bounds.y0.0),
            thickness: Mm(bounds.top_z.0 - bounds.bottom_z.0),
            top_z: bounds.top_z,
        }
    }
}

/// When the program asks for tool `program`, tool `tool` is mounted instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mount {
    /// The tool the program asks for.
    pub program: u32,
    /// The tool that goes in.
    pub tool: u32,
}

/// The whole job. In a job file every part is optional; in the stream the defaults are filled in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct JobValues {
    /// The machine file; `None` is the built-in machine.
    #[serde(default)]
    pub machine: Option<String>,
    /// The tool library; `None` is the built-in one.
    #[serde(default)]
    pub tools: Option<String>,
    /// The material.
    #[serde(default)]
    pub material: Option<String>,
    /// The stock block; `None` is the material's blank (or no stock at all with `--no-stock`).
    #[serde(default)]
    pub stock: Option<StockValues>,
    /// The work zero.
    #[serde(default)]
    pub anchor: Anchor,
    /// The touch plate's centre; `None` is the machine file's.
    #[serde(default)]
    pub plate: Option<Point>,
    /// The tool setter's centre; `None` is the machine file's.
    #[serde(default)]
    pub setter: Option<Point>,
    /// The tool in the spindle at time 0.
    #[serde(default)]
    pub start_tool: Option<u32>,
    /// Stop at a manual tool change and wait for the customer.
    #[serde(default)]
    pub confirm: bool,
    /// Tools mounted instead of the ones the program asks for.
    #[serde(default)]
    pub mounts: Vec<Mount>,
}

/// What `Hello` and `Job` say about the job.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct JobInfo {
    /// The job file's name (its stem); `None` before the first save.
    #[serde(default)]
    pub name: Option<String>,
    /// The values differ from the file (or there is no file yet).
    #[serde(default)]
    pub dirty: bool,
    /// The values in force, defaults filled in.
    #[serde(default)]
    pub values: JobValues,
    /// The cell size of the stock grid; `None` without a stock.
    #[serde(default)]
    pub cell: Option<Mm>,
    /// The work zero; `None` for the anchor `machine`.
    #[serde(default)]
    pub origin_point: Option<OriginPoint>,
}

/// A value that is outside its range; `field` is the key the person sees.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{text}")]
pub struct JobFieldError {
    /// The key, such as `length`.
    pub field: String,
    /// What is wrong and the range.
    pub text: String,
}

/// The five numbers of a stock block that the app edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StockField {
    /// Lowest X.
    X,
    /// Lowest Y.
    Y,
    /// Size along X.
    Length,
    /// Size along Y.
    Width,
    /// Size along Z.
    Thickness,
}

impl StockField {
    /// The key in a job file.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            StockField::X => "x",
            StockField::Y => "y",
            StockField::Length => "length",
            StockField::Width => "width",
            StockField::Thickness => "thickness",
        }
    }

    /// The range in words, as shown under an invalid field.
    #[must_use]
    pub fn range_text(self) -> String {
        match self {
            StockField::X | StockField::Y => {
                format!("{} to {} mm", COORDINATE.0, COORDINATE.1)
            }
            StockField::Length | StockField::Width => format!("above 0, at most {SIZE_MAX} mm"),
            StockField::Thickness => format!("above 0, at most {THICKNESS_MAX} mm"),
        }
    }

    /// Whether `value` is allowed.
    #[must_use]
    pub fn allows(self, value: f64) -> bool {
        value.is_finite()
            && match self {
                StockField::X | StockField::Y => (COORDINATE.0..=COORDINATE.1).contains(&value),
                StockField::Length | StockField::Width => value > 0.0 && value <= SIZE_MAX,
                StockField::Thickness => value > 0.0 && value <= THICKNESS_MAX,
            }
    }

    /// The value of this field in `stock`.
    #[must_use]
    pub fn get(self, stock: &StockValues) -> Mm {
        match self {
            StockField::X => stock.x,
            StockField::Y => stock.y,
            StockField::Length => stock.length,
            StockField::Width => stock.width,
            StockField::Thickness => stock.thickness,
        }
    }

    fn check(self, stock: &StockValues) -> Result<(), JobFieldError> {
        let value = self.get(stock).0;
        if self.allows(value) {
            return Ok(());
        }
        Err(JobFieldError {
            field: self.key().to_owned(),
            text: format!(
                "`{}` is {value} mm; allowed: {}",
                self.key(),
                self.range_text()
            ),
        })
    }
}

fn point_error(key: &str, axis: &str, value: f64) -> JobFieldError {
    JobFieldError {
        field: key.to_owned(),
        text: format!(
            "`{key}` {axis} is {value} mm; allowed: {} to {} mm",
            COORDINATE.0, COORDINATE.1
        ),
    }
}

fn tool_error(key: &str, value: u32) -> JobFieldError {
    JobFieldError {
        field: key.to_owned(),
        text: format!("`{key}` is {value}; allowed: {} to {}", TOOL.0, TOOL.1),
    }
}

impl JobValues {
    /// Checks every number against its range, the first problem first.
    ///
    /// # Errors
    /// [`JobFieldError`] naming the key and the allowed range.
    pub fn validate(&self) -> Result<(), JobFieldError> {
        if let Some(stock) = &self.stock {
            for field in [
                StockField::X,
                StockField::Y,
                StockField::Length,
                StockField::Width,
                StockField::Thickness,
            ] {
                field.check(stock)?;
            }
            if !(stock.top_z.0.is_finite()
                && (COORDINATE.0..=COORDINATE.1).contains(&stock.top_z.0))
            {
                return Err(point_error("top_z", "Z", stock.top_z.0));
            }
        }
        for (key, point) in [("touch_plate", self.plate), ("tool_setter", self.setter)] {
            if let Some(point) = point {
                for (axis, value) in [("x", point.x.0), ("y", point.y.0)] {
                    if !(value.is_finite() && (COORDINATE.0..=COORDINATE.1).contains(&value)) {
                        return Err(point_error(key, axis, value));
                    }
                }
            }
        }
        if let Some(tool) = self.start_tool
            && !(TOOL.0..=TOOL.1).contains(&tool)
        {
            return Err(tool_error("start_tool", tool));
        }
        for (index, mount) in self.mounts.iter().enumerate() {
            for (key, value) in [("program", mount.program), ("tool", mount.tool)] {
                if !(TOOL.0..=TOOL.1).contains(&value) {
                    return Err(tool_error(key, value));
                }
            }
            if self.mounts[..index]
                .iter()
                .any(|other| other.program == mount.program)
            {
                return Err(JobFieldError {
                    field: "program".to_owned(),
                    text: format!(
                        "`program` {} appears twice; every program tool once",
                        mount.program
                    ),
                });
            }
        }
        Ok(())
    }
}

/// The cell size of a stock: `cell`, or the next multiple of 0.05 mm that keeps the grid at 4 000 000 cells or fewer
/// (Proposal, spec hzak: a large block never fails, it gets coarser).
///
/// A block inside the validated ranges (at most 100 000 x 100 000 mm) fits at 50 mm; the search stops at
/// [`JOB_CELL_MAX`].
#[must_use]
pub fn effective_cell(bounds: &StockBox, cell: Mm) -> Mm {
    let fits = |cell: Mm| {
        let (nx, ny) = cell_counts(bounds, cell);
        nx.saturating_mul(ny) <= MAX_CELLS
    };
    if fits(cell) {
        return cell;
    }
    // invariant: `cell` is a finite size in 0.05 to 5 mm (the material's), so the step count is small and positive.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let first = (cell.0 * CELL_STEPS_PER_MM - SLACK).ceil().max(1.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let last = (JOB_CELL_MAX * CELL_STEPS_PER_MM).round() as u32;
    (first..=last)
        .map(|step| Mm(f64::from(step) / CELL_STEPS_PER_MM))
        .find(|cell| fits(*cell))
        .unwrap_or(Mm(JOB_CELL_MAX))
}

/// The work zero for `anchor` on a stock box (`None` for the machine origin).
#[must_use]
pub fn origin_point(anchor: Anchor, bounds: &StockBox) -> Option<OriginPoint> {
    let (x0, x1, y0, y1) = (bounds.x0, bounds.x1, bounds.y0, bounds.y1);
    let middle = |a: Mm, b: Mm| Mm(a.0.midpoint(b.0));
    let (x, y) = match anchor {
        Anchor::Machine => return None,
        Anchor::FrontLeft => (x0, y0),
        Anchor::FrontRight => (x1, y0),
        Anchor::BackLeft => (x0, y1),
        Anchor::BackRight => (x1, y1),
        Anchor::Centre => (middle(x0, x1), middle(y0, y1)),
    };
    Some(OriginPoint {
        x,
        y,
        z: bounds.top_z,
    })
}

/// The axes (`"X"`, `"Y"`) along which the stock's footprint leaves the travel.
#[must_use]
pub fn stock_outside_travel(
    bounds: &StockBox,
    x_travel: (Mm, Mm),
    y_travel: (Mm, Mm),
) -> Vec<&'static str> {
    let mut axes = Vec::new();
    let outside = |low: Mm, high: Mm, travel: (Mm, Mm)| {
        low.0 < travel.0.0 - SLACK || high.0 > travel.1.0 + SLACK
    };
    if outside(bounds.x0, bounds.x1, x_travel) {
        axes.push("X");
    }
    if outside(bounds.y0, bounds.y1, y_travel) {
        axes.push("Y");
    }
    axes
}

/// The lines a live grblHAL run is sent before its program, in this order: `$341=0` (no automatic tool-change
/// handling), then [`start_lines`] (spec hzak, part B).
#[must_use]
pub fn setup_lines(values: &JobValues, origin: Option<OriginPoint>) -> Vec<String> {
    let mut lines = vec!["$341=0".to_owned()];
    lines.extend(start_lines(values, origin));
    lines
}

/// The lines that put a job's start state into the firmware: `M61 Q<n>` when the job names the tool in the spindle, and
/// `G10 L2 P1 X Y Z` (the work zero, in machine coordinates, three decimals) when the anchor is not the machine origin.
#[must_use]
pub fn start_lines(values: &JobValues, origin: Option<OriginPoint>) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(tool) = values.start_tool {
        lines.push(format!("M61 Q{tool}"));
    }
    if let Some(at) = origin {
        // Adding 0.0 turns a negative zero into a plain one.
        let [x, y, z] = [at.x.0, at.y.0, at.z.0].map(|value| value + 0.0);
        lines.push(format!("G10 L2 P1 X{x:.3} Y{y:.3} Z{z:.3}"));
    }
    lines
}
