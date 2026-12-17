//! Reads the `[[variants]]` of an entry: interchangeable parts that state values laid over the entry's own.

use toml::de::{DeTable, DeValue};

use super::Reader;
use crate::catalog::entry::{Values, Variant};
use crate::catalog::values::{find, text};
use crate::catalog::wire::Kind;

/// The keys of a variant besides its value tables.
const NAMING: [&str; 3] = ["axis", "id", "name"];
/// The value tables a variant may state.
const TABLES: [&str; 6] = [
    "machine",
    "laser",
    "cnc",
    "connection",
    "tool_change",
    "settings",
];

/// A lower case slug of 1 to 32 characters: a-z, 0-9 and - (not first).
fn slug(text: &str) -> bool {
    let mut bytes = text.bytes();
    (1..=32).contains(&text.len())
        && bytes
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Reader<'_> {
    /// The variants in file order; every problem is recorded, nothing is returned for a variant that is not a table.
    pub(super) fn variants(&mut self, root: &DeTable<'_>, kind: Option<Kind>) -> Vec<Variant> {
        let Some((key, value)) = find(root, "variants") else {
            return Vec::new();
        };
        let DeValue::Array(items) = value.get_ref() else {
            self.fail(&key.span(), "`variants` must be `[[variants]]` tables");
            return Vec::new();
        };
        let mut out: Vec<Variant> = Vec::new();
        for item in items {
            let DeValue::Table(table) = item.get_ref() else {
                self.fail(&item.span(), "`variants` entries must be tables");
                continue;
            };
            if let Some(variant) = self.variant(table, kind, &out) {
                out.push(variant);
            }
        }
        self.axes(&out, &key.span());
        out
    }

    fn variant(
        &mut self,
        table: &DeTable<'_>,
        kind: Option<Kind>,
        before: &[Variant],
    ) -> Option<Variant> {
        for (key, _) in table {
            let name = key.get_ref().as_ref();
            if !NAMING.contains(&name) && !TABLES.contains(&name) {
                self.fail(
                    &key.span(),
                    format!("unknown key `{name}` in `[[variants]]`"),
                );
            }
        }
        let axis = self.slug_of(table, "axis");
        let id = self.slug_of(table, "id");
        if let (Some(id), Some((_, value))) = (&id, find(table, "id"))
            && before.iter().any(|v| &v.id == id)
        {
            self.fail(&value.span(), format!("variant id `{id}` appears twice"));
        }
        let name = match find(table, "name") {
            None => {
                self.fail(&(0..0), "a `[[variants]]` item lacks `name`");
                None
            }
            Some((_, value)) => {
                let found = text(value.get_ref()).filter(|t| !t.trim().is_empty());
                if found.is_none() {
                    self.fail(&value.span(), "variant `name` must be text, not empty");
                }
                found
            }
        };
        let machine = self.machine(table, false);
        let (laser, cnc, tool_change) = self.tables(table, kind);
        let values = Values {
            controller: machine.as_ref().and_then(|m| m.controller.clone()),
            work_area: machine.as_ref().and_then(|m| m.work_area.clone()),
            max_speed: machine.as_ref().and_then(|m| m.max_speed.clone()),
            homing: machine.as_ref().and_then(|m| m.homing.clone()),
            laser,
            cnc,
            connection: self.connection(table),
            tool_change,
            settings: self.settings(table),
        };
        Some(Variant {
            axis: axis?,
            id: id?,
            name: name?,
            values,
        })
    }

    fn slug_of(&mut self, table: &DeTable<'_>, name: &str) -> Option<String> {
        let Some((_, value)) = find(table, name) else {
            self.fail(&(0..0), format!("a `[[variants]]` item lacks `{name}`"));
            return None;
        };
        let found = text(value.get_ref()).filter(|t| slug(t));
        if found.is_none() {
            self.fail(
                &value.span(),
                format!("variant `{name}` must be lower case a-z, 0-9 and -, 1 to 32 characters"),
            );
        }
        found
    }

    /// Every axis needs at least two variants.
    fn axes(&mut self, variants: &[Variant], at: &std::ops::Range<usize>) {
        for variant in variants {
            let count = variants.iter().filter(|v| v.axis == variant.axis).count();
            if count < 2 {
                self.fail(
                    at,
                    format!(
                        "axis `{}` has one variant; every axis needs at least two (name the plain one too, e.g. no extension)",
                        variant.axis
                    ),
                );
            }
        }
    }
}
