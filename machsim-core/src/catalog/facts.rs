//! The rows of the facts panel: every value of a mapped machine with where it comes from.

use super::entry::{Entry, Nanometres, Sourced, SpindleRpm};
use super::map::{
    ACCELERATION_XY, ACCELERATION_Z, LASER_AIR_ASSIST, LASER_POWER_W, LASER_S_MAX, LASER_Z_TRAVEL,
    MAX_RATE_XY, MAX_RATE_Z, MILL_Z_TRAVEL, STEPS_PER_MM,
};
use super::wire::{FactRow, Kind, Origin};
use crate::table::TABLE_MARGIN;
use crate::{LaserSpec, Mm, SScale, Watts};

/// The text of a value that is not stated.
const NOT_STATED: &str = "not stated";

/// A value of the mapping: stated by the entry or assumed.
pub(super) enum Pick<'a> {
    /// The entry states it: the number and where.
    Stated {
        value: f64,
        source: usize,
        at: &'a str,
    },
    /// Ours: the value and the constant's name.
    Assumed(f64, &'static str),
}

impl<'a> Pick<'a> {
    fn of<T>(from: &'a Sourced<T>, value: f64) -> Pick<'a> {
        Pick::Stated {
            value,
            source: from.source,
            at: &from.at,
        }
    }

    /// The number.
    pub(super) fn value(&self) -> f64 {
        match self {
            Pick::Stated { value, .. } | Pick::Assumed(value, _) => *value,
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
        let own = self.entry.setting(setting);
        let max = self.entry.max_speed.as_ref();
        match (own, max) {
            (Some(stated), _) => Pick::of(stated, stated.value),
            (None, Some(stated)) => Pick::of(stated, stated.value.0),
            (None, None) => Pick::Assumed(MAX_RATE_XY.0, "MAX_RATE_XY"),
        }
    }

    /// Z max rate: `$112`, else [`MAX_RATE_Z`].
    pub(super) fn rate_z(&self) -> Pick<'a> {
        match self.entry.setting(112) {
            Some(stated) => Pick::of(stated, stated.value),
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
            (Some(stated), _) => Pick::of(stated, stated.value.0),
            (None, Kind::Laser) => Pick::Assumed(LASER_Z_TRAVEL.0, "LASER_Z_TRAVEL"),
            (None, Kind::Cnc) => Pick::Assumed(MILL_Z_TRAVEL.0, "MILL_Z_TRAVEL"),
        }
    }

    /// The laser's optical power: the entry's, else [`LASER_POWER_W`].
    fn laser_power(&self) -> Pick<'a> {
        match self
            .entry
            .laser
            .as_ref()
            .and_then(|l| l.optical_power_w.as_ref())
        {
            Some(stated) => Pick::of(stated, stated.value.0),
            None => Pick::Assumed(LASER_POWER_W.0, "LASER_POWER_W"),
        }
    }

    /// The S of full power: the entry's, else [`LASER_S_MAX`].
    fn laser_s_max(&self) -> Pick<'a> {
        match self.entry.laser.as_ref().and_then(|l| l.s_max.as_ref()) {
            Some(stated) => Pick::of(stated, stated.value.0),
            None => Pick::Assumed(LASER_S_MAX.0, "LASER_S_MAX"),
        }
    }

    /// Air assist: the entry's, else [`LASER_AIR_ASSIST`]; the source when stated.
    fn laser_air_assist(&self) -> (bool, Option<&'a Sourced<bool>>) {
        match self
            .entry
            .laser
            .as_ref()
            .and_then(|l| l.air_assist.as_ref())
        {
            Some(stated) => (stated.value, Some(stated)),
            None => (LASER_AIR_ASSIST, None),
        }
    }

    /// The laser head of a laser entry (linear power curve).
    pub(super) fn laser_spec(&self) -> LaserSpec {
        LaserSpec {
            power_w: Watts(self.laser_power().value()),
            s_max: SScale(self.laser_s_max().value()),
            curve: None,
            air_assist: self.laser_air_assist().0,
            s_max_assumed: false,
            air_assist_assumed: false,
        }
    }

    /// A row of a value that comes from `from`: the vendor's, or the maintainer's own measurement.
    fn sourced<T>(&self, key: &str, value: String, from: &Sourced<T>) -> FactRow {
        self.sourced_at(key, value, from.source, &from.at)
    }

    fn sourced_at(&self, key: &str, value: String, source: usize, at: &str) -> FactRow {
        let source = &self.entry.sources[source];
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
            at: Some(at.to_owned()),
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
            Pick::Stated { value, source, at } => self.sourced_at(key, show(*value), *source, at),
            Pick::Assumed(value, constant) => Facts::assumed(key, show(*value), constant),
        }
    }

    /// The values of the settings `numbers` (x, y, z order), the entry's own where it states them, else `assumed`; with
    /// the source of the first stated one.
    fn per_axis<const N: usize>(
        &self,
        numbers: [u16; N],
        assumed: f64,
    ) -> ([f64; N], Option<&'a Sourced<f64>>) {
        let stated = numbers.map(|number| self.entry.setting(number));
        (
            stated.map(|own| own.map_or(assumed, |own| own.value)),
            stated.into_iter().flatten().next(),
        )
    }

    /// Steps per mm of X, Y and Z: `$100` to `$102`, else [`STEPS_PER_MM`].
    pub(super) fn steps(&self) -> [f64; 3] {
        self.per_axis([100, 101, 102], STEPS_PER_MM.0).0
    }

    /// Acceleration of X, Y and Z: `$120` to `$122`, else [`ACCELERATION_XY`] and [`ACCELERATION_Z`].
    pub(super) fn accelerations(&self) -> [f64; 3] {
        let [x, y] = self.per_axis([120, 121], ACCELERATION_XY.0).0;
        let [z] = self.per_axis([122], ACCELERATION_Z.0).0;
        [x, y, z]
    }

    /// The row of a value of several axes: sourced when the entry states any of them, else assumed.
    fn axes_row(
        &self,
        key: &str,
        (values, from): (&[f64], Option<&Sourced<f64>>),
        (names, unit, constant): (&[&str], &str, &str),
    ) -> FactRow {
        let text = if values.iter().all(|v| (v - values[0]).abs() < f64::EPSILON) {
            format!("{} {unit}", n(values[0]))
        } else {
            let parts: Vec<String> = names
                .iter()
                .zip(values)
                .map(|(axis, v)| format!("{axis} {}", n(*v)))
                .collect();
            format!("{} {unit}", parts.join(", "))
        };
        match from {
            Some(from) => self.sourced(key, text, from),
            None => Facts::assumed(key, text, constant),
        }
    }

    /// All rows, in the order of the mapping table of spec 95sn.
    pub(super) fn rows(&self) -> Vec<FactRow> {
        let mut rows = self.travel_rows();
        rows.extend(self.table_rows());
        rows.extend(self.motion_rows());
        rows.extend(self.equipment_rows());
        rows.extend(self.kind_rows());
        rows.extend(self.connection_rows());
        rows
    }

    /// Kind, controller and the three travels.
    fn travel_rows(&self) -> Vec<FactRow> {
        let entry = self.entry;
        let area = entry.work_area.as_ref();
        let range = |max: f64| format!("0..{} mm", n(max));
        vec![
            self.sourced("kind", entry.kind.value.name().to_owned(), &entry.kind),
            self.stated("controller", entry.controller.as_ref(), |controller| {
                controller.as_str().to_owned()
            }),
            self.stated("travel_x", area, |[Mm(width), _]| range(*width)),
            self.stated("travel_y", area, |[_, Mm(depth)]| range(*depth)),
            self.pick("travel_z", &self.z_travel(), |z| format!("{}..0 mm", n(-z))),
        ]
    }

    /// The table: its size (the entry's `cnc.table` or the travel plus the margin), where the travel lies on it and, for a
    /// mill, its top. Without a work area only a stated size has a row.
    fn table_rows(&self) -> Vec<FactRow> {
        let entry = self.entry;
        let stated = entry.cnc.as_ref().and_then(|cnc| cnc.table.as_ref());
        let area = entry.work_area.as_ref().map(|area| area.value);
        let mut rows = Vec::new();
        let size = match (stated, area) {
            (Some(stated), _) => {
                let [Mm(x), Mm(y)] = stated.value;
                rows.push(self.sourced("table", format!("{} × {} mm", n(x), n(y)), stated));
                Some([x, y])
            }
            (None, Some([Mm(width), Mm(depth)])) => {
                let margin = TABLE_MARGIN.0;
                let size = [width + 2.0 * margin, depth + 2.0 * margin];
                let text = format!("{} × {} mm", n(size[0]), n(size[1]));
                rows.push(Facts::assumed("table", text, "TABLE_MARGIN"));
                Some(size)
            }
            (None, None) => None,
        };
        let (Some(size), Some([Mm(width), Mm(depth)])) = (size, area) else {
            return rows;
        };
        let offset = format!(
            "{}, {} mm",
            n((size[0] - width) / 2.0),
            n((size[1] - depth) / 2.0)
        );
        rows.push(Facts::assumed("table_offset", offset, "TABLE_CENTRED"));
        if entry.kind.value == Kind::Cnc {
            let top = format!("{} mm", n(-self.z_travel().value()));
            rows.push(Facts::assumed(
                "table_top_z",
                top,
                "TABLE_TOP_AT_TRAVEL_MIN",
            ));
        }
        rows
    }

    /// Steps, rates and accelerations.
    fn motion_rows(&self) -> Vec<FactRow> {
        let rate = |value: f64| format!("{} mm/min", n(value));
        let (steps, accel) = (self.steps(), self.accelerations());
        let xyz = ["x", "y", "z"];
        vec![
            self.axes_row(
                "steps_per_mm",
                (&steps, self.per_axis([100, 101, 102], 0.0).1),
                (&xyz, "steps/mm", "STEPS_PER_MM"),
            ),
            self.pick("max_rate_x", &self.rate_x(), rate),
            self.pick("max_rate_y", &self.rate_y(), rate),
            self.pick("max_rate_z", &self.rate_z(), rate),
            self.axes_row(
                "acceleration_xy",
                (&accel[..2], self.per_axis([120, 121], 0.0).1),
                (&xyz[..2], "mm/s²", "ACCELERATION_XY"),
            ),
            self.axes_row(
                "acceleration_z",
                (&accel[2..], self.per_axis([122], 0.0).1),
                (&xyz[2..], "mm/s²", "ACCELERATION_Z"),
            ),
        ]
    }

    /// The changer, the setter, the plate and the limit switches.
    fn equipment_rows(&self) -> Vec<FactRow> {
        let mut rows = vec![
            Facts::assumed("changer", "manual, change time 0 s".to_owned(), "CHANGER"),
            Facts::assumed("tool_setter", "none".to_owned(), "NO_SETTER"),
            Facts::assumed("touch_plate", "none".to_owned(), "NO_PLATE"),
            self.stated("limit_switches", self.entry.homing.as_ref(), |fitted| {
                if *fitted { "fitted" } else { "not fitted" }.to_owned()
            }),
        ];
        if self.has_home_switches() {
            rows.push(Facts::assumed(
                "switch_positions",
                super::map::switch_positions_text(self.entry.kind.value),
                "HOME_SWITCHES",
            ));
        }
        rows
    }

    /// Whether the mapping gives the machine home switches: a mill or a laser whose entry says it has limit switches (spec
    /// anjs parts A1 and A2).
    pub(super) fn has_home_switches(&self) -> bool {
        matches!(self.entry.kind.value, Kind::Cnc | Kind::Laser)
            && self
                .entry
                .homing
                .as_ref()
                .is_some_and(|homing| homing.value)
    }

    /// The connection hints and the tool change of a mill.
    fn connection_rows(&self) -> Vec<FactRow> {
        let entry = self.entry;
        let mut rows = vec![
            self.stated(
                "transport",
                entry.connection.transport.as_ref(),
                Clone::clone,
            ),
            self.stated("baud", entry.connection.baud.as_ref(), |baud| {
                format!("{baud} baud")
            }),
        ];
        if let Some(change) = &entry.tool_change {
            rows.push(self.stated(
                "tool_change_scenario",
                change.scenario.as_ref(),
                Clone::clone,
            ));
            rows.push(
                self.stated("tool_change_sensor", change.sensor.as_ref(), |[x, y, z]| {
                    format!("[{}, {}, {}] mm", n(x.0), n(y.0), n(z.0))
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
            return vec![self.stated(
                "spindle_rpm",
                spindle,
                |[SpindleRpm(min), SpindleRpm(max)]| format!("{}..{} rpm", n(*min), n(*max)),
            )];
        }
        let laser = entry.laser.as_ref();
        let air = match self.laser_air_assist() {
            (fitted, Some(stated)) => self.sourced("air_assist", yes(fitted).to_owned(), stated),
            (fitted, None) => {
                Facts::assumed("air_assist", yes(fitted).to_owned(), "LASER_AIR_ASSIST")
            }
        };
        vec![
            self.pick("optical_power_w", &self.laser_power(), |watts| {
                format!("{} W", n(watts))
            }),
            self.stated(
                "wavelength_nm",
                laser.and_then(|l| l.wavelength_nm.as_ref()),
                |Nanometres(nm)| format!("{} nm", n(*nm)),
            ),
            self.pick("s_max", &self.laser_s_max(), n),
            air,
        ]
    }
}
