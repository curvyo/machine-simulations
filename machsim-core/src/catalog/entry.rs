//! One entry of the machine database as schema 1 states it: every value with the source and place it comes from.

use super::wire::{ControllerKind, Kind};
use crate::{FeedRate, Mm};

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

/// An optical power in watts.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Watts(pub f64);

/// A wavelength in nanometres.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Nanometres(pub f64);

/// A spindle speed in revolutions per minute; fractions are allowed, so not [`crate::Rpm`], which counts whole ones.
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
    pub s_max: Option<Sourced<f64>>,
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

/// A machine of the database, read and checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The id: the file's stem.
    pub id: String,
    /// The machine's name, brand included.
    pub name: String,
    /// The maker.
    pub vendor: String,
    /// The documents.
    pub sources: Vec<EntrySource>,
    /// Mill or laser.
    pub kind: Sourced<Kind>,
    /// The controller family.
    pub controller: Sourced<ControllerKind>,
    /// X and Y of the work area in mm.
    pub work_area: Sourced<[Mm; 2]>,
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
}

impl Entry {
    /// The source a value names.
    #[must_use]
    pub fn source_of<T>(&self, value: &Sourced<T>) -> &EntrySource {
        // invariant: the reader only builds values whose `source` indexes `sources`.
        &self.sources[value.source]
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
