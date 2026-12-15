//! Reads one entry of the machine database, schema 1, strictly: the rules of its `SCHEMA.md` and `check.py`.

use std::borrow::Cow;
use std::ops::Range;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::entry::{
    CncValues, ConnectionValues, Entry, EntrySource, LaserValues, Sourced, ToolChangeValues,
};
use super::values::{above_zero, find, number, numbers, one_of, text, truth};
use super::wire::{ControllerKind, Kind};
use crate::config::{ConfigError, Source};
use crate::{FeedRate, Mm};

type Key<'i> = Spanned<Cow<'i, str>>;
type Val<'i> = Spanned<DeValue<'i>>;

/// The schema this build reads.
const SCHEMA: i64 = 1;
const TOP: [&str; 11] = [
    "schema",
    "id",
    "name",
    "vendor",
    "sources",
    "machine",
    "laser",
    "cnc",
    "connection",
    "tool_change",
    "settings",
];

/// Reads the text of `<stem>.toml`.
///
/// # Errors
/// The first problem in file order as `<stem>.toml:<line>:<column>: <message>`; nothing of the entry is used.
pub(super) fn read(stem: &str, text: &str) -> Result<Entry, ConfigError> {
    let file = format!("{stem}.toml");
    let source = Source::new(&file, text);
    let root = DeTable::parse(text).map_err(|error| source.toml_error(&error))?;
    let mut reader = Reader {
        source: &source,
        problems: Vec::new(),
        sources: Vec::new(),
    };
    let entry = reader.entry(stem, root.get_ref());
    match reader.problems.into_iter().min_by_key(|(at, _)| *at) {
        Some((_, error)) => Err(error),
        None => entry.ok_or_else(|| source.error(&(0..0), "the entry cannot be read")),
    }
}

struct Reader<'a> {
    source: &'a Source<'a>,
    /// Every problem found with the offset it is at; the one first in the file is reported.
    problems: Vec<(usize, ConfigError)>,
    sources: Vec<EntrySource>,
}

impl Reader<'_> {
    fn fail(&mut self, span: &Range<usize>, message: impl Into<String>) {
        let error = self.source.error(span, message);
        self.problems.push((span.start, error));
    }

    fn entry(&mut self, stem: &str, root: &DeTable<'_>) -> Option<Entry> {
        for (key, _) in root {
            if !TOP.contains(&key.get_ref().as_ref()) {
                self.fail(
                    &key.span(),
                    format!("unknown key `{}`; schema 1 has no such key", key.get_ref()),
                );
            }
        }
        self.schema(root);
        self.id(stem, root);
        let name = self.required_text(root, "name");
        let vendor = self.required_text(root, "vendor");
        self.sources(root);
        // Every table is read even when `[machine]` is wrong: the problem first in the file is the one reported.
        let machine = self.machine(root);
        let (laser, cnc, tool_change) = self.tables(root, machine.as_ref().map(|m| m.0.value));
        let connection = self.connection(root);
        let settings = self.settings(root);
        let (kind, controller, work_area, max_speed, homing) = machine?;
        Some(Entry {
            id: stem.to_owned(),
            name: name?,
            vendor: vendor?,
            sources: std::mem::take(&mut self.sources),
            kind,
            controller,
            work_area,
            max_speed,
            homing,
            laser,
            cnc,
            connection,
            tool_change,
            settings,
        })
    }

    fn schema(&mut self, root: &DeTable<'_>) {
        match find(root, "schema") {
            None => self.fail(&(0..0), "missing key `schema` (must be 1)"),
            Some((_, value)) => match value.get_ref() {
                DeValue::Integer(int) if int.as_str() == "1" && int.radix() == 10 => {}
                DeValue::Integer(int) => self.fail(
                    &value.span(),
                    format!(
                        "`schema` is {}; this build reads schema {SCHEMA}",
                        int.as_str()
                    ),
                ),
                _ => self.fail(&value.span(), format!("`schema` must be {SCHEMA}")),
            },
        }
    }

    fn id(&mut self, stem: &str, root: &DeTable<'_>) {
        let Some((_, value)) = find(root, "id") else {
            self.fail(&(0..0), "missing key `id`");
            return;
        };
        let Some(id) = text(value.get_ref()) else {
            self.fail(&value.span(), "`id` must be text");
            return;
        };
        let shape = (3..=48).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if id != stem {
            self.fail(
                &value.span(),
                format!("`id` is `{id}` but the file is `{stem}.toml`; they must be equal"),
            );
        } else if !shape {
            self.fail(
                &value.span(),
                format!("`id` `{id}` must be 3 to 48 characters of a-z, 0-9 and -"),
            );
        }
    }

    fn required_text(&mut self, root: &DeTable<'_>, name: &str) -> Option<String> {
        let Some((_, value)) = find(root, name) else {
            self.fail(&(0..0), format!("missing key `{name}`"));
            return None;
        };
        let found = text(value.get_ref()).filter(|t| !t.trim().is_empty());
        if found.is_none() {
            self.fail(&value.span(), format!("`{name}` must be text, not empty"));
        }
        found
    }

    fn sources(&mut self, root: &DeTable<'_>) {
        let Some((key, value)) = find(root, "sources") else {
            self.fail(&(0..0), "missing `[[sources]]`: at least one is required");
            return;
        };
        let items = match value.get_ref() {
            DeValue::Array(items) if !items.is_empty() => items,
            _ => {
                self.fail(&key.span(), "`sources` needs at least one `[[sources]]`");
                return;
            }
        };
        for item in items {
            let DeValue::Table(table) = item.get_ref() else {
                self.fail(&item.span(), "`sources` entries must be tables");
                continue;
            };
            if let Some(source) = self.source(&item.span(), table) {
                self.sources.push(source);
            }
        }
    }

    fn source(&mut self, at: &Range<usize>, table: &DeTable<'_>) -> Option<EntrySource> {
        for (key, _) in table {
            if !["id", "title", "url"].contains(&key.get_ref().as_ref()) {
                self.fail(
                    &key.span(),
                    format!("unknown key `{}` in `[[sources]]`", key.get_ref()),
                );
            }
        }
        let mut field = |name: &str| match find(table, name) {
            None => {
                self.fail(at, format!("`[[sources]]` lacks `{name}`"));
                None
            }
            Some((_, value)) => {
                let found = text(value.get_ref()).filter(|t| !t.trim().is_empty());
                if found.is_none() {
                    self.fail(&value.span(), format!("`sources.{name}` must be text"));
                }
                found
            }
        };
        let (id, title) = (field("id"), field("title"));
        let (id, title) = (id?, title?);
        if self.sources.iter().any(|source| source.id == id) {
            let span = find(table, "id").map_or(at.clone(), |(_, value)| value.span());
            self.fail(&span, format!("`sources.id` `{id}` appears twice"));
        }
        let url = find(table, "url").and_then(|(_, value)| text(value.get_ref()));
        if id != "own" && !url.as_deref().is_some_and(|u| u.starts_with("https://")) {
            let span = find(table, "url")
                .or_else(|| find(table, "id"))
                .map_or(at.clone(), |(_, value)| value.span());
            self.fail(
                &span,
                format!(
                    "`sources.url` of `{id}` must be an https:// URL (only `own` may have none)"
                ),
            );
        }
        Some(EntrySource { id, title, url })
    }

    /// A `{ v, src, at }` value; `label` names it in messages.
    fn sourced<T>(
        &mut self,
        label: &str,
        (key, value): (&Key<'_>, &Val<'_>),
        convert: impl FnOnce(&DeValue<'_>) -> Result<T, String>,
    ) -> Option<Sourced<T>> {
        let DeValue::Table(inline) = value.get_ref() else {
            self.fail(
                &key.span(),
                format!("`{label}` must be {{ v, src, at }}, not a bare value"),
            );
            return None;
        };
        for (extra, _) in inline {
            if !["v", "src", "at"].contains(&extra.get_ref().as_ref()) {
                self.fail(
                    &extra.span(),
                    format!(
                        "`{label}` has the key `{}` besides v, src and at",
                        extra.get_ref()
                    ),
                );
            }
        }
        let mut part = |name: &str| {
            let found = find(inline, name).map(|(_, v)| v);
            if found.is_none() {
                self.fail(&value.span(), format!("`{label}` lacks `{name}`"));
            }
            found
        };
        let (v, src, at) = (part("v"), part("src"), part("at"));
        let (v, src, at) = (v?, src?, at?);
        let source =
            text(src.get_ref()).and_then(|id| self.sources.iter().position(|s| s.id == id));
        if source.is_none() {
            self.fail(
                &src.span(),
                format!("`{label}`: `src` names no source of this entry"),
            );
        }
        let at_text = text(at.get_ref()).filter(|t| !t.trim().is_empty());
        if at_text.is_none() {
            self.fail(
                &at.span(),
                format!("`{label}`: `at` must say where in the source"),
            );
        }
        let converted = convert(v.get_ref());
        if let Err(why) = &converted {
            self.fail(&v.span(), format!("`{label}`: {why}"));
        }
        Some(Sourced {
            value: converted.ok()?,
            source: source?,
            at: at_text?,
        })
    }

    /// The optional sourced value `name` of `table`.
    fn optional<T>(
        &mut self,
        (table, name): (&DeTable<'_>, &str),
        label: &str,
        convert: impl FnOnce(&DeValue<'_>) -> Result<T, String>,
    ) -> Option<Sourced<T>> {
        let found = find(table, name)?;
        self.sourced(&format!("{label}.{name}"), found, convert)
    }

    /// The table `name` of the root with its key; `allowed` names its keys, any other is an error.
    fn named_table<'t, 'i>(
        &mut self,
        root: &'t DeTable<'i>,
        name: &str,
        allowed: &[&str],
    ) -> Option<(&'t Key<'i>, &'t DeTable<'i>)> {
        let (key, value) = find(root, name)?;
        let DeValue::Table(table) = value.get_ref() else {
            self.fail(&key.span(), format!("`{name}` must be a table"));
            return None;
        };
        for (inner, _) in table {
            if !allowed.contains(&inner.get_ref().as_ref()) {
                self.fail(
                    &inner.span(),
                    format!("unknown key `{}` in `[{name}]`", inner.get_ref()),
                );
            }
        }
        Some((key, table))
    }

    #[allow(clippy::type_complexity)]
    fn machine(
        &mut self,
        root: &DeTable<'_>,
    ) -> Option<(
        Sourced<Kind>,
        Sourced<ControllerKind>,
        Sourced<[Mm; 2]>,
        Option<Sourced<FeedRate>>,
        Option<Sourced<bool>>,
    )> {
        let allowed = ["kind", "controller", "work_area", "max_speed", "homing"];
        let Some((key, table)) = self.named_table(root, "machine", &allowed) else {
            if find(root, "machine").is_none() {
                self.fail(&(0..0), "missing table `[machine]`");
            }
            return None;
        };
        let required = |reader: &mut Self, name: &str| {
            let found = find(table, name);
            if found.is_none() {
                reader.fail(&key.span(), format!("missing key `machine.{name}`"));
            }
            found
        };
        let kind = required(self, "kind");
        let controller = required(self, "controller");
        let work_area = required(self, "work_area");
        let kind = kind.and_then(|found| {
            self.sourced("machine.kind", found, |v| {
                Ok(if one_of(v, &["laser", "cnc"])? == "laser" {
                    Kind::Laser
                } else {
                    Kind::Cnc
                })
            })
        });
        let controller = controller.and_then(|found| {
            self.sourced("machine.controller", found, |v| {
                Ok(if one_of(v, &["grbl", "grblhal"])? == "grbl" {
                    ControllerKind::Grbl
                } else {
                    ControllerKind::Grblhal
                })
            })
        });
        let work_area = work_area.and_then(|found| {
            self.sourced("machine.work_area", found, |v| {
                numbers::<2>(v)
                    .filter(|pair| pair.iter().all(|n| *n > 0.0))
                    .map(|pair| pair.map(Mm))
                    .ok_or_else(|| "must be [x, y], two numbers above 0".to_owned())
            })
        });
        let max_speed = self.optional((table, "max_speed"), "machine", |v| {
            above_zero(v, "a number").map(FeedRate)
        });
        let homing = self.optional((table, "homing"), "machine", truth);
        Some((kind?, controller?, work_area?, max_speed, homing))
    }

    #[allow(clippy::type_complexity)]
    fn tables(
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
        let cnc = self.named_table(root, "cnc", &["z_travel", "spindle_rpm"]);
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
                    above_zero(v, "a number")
                }),
                wavelength_nm: self
                    .optional((t, "wavelength_nm"), "laser", |v| above_zero(v, "a number")),
                s_max: self.optional((t, "s_max"), "laser", |v| above_zero(v, "a number")),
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
                        .ok_or_else(|| "must be [min, max], two numbers with min <= max".to_owned())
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

    fn connection(&mut self, root: &DeTable<'_>) -> ConnectionValues {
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

    fn settings(&mut self, root: &DeTable<'_>) -> Vec<(u16, Sourced<f64>)> {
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
