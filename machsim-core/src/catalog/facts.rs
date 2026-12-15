//! The rows of the facts panel: every value of a mapped machine with where it comes from.

use super::entry::{Entry, Sourced};
use super::map::{
    ACCELERATION_XY, ACCELERATION_Z, LASER_Z_TRAVEL, MAX_RATE_XY, MAX_RATE_Z, MILL_Z_TRAVEL,
    STEPS_PER_MM,
};
use super::wire::{FactRow, Kind, Origin};

/// The text of a value that is not stated.
const NOT_STATED: &str = "not stated";

/// A value of the mapping: stated by the entry or assumed.
pub(super) enum Pick<'a> {
    /// The entry states it.
    Stated(&'a Sourced<f64>),
    /// Ours: the value and the constant's name.
    Assumed(f64, &'static str),
}

impl Pick<'_> {
    /// The number.
    pub(super) fn value(&self) -> f64 {
        match self {
            Pick::Stated(sourced) => sourced.value,
            Pick::Assumed(value, _) => *value,
        }
    }
}

/// The mapping's values for one entry.
pub(super) struct Facts<'a> {
    entry: &'a Entry,
}

/// A number without a trailing `.0`.
fn n(value: f64) -> String {
    format!("{value}")
}

fn yes(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

impl<'a> Facts<'a> {
    pub(super) fn new(entry: &'a Entry) -> Facts<'a> {
        Facts { entry }
    }

    /// X max rate: `$110`, else `max_speed`, else [`MAX_RATE_XY`].
    pub(super) fn rate_x(&self) -> Pick<'a> {
        self.rate_xy(110)
    }

    /// Y max rate: `$111`, else `max_speed`, else [`MAX_RATE_XY`].
    pub(super) fn rate_y(&self) -> Pick<'a> {
        self.rate_xy(111)
    }

    fn rate_xy(&self, setting: u16) -> Pick<'a> {
        match self
            .entry
            .setting(setting)
            .or(self.entry.max_speed.as_ref())
        {
            Some(stated) => Pick::Stated(stated),
            None => Pick::Assumed(MAX_RATE_XY.0, "MAX_RATE_XY"),
        }
    }

    /// Z max rate: `$112`, else [`MAX_RATE_Z`].
    pub(super) fn rate_z(&self) -> Pick<'a> {
        match self.entry.setting(112) {
            Some(stated) => Pick::Stated(stated),
            None => Pick::Assumed(MAX_RATE_Z.0, "MAX_RATE_Z"),
        }
    }

    /// Z travel: the mill's `z_travel`, else the assumed one.
    pub(super) fn z_travel(&self) -> Pick<'a> {
        let stated = self
            .entry
            .cnc
            .as_ref()
            .and_then(|cnc| cnc.z_travel.as_ref());
        match (stated, self.entry.kind.value) {
            (Some(stated), _) => Pick::Stated(stated),
            (None, Kind::Laser) => Pick::Assumed(LASER_Z_TRAVEL.0, "LASER_Z_TRAVEL"),
            (None, Kind::Cnc) => Pick::Assumed(MILL_Z_TRAVEL.0, "MILL_Z_TRAVEL"),
        }
    }

    /// A row of a value that comes from `from`: the vendor's, or the maintainer's own measurement.
    fn sourced<T>(&self, key: &str, value: String, from: &Sourced<T>) -> FactRow {
        let source = self.entry.source_of(from);
        FactRow {
            key: key.to_owned(),
            value,
            origin: if source.id == "own" {
                Origin::Own
            } else {
                Origin::Vendor
            },
            source: Some(source.id.clone()),
            title: Some(source.title.clone()),
            url: source.url.clone(),
            at: Some(from.at.clone()),
            constant: None,
        }
    }

    fn assumed(key: &str, value: String, constant: &str) -> FactRow {
        FactRow {
            key: key.to_owned(),
            value,
            origin: Origin::Assumed,
            source: None,
            title: None,
            url: None,
            at: None,
            constant: Some(constant.to_owned()),
        }
    }

    fn unstated(key: &str) -> FactRow {
        FactRow {
            key: key.to_owned(),
            value: NOT_STATED.to_owned(),
            origin: Origin::Unstated,
            source: None,
            title: None,
            url: None,
            at: None,
            constant: None,
        }
    }

    /// The row of a value the entry may state: sourced when it does, unstated when it does not.
    fn stated<T>(
        &self,
        key: &str,
        from: Option<&Sourced<T>>,
        show: impl Fn(&T) -> String,
    ) -> FactRow {
        match from {
            Some(from) => self.sourced(key, show(&from.value), from),
            None => Facts::unstated(key),
        }
    }

    fn pick(&self, key: &str, pick: &Pick<'_>, show: impl Fn(f64) -> String) -> FactRow {
        match pick {
            Pick::Stated(from) => self.sourced(key, show(from.value), from),
            Pick::Assumed(value, constant) => Facts::assumed(key, show(*value), constant),
        }
    }

    /// All rows, in the order of the mapping table of spec 95sn.
    pub(super) fn rows(&self) -> Vec<FactRow> {
        let entry = self.entry;
        let [width, depth] = entry.work_area.value;
        let range = |max: f64| format!("0..{} mm", n(max));
        let mut rows = vec![
            self.sourced("kind", entry.kind.value.name().to_owned(), &entry.kind),
            self.sourced(
                "controller",
                entry.controller.value.name().to_owned(),
                &entry.controller,
            ),
            self.sourced("travel_x", range(width), &entry.work_area),
            self.sourced("travel_y", range(depth), &entry.work_area),
            self.pick("travel_z", &self.z_travel(), |z| format!("{}..0 mm", n(-z))),
            Facts::assumed(
                "steps_per_mm",
                format!("{} steps/mm", n(STEPS_PER_MM.0)),
                "STEPS_PER_MM",
            ),
        ];
        let rate = |value: f64| format!("{} mm/min", n(value));
        rows.push(self.pick("max_rate_x", &self.rate_x(), rate));
        rows.push(self.pick("max_rate_y", &self.rate_y(), rate));
        rows.push(self.pick("max_rate_z", &self.rate_z(), rate));
        rows.push(Facts::assumed(
            "acceleration_xy",
            format!("{} mm/s²", n(ACCELERATION_XY.0)),
            "ACCELERATION_XY",
        ));
        rows.push(Facts::assumed(
            "acceleration_z",
            format!("{} mm/s²", n(ACCELERATION_Z.0)),
            "ACCELERATION_Z",
        ));
        rows.push(Facts::assumed(
            "changer",
            "manual, change time 0 s".to_owned(),
            "CHANGER",
        ));
        rows.push(Facts::assumed(
            "tool_setter",
            "none".to_owned(),
            "NO_SETTER",
        ));
        rows.push(Facts::assumed("touch_plate", "none".to_owned(), "NO_PLATE"));
        rows.push(
            self.stated("limit_switches", entry.homing.as_ref(), |fitted| {
                if *fitted { "fitted" } else { "not fitted" }.to_owned()
            }),
        );
        rows.extend(self.kind_rows());
        rows.push(self.stated(
            "transport",
            entry.connection.transport.as_ref(),
            Clone::clone,
        ));
        rows.push(self.stated("baud", entry.connection.baud.as_ref(), |baud| {
            format!("{baud} baud")
        }));
        if let Some(change) = &entry.tool_change {
            rows.push(self.stated(
                "tool_change_scenario",
                change.scenario.as_ref(),
                Clone::clone,
            ));
            rows.push(
                self.stated("tool_change_sensor", change.sensor.as_ref(), |[x, y, z]| {
                    format!("[{}, {}, {}] mm", n(*x), n(*y), n(*z))
                }),
            );
        }
        rows
    }

    /// The spindle of a mill, or the laser's values.
    fn kind_rows(&self) -> Vec<FactRow> {
        let entry = self.entry;
        if entry.kind.value == Kind::Cnc {
            let spindle = entry.cnc.as_ref().and_then(|cnc| cnc.spindle_rpm.as_ref());
            return vec![self.stated("spindle_rpm", spindle, |[min, max]| {
                format!("{}..{} rpm", n(*min), n(*max))
            })];
        }
        let laser = entry.laser.as_ref();
        vec![
            self.stated(
                "optical_power_w",
                laser.and_then(|l| l.optical_power_w.as_ref()),
                |watts| format!("{} W", n(*watts)),
            ),
            self.stated(
                "wavelength_nm",
                laser.and_then(|l| l.wavelength_nm.as_ref()),
                |nm| format!("{} nm", n(*nm)),
            ),
            self.stated("s_max", laser.and_then(|l| l.s_max.as_ref()), |s| n(*s)),
            self.stated(
                "air_assist",
                laser.and_then(|l| l.air_assist.as_ref()),
                |fitted| yes(*fitted).to_owned(),
            ),
        ]
    }
}
