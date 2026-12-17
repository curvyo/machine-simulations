//! One entry of the machine database as schema 1 states it: every value with the source and place it comes from.

use super::wire::{Kind, VariantChoice};
use serde::{Deserialize, Serialize};

use crate::{FeedRate, Mm, SScale, Watts};

/// A document an entry's values come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntrySource {
    /// The id the values name (`own` marks the maintainer's own measurements).
    pub id: String,
    /// The document's title.
    pub title: String,
    /// Its URL; only `own` may lack one.
    pub url: Option<String>,
}

/// A value and where it comes from.
#[derive(Clone, Debug, PartialEq)]
pub struct Sourced<T> {
    /// The value.
    pub value: T,
    /// Index of the source in [`Entry::sources`].
    pub source: usize,
    /// Where in the source (page, section).
    pub at: String,
}

/// A wavelength in nanometres.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Nanometres(pub f64);

/// A spindle speed in revolutions per minute; fractions are allowed, so not [`crate::SpindleS`] (thousandths of S).
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct SpindleRpm(pub f64);

/// The `[laser]` table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaserValues {
    /// Optical power in watts.
    pub optical_power_w: Option<Sourced<Watts>>,
    /// Wavelength in nanometres.
    pub wavelength_nm: Option<Sourced<Nanometres>>,
    /// `$30`: the S value of full power.
    pub s_max: Option<Sourced<SScale>>,
    /// Air assist fitted.
    pub air_assist: Option<Sourced<bool>>,
}

/// The `[cnc]` table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CncValues {
    /// Z travel in mm, above 0.
    pub z_travel: Option<Sourced<Mm>>,
    /// Spindle speed range in rpm.
    pub spindle_rpm: Option<Sourced<[SpindleRpm; 2]>>,
    /// The clamping surface, X and Y in mm (read and carried; drawn by part B of spec mr92).
    pub table: Option<Sourced<[Mm; 2]>>,
}

/// The name of the controller an entry runs on: lower case `a-z 0-9 -`, 2 to 32 characters, as the database allows.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ControllerName(String);

impl ControllerName {
    /// The name, or `None` when it does not have the database's shape.
    #[must_use]
    pub fn new(text: &str) -> Option<ControllerName> {
        let mut bytes = text.bytes();
        let first = bytes.next()?;
        let shape = (2..=32).contains(&text.len())
            && (first.is_ascii_lowercase() || first.is_ascii_digit())
            && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        shape.then(|| ControllerName(text.to_owned()))
    }

    /// The name as the database writes it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this is `grbl`, which runs on the grblHAL simulator as the GRBL-family stand-in.
    #[must_use]
    pub fn is_grbl(&self) -> bool {
        self.0 == "grbl"
    }

    /// Whether this is `grblhal`, the simulated controller itself.
    #[must_use]
    pub fn is_grblhal(&self) -> bool {
        self.0 == "grblhal"
    }

    /// What the database's `SCHEMA.md` calls the controller (`Redline CNC controller`); the name itself when it is not
    /// listed there.
    #[must_use]
    pub fn display_name(&self) -> &str {
        match self.0.as_str() {
            "grbl" => "Grbl",
            "grblhal" => "grblHAL",
            "fluidnc" => "FluidNC",
            "linuxcnc" => "LinuxCNC",
            "mach3" => "Mach3",
            "mach4" => "Mach4",
            "masso" => "MASSO",
            "redline" => "Redline CNC controller",
            "buildbotics" => "Buildbotics",
            "carbide-motion" => "Carbide 3D controller",
            "ruida" => "Ruida",
            "marlin" => "Marlin",
            "smoothieware" => "Smoothieware",
            "ezcad" => "EZCAD",
            other => other,
        }
    }
}

/// The `[connection]` table: a hint, never a setting.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConnectionValues {
    /// `usb-serial`, `tcp` or `wifi`.
    pub transport: Option<Sourced<String>>,
    /// Baud rate.
    pub baud: Option<Sourced<u32>>,
}

/// The `[tool_change]` table (read, not applied yet).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolChangeValues {
    /// `manual`, `sensor`, `plate` or `changer`.
    pub scenario: Option<Sourced<String>>,
    /// X, Y, Z of the length sensor in the vendor's machine coordinates.
    pub sensor: Option<Sourced<[Mm; 3]>>,
}

/// One machine of the database, read and checked: an entry without variants, one combination of an entry with
/// variants, or a placeholder.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The id: the file's stem, or `<stem>--<variant>--<variant>` for a combination.
    pub id: String,
    /// The machine's name, brand included; `<name> (<variant name>, <variant name>)` for a combination.
    pub name: String,
    /// The maker.
    pub vendor: String,
    /// The documents.
    pub sources: Vec<EntrySource>,
    /// Mill or laser.
    pub kind: Sourced<Kind>,
    /// Why it is a placeholder (`status = "placeholder"`): known to exist, not yet described, never driven.
    pub note: Option<String>,
    /// The controller; a placeholder may lack it.
    pub controller: Option<Sourced<ControllerName>>,
    /// X and Y of the work area in mm; a placeholder may lack it, and so may a combination whose variants disagree.
    pub work_area: Option<Sourced<[Mm; 2]>>,
    /// The fastest travel the vendor states, mm/min.
    pub max_speed: Option<Sourced<FeedRate>>,
    /// Limit switches fitted.
    pub homing: Option<Sourced<bool>>,
    /// `[laser]`, for a laser only.
    pub laser: Option<LaserValues>,
    /// `[cnc]`, for a mill only.
    pub cnc: Option<CncValues>,
    /// `[connection]`.
    pub connection: ConnectionValues,
    /// `[tool_change]`, for a mill only.
    pub tool_change: Option<ToolChangeValues>,
    /// `[settings]`: the vendor's `$` values, sorted by number.
    pub settings: Vec<(u16, Sourced<f64>)>,
    /// The entry a combination belongs to (the file's stem); `None` for an entry without variants and a placeholder.
    pub base: Option<String>,
    /// The chosen variants of a combination in axis order; empty otherwise.
    pub variants: Vec<VariantChoice>,
    /// True for the default combination of an entry (the first variant of every axis) and for every other machine.
    pub default: bool,
    /// The names of two chosen variants that state different work areas, which leaves the work area unknown.
    pub work_area_conflict: Option<[String; 2]>,
}

impl Entry {
    /// The source a value names.
    #[must_use]
    pub fn source_of<T>(&self, value: &Sourced<T>) -> &EntrySource {
        // invariant: the reader only builds values whose `source` indexes `sources`.
        &self.sources[value.source]
    }

    /// Whether this is a placeholder.
    #[must_use]
    pub fn is_placeholder(&self) -> bool {
        self.note.is_some()
    }

    /// The vendor's value of setting `$number`, if the entry states it.
    #[must_use]
    pub fn setting(&self, number: u16) -> Option<&Sourced<f64>> {
        self.settings
            .iter()
            .find(|(n, _)| *n == number)
            .map(|(_, value)| value)
    }
}

/// The values a table set states: an entry's own or one variant's (a variant states no `kind`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Values {
    pub controller: Option<Sourced<ControllerName>>,
    pub work_area: Option<Sourced<[Mm; 2]>>,
    pub max_speed: Option<Sourced<FeedRate>>,
    pub homing: Option<Sourced<bool>>,
    pub laser: Option<LaserValues>,
    pub cnc: Option<CncValues>,
    pub connection: ConnectionValues,
    pub tool_change: Option<ToolChangeValues>,
    pub settings: Vec<(u16, Sourced<f64>)>,
}

/// One `[[variants]]` item.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Variant {
    pub axis: String,
    pub id: String,
    pub name: String,
    pub values: Values,
}
