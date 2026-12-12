//! The machine file: name, the X, Y and Z axes, and the tool changer.

use serde::Deserialize;
use serde::de::IgnoredAny;
use toml::Spanned;

use super::{ConfigError, Source};
use crate::changer::{Changer, ChangerKind, Rack, Slot};
use crate::{AxisConfig, Machine, Mm, Ns, StepsPerMm, ToolNumber};

/// Limits of the machine file (Proposal, spec ed3f): steps per mm, travel and rack coordinates (mm), change time (s).
const STEPS_PER_MM_MAX: f64 = 100_000.0;
const COORDINATE: (f64, f64) = (-100_000.0, 100_000.0);
const CHANGE_TIME_S: (f64, f64) = (0.0, 600.0);
const PITCH_MAX: f64 = 10_000.0;
const SLOT: (u32, u32) = (1, 99);
const TOOL: (u32, u32) = (1, 99);

/// A machine file's values.
#[derive(Clone, Debug, PartialEq)]
pub struct MachineConfig {
    /// The axes X, Y, Z.
    pub machine: Machine,
    /// The tool changer.
    pub changer: Changer,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMachine {
    #[serde(rename = "format_version")]
    _format_version: IgnoredAny,
    name: String,
    axis: RawAxes,
    changer: Option<Spanned<RawChanger>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAxes {
    x: RawAxis,
    y: RawAxis,
    z: RawAxis,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAxis {
    steps_per_mm: Spanned<f64>,
    travel_min: Spanned<f64>,
    travel_max: Spanned<f64>,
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
    let axes = [&raw.axis.x, &raw.axis.y, &raw.axis.z]
        .into_iter()
        .map(|axis| axis_config(&source, axis))
        .collect::<Result<Vec<_>, _>>()?;
    let changer = match &raw.changer {
        None => Changer::default(),
        Some(changer) => changer_of(&source, changer)?,
    };
    // invariant: the axes were checked above with the same rules as `Machine::new`.
    let machine =
        Machine::new(raw.name, axes).map_err(|error| source.error(&(0..0), error.to_string()))?;
    Ok(MachineConfig { machine, changer })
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
