//! Maps a database entry to the machine model, the setup lines of grblHAL and the facts with their origins.
//!
//! What the database does not state is an assumed value: one named constant here, shown as assumed everywhere
//! (spec 95sn, ADR 9vs7). Nothing assumed is ever reported as the vendor's.

use super::ResolveError;
use super::entry::{ControllerName, Entry};
use super::facts::Facts;
use super::wire::{FactRow, Kind, MachineFacts, Origin};
use crate::changer::Changer;
use crate::config::MachineConfig;
use crate::switch::{End, HOME_SWITCHES, Switch};
use crate::table::TableSpec;
use crate::{Axis, AxisConfig, FeedRate, Machine, Mm, SScale, StepsPerMm, Watts};

/// An acceleration in mm/s².
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Acceleration(pub f64);

/// Steps per mm of every axis: the grblHAL simulator's default and `generic-3axis`.
pub const STEPS_PER_MM: StepsPerMm = StepsPerMm(250.0);
/// Max rate of X and Y when the entry states neither `$110`/`$111` nor `max_speed`, mm/min.
pub const MAX_RATE_XY: FeedRate = FeedRate(3000.0);
/// Max rate of Z when the entry states no `$112`, mm/min.
pub const MAX_RATE_Z: FeedRate = FeedRate(1000.0);
/// Acceleration of X and Y; grblHAL's own 10 mm/s² would need 40 s to reach 25000 mm/min.
pub const ACCELERATION_XY: Acceleration = Acceleration(500.0);
/// Acceleration of Z.
pub const ACCELERATION_Z: Acceleration = Acceleration(200.0);
/// The Z travel of a laser (the focus axis), which the database has no key for.
pub const LASER_Z_TRAVEL: Mm = Mm(50.0);
/// The Z travel of a mill whose entry has no `z_travel` (the schema makes it optional; no snapshot entry lacks it).
pub const MILL_Z_TRAVEL: Mm = Mm(50.0);

/// The optical power of a laser whose entry states none, W (spec qrdr).
pub const LASER_POWER_W: Watts = Watts(10.0);
/// The S of full power (`$30`) of a laser whose entry states none (grblHAL's default).
pub const LASER_S_MAX: SScale = SScale(1000.0);
/// Whether a laser whose entry states nothing has air assist.
pub const LASER_AIR_ASSIST: bool = false;

/// The line that tells a GRBL machine runs on the grblHAL simulator.
pub const STAND_IN_LINE: &str = "GRBL machine, simulated with grblHAL (GRBL-family stand-in)";

/// The line that tells a machine whose controller we have no simulator for runs on the grblHAL simulator.
#[must_use]
pub fn stand_in_line_for(controller: &ControllerName) -> Option<String> {
    if controller.is_grblhal() {
        None
    } else if controller.is_grbl() {
        Some(STAND_IN_LINE.to_owned())
    } else {
        Some(format!(
            "{}, simulated with grblHAL (no simulator for {})",
            controller.display_name(),
            controller.as_str()
        ))
    }
}

/// The setup lines of a machine with home switches, after the twelve derived ones (spec anjs part A1): `$22=9` is `enabled`
/// and `force_set_origin` (bits 0 and 3 of `homing_settings_flags_t`), `$23=3` homes X and Y toward their low end, `$27`
/// is the pull-off, 1 mm, the distance of the switches beyond the travel ([`HOME_SWITCHES`]).
pub const HOME_LINES: [&str; 3] = ["$22=9", "$23=3", "$27=1.000"];

/// What a laser adds to [`HOME_LINES`] (spec anjs part A2): one homing cycle with X and Y (`$44` is the axis mask of the first
/// cycle, X is bit 0 and Y bit 1), no second and third cycle. Z, a laser's focus axis or a phantom one, is never homed.
pub const LASER_HOME_LINES: [&str; 3] = ["$44=3", "$45=0", "$46=0"];

/// The setup line of a machine without home switches (spec anjs part A1, Frage 8jfp): homing is off in the firmware's own
/// settings, so the firmware itself refuses `$H` (`error:5`). It follows the entry's own `[settings]`, which cannot turn
/// homing on for a machine that has nothing to home on; a scenario's `settings` come later and win.
pub const HOMING_OFF_LINE: &str = "$22=0";

/// [`HOMING_OFF_LINE`] for a machine without switches, nothing for one with.
#[must_use]
pub fn homing_off_line(machine: &Machine) -> Option<String> {
    (!machine.has_home_switches()).then(|| HOMING_OFF_LINE.to_owned())
}

/// The home switches the mapping gives a machine of this kind: a mill's three, a laser's X and Y.
pub fn home_switches(kind: Kind) -> impl Iterator<Item = (Axis, End, Mm)> {
    HOME_SWITCHES
        .into_iter()
        .filter(move |(axis, ..)| kind != Kind::Laser || axis.0 < 2)
}

/// The text of the fact row `switch_positions`: `X −1, Y −1, Z +1 mm (home)`.
#[must_use]
pub fn switch_positions_text(kind: Kind) -> String {
    let parts: Vec<String> = home_switches(kind)
        .map(|(axis, _, at)| {
            let letter = crate::switch::axis_letter(axis).to_uppercase();
            let sign = if at.0 < 0.0 { '\u{2212}' } else { '+' };
            format!("{letter} {sign}{}", crate::table::number(at.0.abs()))
        })
        .collect();
    format!("{} mm (home)", parts.join(", "))
}

/// The settings the derived lines set, in the order they are sent.
const DERIVED: [u16; 12] = [100, 101, 102, 110, 111, 112, 120, 121, 122, 130, 131, 132];

/// An entry mapped to the machine model.
#[derive(Clone, Debug, PartialEq)]
pub struct Mapped {
    /// The entry's id (without `db:`).
    pub id: String,
    /// Mill or laser.
    pub kind: Kind,
    /// The controller the database names; the simulator that runs it is always grblHAL.
    pub controller: ControllerName,
    /// The machine, its manual changer, no setter and no plate.
    pub config: MachineConfig,
    /// One row per value, in the order of the mapping table.
    pub facts: Vec<FactRow>,
    /// The `$` lines of the entry's own `[settings]` that the twelve derived lines do not cover, by number.
    own: Vec<(u16, f64)>,
    /// The twelve derived values with the entry's own settings in place, in [`DERIVED`] order.
    derived: [f64; 12],
}

impl Mapped {
    /// Maps `entry`.
    ///
    /// # Errors
    /// [`ResolveError::Placeholder`] for a placeholder, [`ResolveError::NoWorkArea`] for a combination without a work
    /// area, [`ResolveError::Invalid`] when the machine cannot be built (never for a checked entry).
    pub fn of(entry: &Entry) -> Result<Mapped, ResolveError> {
        if let Some(note) = &entry.note {
            return Err(ResolveError::Placeholder {
                id: entry.id.clone(),
                note: note.clone(),
            });
        }
        let (Some(area), Some(controller)) = (&entry.work_area, &entry.controller) else {
            let why = entry
                .work_area_conflict
                .as_ref()
                .map_or_else(String::new, |[a, b]| {
                    format!(" (the variants {a} and {b} state different ones)")
                });
            return Err(ResolveError::NoWorkArea {
                name: entry.id.clone(),
                why,
            });
        };
        let [Mm(width), Mm(depth)] = area.value;
        let z_travel = Facts::new(entry).z_travel().value();
        let steps = Facts::new(entry).steps();
        let axis = |steps: f64, min: f64, max: f64| AxisConfig {
            steps_per_mm: StepsPerMm(steps),
            travel_min: Mm(min),
            travel_max: Mm(max),
        };
        let mut machine = Machine::new(
            entry.name.clone(),
            vec![
                axis(steps[0], 0.0, width),
                axis(steps[1], 0.0, depth),
                axis(steps[2], -z_travel, 0.0),
            ],
        )?;
        if entry.kind.value == Kind::Laser {
            machine = machine.with_laser(Facts::new(entry).laser_spec());
        }
        if Facts::new(entry).has_home_switches() {
            machine = machine.with_switches(
                home_switches(entry.kind.value)
                    .map(|(axis, end, at)| Switch::home(axis, end, at))
                    .collect(),
            );
        }
        let table = entry
            .cnc
            .as_ref()
            .and_then(|cnc| cnc.table.as_ref())
            .map(|stated| stated.value);
        machine = machine.with_table(TableSpec {
            size: table,
            ..TableSpec::default()
        });
        let config = MachineConfig {
            machine,
            changer: Changer::default(),
            setter: None,
            touch_off_z: None,
            plate: None,
            changer_macro: None,
        };
        let facts = Facts::new(entry).rows();
        Ok(Mapped {
            id: entry.id.clone(),
            kind: entry.kind.value,
            controller: controller.value.clone(),
            config,
            own: own_settings(entry),
            derived: derived_values(entry, [width, depth, z_travel]),
            facts,
        })
    }

    /// The facts as `Hello.machine_facts` carries them.
    #[must_use]
    pub fn machine_facts(&self) -> MachineFacts {
        MachineFacts {
            id: format!("db:{}", self.id),
            stand_in_line: stand_in_line_for(&self.controller),
            facts: self.facts.clone(),
        }
    }

    /// The rows of an entry that are the database's own statements: what a placeholder or a combination without a work
    /// area shows; no assumed row, nothing is driven.
    #[must_use]
    pub fn stated_facts(entry: &Entry) -> Vec<FactRow> {
        let mut rows = Facts::new(entry).rows();
        rows.retain(|row| matches!(row.origin, Origin::Vendor | Origin::Own));
        rows
    }

    /// The lines grblHAL gets first: the twelve derived settings with three decimals, the entry's own `[settings]`
    /// in their place, and any own setting beyond the twelve after them in number order. A machine with home switches
    /// gets [`HOME_LINES`] after the twelve, one without gets [`HOMING_OFF_LINE`] after its own settings.
    #[must_use]
    pub fn setup_lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = DERIVED
            .iter()
            .zip(self.derived)
            .map(|(number, value)| format!("${number}={value:.3}"))
            .collect();
        if self.config.machine.has_home_switches() {
            lines.extend(HOME_LINES.iter().map(|line| (*line).to_owned()));
            if self.kind == Kind::Laser {
                lines.extend(LASER_HOME_LINES.iter().map(|line| (*line).to_owned()));
            }
        }
        lines.extend(
            self.own
                .iter()
                .map(|(number, value)| format!("${number}={value:.3}")),
        );
        lines.extend(homing_off_line(&self.config.machine));
        if let Some(laser) = self.config.machine.laser() {
            lines.extend(laser.setup_lines());
        }
        lines
    }
}

/// The entry's `[settings]` that are not among the twelve derived ones, sorted by number.
fn own_settings(entry: &Entry) -> Vec<(u16, f64)> {
    entry
        .settings
        .iter()
        .filter(|(number, _)| !DERIVED.contains(number))
        .map(|(number, value)| (*number, value.value))
        .collect()
}

/// The twelve derived values: the entry's own setting where it states one, else the mapping's.
fn derived_values(entry: &Entry, [width, depth, z_travel]: [f64; 3]) -> [f64; 12] {
    let facts = Facts::new(entry);
    let (rate_x, rate_y, rate_z) = (
        facts.rate_x().value(),
        facts.rate_y().value(),
        facts.rate_z().value(),
    );
    let [steps_x, steps_y, steps_z] = facts.steps();
    let [accel_x, accel_y, accel_z] = facts.accelerations();
    let mapped = [
        steps_x, steps_y, steps_z, rate_x, rate_y, rate_z, accel_x, accel_y, accel_z, width, depth,
        z_travel,
    ];
    let mut out = mapped;
    for (slot, number) in out.iter_mut().zip(DERIVED) {
        if let Some(own) = entry.setting(number) {
            *slot = own.value;
        }
    }
    out
}
