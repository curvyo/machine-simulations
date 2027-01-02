//! The machine file: name, the X, Y and Z axes, the tool changer, and the tool setter and touch plate.

use serde::Deserialize;
use serde::de::IgnoredAny;
use toml::Spanned;

use super::laser::{RawLaser, kind_of, laser_of};
use super::limits::limits_of;
use super::switches::switches_of;
use super::table::{RawTable, table_of};
use super::{ConfigError, Source};
use crate::changer::{Changer, ChangerKind, Rack, Slot};
use crate::job::Point;
use crate::probe::{DISC_RADIUS_MAX, PlateSpec, ToolSetter};
use crate::{AxisConfig, Machine, MachineKind, Mm, Ns, StepsPerMm, ToolNumber};

/// Limits of the machine file (Proposal, spec ed3f): steps per mm, travel and rack coordinates (mm), change time (s).
const STEPS_PER_MM_MAX: f64 = 100_000.0;
const COORDINATE: (f64, f64) = (-100_000.0, 100_000.0);
const CHANGE_TIME_S: (f64, f64) = (0.0, 600.0);
const PITCH_MAX: f64 = 10_000.0;
const SLOT: (u32, u32) = (1, 99);
const TOOL: (u32, u32) = (1, 99);
const SETTER_DIAMETER_MAX: f64 = 100.0;
const PLATE_SIZE_MAX: f64 = 500.0;
const PLATE_THICKNESS_MAX: f64 = 100.0;

/// A machine file's values.
#[derive(Clone, Debug, PartialEq)]
pub struct MachineConfig {
    /// The axes X, Y, Z.
    pub machine: Machine,
    /// The tool changer.
    pub changer: Changer,
    /// The fixed tool setter, if the file has `[tool_setter]`.
    pub setter: Option<ToolSetter>,
    /// Where the core's own tool change (`$341` 2 and 3, spec zr2q) stands over the setter before it probes: machine Z of the
    /// spindle's gauge line, from `[tool_setter] touch_off_z`.
    pub touch_off_z: Option<Mm>,
    /// The touch plate, if the file has `[touch_plate]`; its top is known once the stock is.
    pub plate: Option<PlateSpec>,
    /// The macro the firmware runs for `M6` (spec zr2q part B), from `[changer] macro`; magazine machines only.
    pub changer_macro: Option<ChangerMacro>,
}

/// The `macro` key of `[changer]`: the folder `<config>/macros/<name>/` holds the `tc.macro` the firmware runs at an `M6`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangerMacro {
    /// The folder's name.
    pub name: String,
    /// Where the name stands in the machine file (1-based), for the errors of a folder that is not there.
    pub line: usize,
    /// See `line`.
    pub column: usize,
}

/// The pad of a machine that a job moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pad {
    /// `[touch_plate]`.
    TouchPlate,
    /// `[tool_setter]`.
    ToolSetter,
}

impl MachineConfig {
    /// Moves the plate and the setter to the positions a job names.
    ///
    /// # Errors
    /// The pad the job names but the machine lacks.
    pub fn place_pads(&mut self, plate: Option<Point>, setter: Option<Point>) -> Result<(), Pad> {
        if let Some(at) = plate {
            let pad = self.plate.as_mut().ok_or(Pad::TouchPlate)?;
            (pad.x, pad.y) = (at.x, at.y);
        }
        if let Some(at) = setter {
            let pad = self.setter.as_mut().ok_or(Pad::ToolSetter)?;
            (pad.x, pad.y) = (at.x, at.y);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMachine {
    #[serde(rename = "format_version")]
    _format_version: IgnoredAny,
    name: String,
    kind: Option<Spanned<String>>,
    axis: RawAxes,
    laser: Option<Spanned<RawLaser>>,
    changer: Option<Spanned<RawChanger>>,
    tool_setter: Option<Spanned<RawSetter>>,
    touch_plate: Option<Spanned<RawPlate>>,
    table: Option<RawTable>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSetter {
    x: Spanned<f64>,
    y: Spanned<f64>,
    diameter: Spanned<f64>,
    top_z: Spanned<f64>,
    touch_off_z: Option<Spanned<f64>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlate {
    x: Spanned<f64>,
    y: Spanned<f64>,
    width: Spanned<f64>,
    depth: Spanned<f64>,
    thickness: Spanned<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAxes {
    x: RawAxis,
    y: RawAxis,
    /// Only a laser may leave it out (a laser without a focus axis).
    z: Option<RawAxis>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawAxis {
    steps_per_mm: Spanned<f64>,
    travel_min: Spanned<f64>,
    travel_max: Spanned<f64>,
    /// Where the axis stands at power-on (spec anjs part A1).
    pub(super) start: Option<Spanned<f64>>,
    /// The low end's switch is pressed at this position and below.
    pub(super) limit_min: Option<Spanned<f64>>,
    /// The high end's switch is pressed at this position and above.
    pub(super) limit_max: Option<Spanned<f64>>,
    pub(super) limit_contact: Option<Spanned<String>>,
    /// A shut-off switch at the low end: it takes the power from the motors (spec anjs part A2).
    pub(super) stop_min: Option<Spanned<f64>>,
    /// A shut-off switch at the high end.
    pub(super) stop_max: Option<Spanned<f64>>,
    /// The axis stalls above this rate, mm/min (spec ds2m). The four keys are read as plain values so that a wrong type
    /// is reported with the key's name.
    pub(super) max_rate: Option<Spanned<toml::Value>>,
    /// The axis stalls above this acceleration, mm/s^2.
    pub(super) max_accel: Option<Spanned<toml::Value>>,
    /// Steps lost by a stall towards plus.
    pub(super) lost_plus: Option<Spanned<toml::Value>>,
    /// Steps lost by a stall towards minus.
    pub(super) lost_minus: Option<Spanned<toml::Value>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChanger {
    kind: Option<ChangerKind>,
    change_time_s: Option<Spanned<f64>>,
    rack_x: Option<Spanned<f64>>,
    rack_y: Option<Spanned<f64>>,
    rack_z: Option<Spanned<f64>>,
    pitch: Option<Spanned<f64>>,
    #[serde(rename = "macro")]
    changer_macro: Option<Spanned<String>>,
    #[serde(default)]
    slot: Vec<RawSlot>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSlot {
    slot: Spanned<i64>,
    tool: Spanned<i64>,
}

/// Reads a machine file; `file` is the name the errors carry.
///
/// # Errors
/// The first [`ConfigError`] in file order.
pub fn parse_machine(file: &str, text: &str) -> Result<MachineConfig, ConfigError> {
    let source = Source::new(file, text);
    let raw: RawMachine = source.parse()?;
    let kind = kind_of(&source, raw.kind.as_ref())?;
    check_kind(&source, &raw, kind)?;
    let axes = [Some(&raw.axis.x), Some(&raw.axis.y), raw.axis.z.as_ref()]
        .into_iter()
        .flatten()
        .map(|axis| axis_config(&source, axis))
        .collect::<Result<Vec<_>, _>>()?;
    let (starts, switches) = switches_of(
        &source,
        &[Some(&raw.axis.x), Some(&raw.axis.y), raw.axis.z.as_ref()],
        &axes,
    )?;
    let limits = limits_of(
        &source,
        &[Some(&raw.axis.x), Some(&raw.axis.y), raw.axis.z.as_ref()],
    )?;
    let laser = raw
        .laser
        .as_ref()
        .map(|laser| laser_of(&source, laser.get_ref()))
        .transpose()?;
    let changer = match &raw.changer {
        None => Changer::default(),
        Some(changer) => changer_of(&source, changer)?,
    };
    // invariant: the axes were checked above with the same rules as `Machine::new`.
    let mut machine = Machine::new(raw.name, axes.clone())
        .map_err(|error| source.error(&(0..0), error.to_string()))?;
    machine = machine
        .with_starts(starts)
        .with_switches(switches)
        .with_stall_limits(limits);
    if let Some(laser) = laser {
        machine = machine.with_laser(laser).with_phantom_z();
    }
    if let Some(table) = &raw.table {
        let z = axes.get(2).map(|z| (z.travel_min.0, z.travel_max.0));
        machine = machine.with_table(table_of(
            &source,
            table,
            z.filter(|_| kind == MachineKind::Mill),
        )?);
    }
    let setter = raw
        .tool_setter
        .as_ref()
        .map(|setter| setter_of(&source, setter.get_ref(), &axes))
        .transpose()?;
    let touch_off_z = match (&raw.tool_setter, setter) {
        (Some(raw), Some(setter)) => touch_off_z_of(&source, raw.get_ref(), setter, &axes)?,
        _ => None,
    };
    let plate = raw
        .touch_plate
        .as_ref()
        .map(|plate| plate_of(&source, plate.get_ref()))
        .transpose()?;
    let changer_macro = raw
        .changer
        .as_ref()
        .map(|changer| macro_of(&source, changer.get_ref()))
        .transpose()?
        .flatten();
    Ok(MachineConfig {
        machine,
        changer,
        setter,
        touch_off_z,
        plate,
        changer_macro,
    })
}

/// What only one kind of machine has: `[laser]` is a laser's, the changer, setter and plate and the Z axis are a mill's
/// (a laser may leave out Z).
fn check_kind(source: &Source<'_>, raw: &RawMachine, kind: MachineKind) -> Result<(), ConfigError> {
    match (kind, &raw.laser) {
        (MachineKind::Laser, None) => {
            let at = raw.kind.as_ref().map_or(0..0, Spanned::span);
            return Err(source.error(&at, "missing table `[laser]` for kind = \"laser\""));
        }
        (MachineKind::Mill, Some(laser)) => {
            return Err(source.error(&laser.span(), "`[laser]` is only for kind = \"laser\""));
        }
        _ => {}
    }
    if kind == MachineKind::Laser {
        let only_mill = [
            ("[changer]", raw.changer.as_ref().map(Spanned::span)),
            ("[tool_setter]", raw.tool_setter.as_ref().map(Spanned::span)),
            ("[touch_plate]", raw.touch_plate.as_ref().map(Spanned::span)),
        ];
        if let Some((key, Some(span))) = only_mill.into_iter().find(|(_, span)| span.is_some()) {
            return Err(source.error(&span, format!("`{key}` is only for kind = \"mill\"")));
        }
    } else if raw.axis.z.is_none() {
        return Err(source.error(
            &(0..0),
            "missing table `[axis.z]` (only a laser may leave out Z)",
        ));
    }
    Ok(())
}

fn setter_of(
    source: &Source<'_>,
    raw: &RawSetter,
    axes: &[AxisConfig],
) -> Result<ToolSetter, ConfigError> {
    let diameter = source.positive(&raw.diameter, "diameter", SETTER_DIAMETER_MAX, " mm")?;
    // The contact rules count whole steps: the radius must be 1 to DISC_RADIUS_MAX steps on X and on Y.
    for (name, axis) in ["X", "Y"].into_iter().zip(axes) {
        let radius = (diameter / 2.0 * axis.steps_per_mm.0).round();
        #[allow(clippy::cast_precision_loss)]
        let max = DISC_RADIUS_MAX as f64;
        if radius < 1.0 {
            return Err(source.error(
                &raw.diameter.span(),
                format!(
                    "`diameter` {diameter} mm is a radius under one step on {name} ({} steps per mm)",
                    axis.steps_per_mm.0
                ),
            ));
        }
        if radius > max {
            return Err(source.error(
                &raw.diameter.span(),
                format!(
                    "`diameter` {diameter} mm is a radius of {radius} steps on {name}; allowed: at most {DISC_RADIUS_MAX}"
                ),
            ));
        }
    }
    Ok(ToolSetter {
        x: Mm(source.within(&raw.x, "x", COORDINATE, " mm")?),
        y: Mm(source.within(&raw.y, "y", COORDINATE, " mm")?),
        diameter: Mm(diameter),
        top_z: Mm(source.within(&raw.top_z, "top_z", COORDINATE, " mm")?),
    })
}

/// `touch_off_z` (spec zr2q): above the pad's top and at most the Z axis's `travel_max`, machine mm.
fn touch_off_z_of(
    source: &Source<'_>,
    raw: &RawSetter,
    setter: ToolSetter,
    axes: &[AxisConfig],
) -> Result<Option<Mm>, ConfigError> {
    let Some(value) = &raw.touch_off_z else {
        return Ok(None);
    };
    let z = source.within(value, "touch_off_z", COORDINATE, " mm")?;
    let travel_max = axes.get(2).map_or(f64::INFINITY, |axis| axis.travel_max.0);
    if z <= setter.top_z.0 || z > travel_max {
        return Err(source.error(
            &value.span(),
            format!(
                "`touch_off_z` is {z} mm; allowed: above `top_z` ({} mm) and at most the Z axis's `travel_max` ({travel_max} mm)",
                setter.top_z.0
            ),
        ));
    }
    Ok(Some(Mm(z)))
}

/// `[changer] macro` (spec zr2q part B): the name of a folder under `macros/`, one path component of plain characters.
fn macro_of(source: &Source<'_>, raw: &RawChanger) -> Result<Option<ChangerMacro>, ConfigError> {
    let Some(name) = &raw.changer_macro else {
        return Ok(None);
    };
    let span = name.span();
    if raw.kind.unwrap_or(ChangerKind::Manual) != ChangerKind::Magazine {
        return Err(source.error(&span, "`macro` is only for kind = \"magazine\""));
    }
    let text = name.get_ref();
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    if text.is_empty() || text.starts_with('.') || !text.chars().all(plain) {
        return Err(source.error(
            &span,
            format!(
                "`macro` is \"{text}\"; allowed: the name of a folder under `macros/` (letters, digits, `-`, `_`, `.`; not starting with a dot)"
            ),
        ));
    }
    let at = source.error(&span, "");
    Ok(Some(ChangerMacro {
        name: text.clone(),
        line: at.line,
        column: at.column,
    }))
}

fn plate_of(source: &Source<'_>, raw: &RawPlate) -> Result<PlateSpec, ConfigError> {
    Ok(PlateSpec {
        x: Mm(source.within(&raw.x, "x", COORDINATE, " mm")?),
        y: Mm(source.within(&raw.y, "y", COORDINATE, " mm")?),
        width: Mm(source.positive(&raw.width, "width", PLATE_SIZE_MAX, " mm")?),
        depth: Mm(source.positive(&raw.depth, "depth", PLATE_SIZE_MAX, " mm")?),
        thickness: Mm(source.positive(&raw.thickness, "thickness", PLATE_THICKNESS_MAX, " mm")?),
    })
}

fn axis_config(source: &Source<'_>, axis: &RawAxis) -> Result<AxisConfig, ConfigError> {
    let steps = source.positive(&axis.steps_per_mm, "steps_per_mm", STEPS_PER_MM_MAX, "")?;
    let min = source.within(&axis.travel_min, "travel_min", COORDINATE, " mm")?;
    let max = source.within(&axis.travel_max, "travel_max", COORDINATE, " mm")?;
    if min >= max {
        return Err(source.error(
            &axis.travel_max.span(),
            format!("`travel_max` {max} mm must be greater than `travel_min` {min} mm"),
        ));
    }
    Ok(AxisConfig {
        steps_per_mm: StepsPerMm(steps),
        travel_min: Mm(min),
        travel_max: Mm(max),
    })
}

fn changer_of(source: &Source<'_>, spanned: &Spanned<RawChanger>) -> Result<Changer, ConfigError> {
    let raw = spanned.get_ref();
    let header = spanned.span();
    let seconds = match &raw.change_time_s {
        Some(value) => source.within(value, "change_time_s", CHANGE_TIME_S, " s")?,
        None => 0.0,
    };
    // Seconds of at most 600 times 1e9 fit a u64 exactly enough; `as` saturates.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let change_time = Ns((seconds * 1e9).round() as u64);
    let rack_keys = [
        ("rack_x", &raw.rack_x),
        ("rack_y", &raw.rack_y),
        ("rack_z", &raw.rack_z),
        ("pitch", &raw.pitch),
    ];
    if raw.kind.unwrap_or(ChangerKind::Manual) == ChangerKind::Manual {
        if let Some((key, Some(value))) = rack_keys.iter().find(|(_, value)| value.is_some()) {
            return Err(source.error(
                &value.span(),
                format!("`{key}` is only for kind = \"magazine\""),
            ));
        }
        if let Some(slot) = raw.slot.first() {
            return Err(source.error(&slot.slot.span(), "`slot` is only for kind = \"magazine\""));
        }
        return Ok(Changer::Manual { change_time });
    }
    if raw.change_time_s.is_none() {
        return Err(source.error(
            &header,
            "missing key `change_time_s` (0 to 600 s) for kind = \"magazine\"",
        ));
    }
    let mut rack = [0.0; 4];
    for (index, (key, value)) in rack_keys.iter().enumerate() {
        let Some(value) = value else {
            return Err(source.error(
                &header,
                format!("missing key `{key}` (mm) for kind = \"magazine\""),
            ));
        };
        rack[index] = if *key == "pitch" {
            source.positive(value, key, PITCH_MAX, " mm")?
        } else {
            source.within(value, key, COORDINATE, " mm")?
        };
    }
    let slots = slots_of(source, &raw.slot, &header)?;
    Ok(Changer::Magazine {
        change_time,
        slots,
        rack: Rack {
            x: Mm(rack[0]),
            y: Mm(rack[1]),
            z: Mm(rack[2]),
            pitch: Mm(rack[3]),
        },
    })
}

fn slots_of(
    source: &Source<'_>,
    raw: &[RawSlot],
    header: &std::ops::Range<usize>,
) -> Result<Vec<Slot>, ConfigError> {
    if raw.is_empty() {
        return Err(source.error(header, "a magazine needs at least one [[changer.slot]]"));
    }
    let mut slots: Vec<Slot> = Vec::with_capacity(raw.len());
    for entry in raw {
        let slot = source.whole(&entry.slot, "slot", SLOT)?;
        let tool = source.whole(&entry.tool, "tool", TOOL)?;
        if slots.iter().any(|other| other.slot == slot) {
            return Err(source.error(
                &entry.slot.span(),
                format!("`slot` {slot} appears twice; every slot number once"),
            ));
        }
        slots.push(Slot {
            slot,
            tool: ToolNumber(tool),
        });
    }
    slots.sort_by_key(|slot| slot.slot);
    Ok(slots)
}
