//! The machine file: name, the X, Y and Z axes, the tool changer, and the tool setter and touch plate.

use serde::Deserialize;
use serde::de::IgnoredAny;
use toml::Spanned;

use super::laser::{RawLaser, kind_of, laser_of};
use super::table::{RawTable, table_of};
use super::{ConfigError, Source};
use crate::changer::{Changer, ChangerKind, Rack, Slot};
use crate::job::Point;
use crate::probe::{DISC_RADIUS_MAX, PlateSpec, ToolSetter};
use crate::switch::{Contact, End, Kind, SWITCH_ZONE, Switch};
use crate::{Axis, AxisConfig, Machine, MachineKind, Mm, Ns, StepsPerMm, ToolNumber};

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
    /// The touch plate, if the file has `[touch_plate]`; its top is known once the stock is.
    pub plate: Option<PlateSpec>,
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
struct RawAxis {
    steps_per_mm: Spanned<f64>,
    travel_min: Spanned<f64>,
    travel_max: Spanned<f64>,
    /// Where the axis stands at power-on (spec anjs part A1).
    start: Option<Spanned<f64>>,
    /// The low end's switch is pressed at this position and below.
    limit_min: Option<Spanned<f64>>,
    /// The high end's switch is pressed at this position and above.
    limit_max: Option<Spanned<f64>>,
    limit_contact: Option<Spanned<String>>,
    /// A shut-off switch at the low end: it takes the power from the motors (spec anjs part A2).
    stop_min: Option<Spanned<f64>>,
    /// A shut-off switch at the high end.
    stop_max: Option<Spanned<f64>>,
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
    machine = machine.with_starts(starts).with_switches(switches);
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
    let plate = raw
        .touch_plate
        .as_ref()
        .map(|plate| plate_of(&source, plate.get_ref()))
        .transpose()?;
    Ok(MachineConfig {
        machine,
        changer,
        setter,
        plate,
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

/// The power-on position of every axis and the switches of the axes that have `limit_min`, `limit_max`, `stop_min` or
/// `stop_max` (spec anjs parts A1 and A2). A switch may lie up to [`SWITCH_ZONE`] beyond the travel's end; the start stays
/// inside the travel.
fn switches_of(
    source: &Source<'_>,
    raw: &[Option<&RawAxis>],
    axes: &[AxisConfig],
) -> Result<(Vec<Mm>, Vec<Switch>), ConfigError> {
    let mut starts = Vec::new();
    let mut switches: Vec<Switch> = Vec::new();
    // The Z of a laser without `[axis.z]` is absent in `raw` and in `axes` alike.
    for (index, (raw, axis)) in raw.iter().flatten().zip(axes).enumerate() {
        // At most three axes.
        let number = u8::try_from(index).unwrap_or(0);
        let travel = (axis.travel_min.0, axis.travel_max.0);
        let start = match &raw.start {
            Some(start) => source.within(start, "start", travel, " mm")?,
            None => 0.0,
        };
        starts.push(Mm(start));
        let zone = (travel.0 - SWITCH_ZONE.0, travel.1 + SWITCH_ZONE.0);
        let contact = match &raw.limit_contact {
            Some(contact) => contact_of(source, contact, raw)?,
            None => Contact::No,
        };
        for (kind, low, high) in [
            (
                Kind::Limit,
                ("limit_min", &raw.limit_min),
                ("limit_max", &raw.limit_max),
            ),
            (
                Kind::Stop,
                ("stop_min", &raw.stop_min),
                ("stop_max", &raw.stop_max),
            ),
        ] {
            let found = [ends_of(source, low, zone)?, ends_of(source, high, zone)?];
            if let ([Some(min), Some(max)], Some(at)) = (found, high.1)
                && max <= min
            {
                return Err(source.error(
                    &at.span(),
                    format!("`{}` {max} mm must be above `{}` {min} mm", high.0, low.0),
                ));
            }
            for (end, at) in [(End::Min, found[0]), (End::Max, found[1])] {
                if let Some(at) = at {
                    // One marker and one `Switch` message per end of an axis: a shut-off switch has the other end.
                    if kind == Kind::Stop
                        && switches
                            .iter()
                            .any(|other| other.axis == Axis(number) && other.end == end)
                    {
                        let key = if end == End::Min {
                            "stop_min"
                        } else {
                            "stop_max"
                        };
                        let (own, own_key): (&Option<Spanned<f64>>, &str) = if end == End::Min {
                            (&raw.stop_min, "limit_min")
                        } else {
                            (&raw.stop_max, "limit_max")
                        };
                        let span = own.as_ref().map_or(0..0, Spanned::span);
                        return Err(source.error(
                            &span,
                            format!("`{key}` is at the same end of the axis as `{own_key}`; a limit switch and a shut-off switch need different ends"),
                        ));
                    }
                    switches.push(Switch {
                        axis: Axis(number),
                        end,
                        at: Mm(at),
                        kind,
                        contact,
                    });
                }
            }
        }
    }
    Ok((starts, switches))
}

/// The position of one switch key when it is there and inside the switch zone.
fn ends_of(
    source: &Source<'_>,
    (key, value): (&'static str, &Option<Spanned<f64>>),
    zone: (f64, f64),
) -> Result<Option<f64>, ConfigError> {
    value
        .as_ref()
        .map(|value| source.within(value, key, zone, " mm"))
        .transpose()
}

/// `limit_contact`: `"no"`, or `"nc"` on an axis that has a limit switch to carry it (a shut-off switch has no contact
/// field in the inputs file; it shares the one limit input of its axis).
fn contact_of(
    source: &Source<'_>,
    contact: &Spanned<String>,
    raw: &RawAxis,
) -> Result<Contact, ConfigError> {
    match contact.get_ref().as_str() {
        "no" => Ok(Contact::No),
        "nc" if raw.limit_min.is_some() || raw.limit_max.is_some() => Ok(Contact::Nc),
        "nc" => Err(source.error(
            &contact.span(),
            "`limit_contact` \"nc\" needs `limit_min` or `limit_max` on the axis",
        )),
        other => Err(source.error(
            &contact.span(),
            format!("`limit_contact` is \"{other}\"; allowed: \"no\" or \"nc\""),
        )),
    }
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
