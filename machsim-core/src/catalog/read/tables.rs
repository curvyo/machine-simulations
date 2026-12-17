//! Reads the optional tables of an entry (`[laser]`, `[cnc]`, `[tool_change]`, `[connection]`, `[settings]`).

use toml::de::{DeTable, DeValue};

use super::Reader;
use crate::catalog::entry::{
    CncValues, ConnectionValues, LaserValues, Nanometres, Sourced, SpindleRpm, ToolChangeValues,
};
use crate::catalog::values::{above_zero, find, number, numbers, one_of, truth};
use crate::catalog::wire::Kind;
use crate::{Mm, SScale, Watts};

impl Reader<'_> {
    #[allow(clippy::type_complexity)]
    pub(super) fn tables(
        &mut self,
        root: &DeTable<'_>,
        kind: Option<Kind>,
    ) -> (
        Option<LaserValues>,
        Option<CncValues>,
        Option<ToolChangeValues>,
    ) {
        let laser = self.named_table(
            root,
            "laser",
            &["optical_power_w", "wavelength_nm", "s_max", "air_assist"],
        );
        let cnc = self.named_table(root, "cnc", &["z_travel", "spindle_rpm", "table"]);
        let change = self.named_table(root, "tool_change", &["scenario", "sensor"]);
        for (found, wanted, what) in [
            (laser.map(|(key, _)| key), Kind::Laser, "laser"),
            (cnc.map(|(key, _)| key), Kind::Cnc, "cnc"),
            (change.map(|(key, _)| key), Kind::Cnc, "tool_change"),
        ] {
            if let (Some(key), Some(kind)) = (found, kind)
                && kind != wanted
            {
                self.fail(
                    &key.span(),
                    format!("`[{what}]` is only for kind = \"{}\"", wanted.name()),
                );
            }
        }
        let laser = laser
            .filter(|_| kind == Some(Kind::Laser))
            .map(|(_, t)| LaserValues {
                optical_power_w: self.optional((t, "optical_power_w"), "laser", |v| {
                    above_zero(v, "a number").map(Watts)
                }),
                wavelength_nm: self.optional((t, "wavelength_nm"), "laser", |v| {
                    above_zero(v, "a number").map(Nanometres)
                }),
                s_max: self.optional((t, "s_max"), "laser", |v| {
                    above_zero(v, "a number").map(SScale)
                }),
                air_assist: self.optional((t, "air_assist"), "laser", truth),
            });
        let cnc = cnc
            .filter(|_| kind == Some(Kind::Cnc))
            .map(|(_, t)| CncValues {
                z_travel: self.optional((t, "z_travel"), "cnc", |v| {
                    above_zero(v, "a number").map(Mm)
                }),
                spindle_rpm: self.optional((t, "spindle_rpm"), "cnc", |v| {
                    numbers::<2>(v)
                        .filter(|r| r[0] >= 0.0 && r[0] <= r[1])
                        .map(|r| r.map(SpindleRpm))
                        .ok_or_else(|| "must be [min, max], two numbers with min <= max".to_owned())
                }),
                table: self.optional((t, "table"), "cnc", |v| {
                    numbers::<2>(v)
                        .filter(|pair| pair.iter().all(|n| *n > 0.0))
                        .map(|pair| pair.map(Mm))
                        .ok_or_else(|| "must be [x, y], two numbers above 0".to_owned())
                }),
            });
        let change = change
            .filter(|_| kind == Some(Kind::Cnc))
            .map(|(_, t)| ToolChangeValues {
                scenario: self.optional((t, "scenario"), "tool_change", |v| {
                    one_of(v, &["manual", "sensor", "plate", "changer"])
                }),
                sensor: self.optional((t, "sensor"), "tool_change", |v| {
                    numbers::<3>(v)
                        .map(|xyz| xyz.map(Mm))
                        .ok_or_else(|| "must be [x, y, z], three numbers".to_owned())
                }),
            });
        (laser, cnc, change)
    }

    pub(super) fn connection(&mut self, root: &DeTable<'_>) -> ConnectionValues {
        let Some((_, table)) = self.named_table(root, "connection", &["transport", "baud"]) else {
            return ConnectionValues::default();
        };
        ConnectionValues {
            transport: self.optional((table, "transport"), "connection", |v| {
                one_of(v, &["usb-serial", "tcp", "wifi"])
            }),
            baud: self.optional((table, "baud"), "connection", |v| match v {
                DeValue::Integer(int) => i64::from_str_radix(int.as_str(), int.radix())
                    .ok()
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|n| *n > 0)
                    .ok_or_else(|| "must be a whole number above 0".to_owned()),
                _ => Err("must be a whole number above 0".to_owned()),
            }),
        }
    }

    pub(super) fn settings(&mut self, root: &DeTable<'_>) -> Vec<(u16, Sourced<f64>)> {
        let Some((key, value)) = find(root, "settings") else {
            return Vec::new();
        };
        let DeValue::Table(table) = value.get_ref() else {
            self.fail(&key.span(), "`settings` must be a table");
            return Vec::new();
        };
        let mut out = Vec::new();
        for (key, value) in table {
            let name = key.get_ref();
            let digits = name
                .strip_prefix('$')
                .filter(|d| (1..=3).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()));
            let Some(number_of) = digits.and_then(|d| d.parse::<u16>().ok()) else {
                self.fail(
                    &key.span(),
                    format!("`settings` key `{name}` must look like $110"),
                );
                continue;
            };
            let label = format!("settings.{name}");
            let found = self.sourced(&label, (key, value), |v| {
                number(v)
                    .filter(|n| *n >= 0.0)
                    .ok_or_else(|| "must be a number of 0 or more".to_owned())
            });
            out.extend(found.map(|sourced| (number_of, sourced)));
        }
        out.sort_by_key(|(number_of, _)| *number_of);
        out
    }
}
