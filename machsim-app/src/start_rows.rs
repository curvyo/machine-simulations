//! The rows of the machine list: one per machine file, per catalog entry without variants, per placeholder, and per
//! catalog entry with variants (its combinations folded into the row; spec mr92 part A, spec s9ke part B).
//!
//! Pure: no egui, no Bevy resources.

use std::collections::BTreeMap;

use machsim_core::catalog::{CatalogEntry, Kind};

use crate::model::Sim;

/// The vendor column of a machine file.
pub const LOCAL_FILE: &str = "Local file";

/// One variant an axis offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AxisVariant {
    /// The variant's id (`lu2-10a`).
    pub id: String,
    /// The name shown (`LU2-10A, 10 W`).
    pub name: String,
}

/// One axis of variants of an entry (`module`, `extension`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Axis {
    /// The axis name as the database writes it.
    pub axis: String,
    /// Its variants in the order of the database's file; the first is the default.
    pub variants: Vec<AxisVariant>,
}

impl Axis {
    /// The axis name as the selector's label: first letter upper case.
    #[must_use]
    pub fn label(&self) -> String {
        let mut chars = self.axis.chars();
        chars.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(chars).collect()
        })
    }
}

/// One combination of an entry with variants.
#[derive(Clone, Debug, PartialEq)]
pub struct Combination {
    /// The machine as `Open` names it: `db:<entry>--<variant>--<variant>`.
    pub id: String,
    /// The chosen variant id of every axis, in axis order.
    pub choices: Vec<String>,
    /// The names of the chosen variants (what the search matches).
    pub names: Vec<String>,
    /// X and Y of the work area in mm; `None` when it is not known.
    pub area: Option<[f64; 2]>,
    /// The combination can be opened.
    pub runnable: bool,
    /// Why not.
    pub why_not: Option<String>,
    /// The first variant of every axis: what choosing the row selects.
    pub default: bool,
}

/// One row of the machine list: a machine file, a catalog entry, a placeholder, or an entry with variants.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The row as the list names it: a file stem, `db:<id>`, or `db:<entry>` for an entry with variants.
    pub id: String,
    /// The name shown (the entry's name, without the variants).
    pub name: String,
    /// The maker, or [`LOCAL_FILE`].
    pub vendor: String,
    /// Mill or laser; a file is what `Hello.available.laser_machines` says.
    pub kind: Kind,
    /// The controller the catalog names (`grbl`, `redline`); `None` for a file and a placeholder without one.
    pub controller: Option<String>,
    /// X and Y of the work area in mm (the default combination's); `None` for a file or when not known.
    pub area: Option<[f64; 2]>,
    /// The row can be chosen.
    pub runnable: bool,
    /// Why not (the tooltip of a disabled row).
    pub why_not: Option<String>,
    /// A machine file.
    pub file: bool,
    /// Known to exist, not yet described.
    pub placeholder: bool,
    /// The axes of an entry with variants; empty otherwise.
    pub axes: Vec<Axis>,
    /// The combinations of an entry with variants; empty otherwise.
    pub combos: Vec<Combination>,
}

impl Row {
    fn of_entry(entry: &CatalogEntry) -> Row {
        Row {
            id: entry.id.clone(),
            name: entry.name.clone(),
            vendor: entry.vendor.clone(),
            kind: entry.kind,
            controller: entry.controller.as_ref().map(|c| c.as_str().to_owned()),
            area: entry.work_area.map(|[x, y]| [x.0, y.0]),
            runnable: entry.runnable,
            why_not: entry.why_not.clone(),
            file: false,
            placeholder: entry.placeholder,
            axes: Vec::new(),
            combos: Vec::new(),
        }
    }

    /// The row of an entry with variants from its combinations (in the stream's order).
    fn of_combinations(base: &str, group: &[&CatalogEntry]) -> Option<Row> {
        let default = group.iter().find(|entry| entry.default)?;
        let combos: Vec<Combination> = group
            .iter()
            .map(|entry| Combination {
                id: entry.id.clone(),
                choices: entry.variants.iter().map(|v| v.id.clone()).collect(),
                names: entry.variants.iter().map(|v| v.name.clone()).collect(),
                area: entry.work_area.map(|[x, y]| [x.0, y.0]),
                runnable: entry.runnable,
                why_not: entry.why_not.clone(),
                default: entry.default,
            })
            .collect();
        let mut axes: Vec<Axis> = Vec::new();
        let mut seen: Vec<Vec<(u32, &str, &str)>> = Vec::new();
        for entry in group {
            for (at, choice) in entry.variants.iter().enumerate() {
                if axes.len() <= at {
                    axes.push(Axis {
                        axis: choice.axis.clone(),
                        variants: Vec::new(),
                    });
                    seen.push(Vec::new());
                }
                let item = (choice.index, choice.id.as_str(), choice.name.as_str());
                if !seen[at].contains(&item) {
                    seen[at].push(item);
                }
            }
        }
        for (axis, mut found) in axes.iter_mut().zip(seen) {
            found.sort_by_key(|(index, _, _)| *index);
            axis.variants = found
                .into_iter()
                .map(|(_, id, name)| AxisVariant {
                    id: id.to_owned(),
                    name: name.to_owned(),
                })
                .collect();
        }
        let suffix = format!(
            " ({})",
            default
                .variants
                .iter()
                .map(|v| v.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        let mut row = Row::of_entry(default);
        base.clone_into(&mut row.id);
        default
            .name
            .strip_suffix(&suffix)
            .unwrap_or(&default.name)
            .clone_into(&mut row.name);
        row.runnable = combos.iter().any(|combo| combo.runnable);
        row.why_not = if row.runnable {
            None
        } else {
            default.why_not.clone()
        };
        row.axes = axes;
        row.combos = combos;
        Some(row)
    }

    pub(crate) fn of_file(name: &str, laser: bool) -> Row {
        Row {
            id: name.to_owned(),
            name: name.to_owned(),
            vendor: LOCAL_FILE.to_owned(),
            kind: if laser { Kind::Laser } else { Kind::Cnc },
            controller: None,
            area: None,
            runnable: true,
            why_not: None,
            file: true,
            placeholder: false,
            axes: Vec::new(),
            combos: Vec::new(),
        }
    }

    /// Whether `machine` (what `Open` names) is this row or one of its combinations.
    #[must_use]
    pub fn holds(&self, machine: &str) -> bool {
        self.id == machine || self.combos.iter().any(|combo| combo.id == machine)
    }

    /// The machine choosing this row names: the row itself, or the default combination of an entry with variants.
    #[must_use]
    pub fn default_machine(&self) -> &str {
        self.default_combination()
            .map_or(self.id.as_str(), |combo| combo.id.as_str())
    }

    /// The default combination of an entry with variants.
    #[must_use]
    pub fn default_combination(&self) -> Option<&Combination> {
        self.combos.iter().find(|combo| combo.default)
    }

    /// The combination `machine` names, if this row has variants and `machine` is one of them.
    #[must_use]
    pub fn combination(&self, machine: &str) -> Option<&Combination> {
        self.combos.iter().find(|combo| combo.id == machine)
    }

    /// Whether `machine` can be opened and why not: the combination's own answer for an entry with variants.
    #[must_use]
    pub fn runnable_as(&self, machine: &str) -> (bool, Option<String>) {
        match self.combination(machine) {
            Some(combo) => (combo.runnable, combo.why_not.clone()),
            None => (self.runnable, self.why_not.clone()),
        }
    }

    /// The combination reached from `machine` by choosing variant `variant` on axis `axis`.
    #[must_use]
    pub fn with_choice(&self, machine: &str, axis: usize, variant: &str) -> Option<&Combination> {
        let mut choices = self
            .combination(machine)
            .or(self.default_combination())?
            .choices
            .clone();
        variant.clone_into(choices.get_mut(axis)?);
        self.combos.iter().find(|combo| combo.choices == choices)
    }

    /// The area as the list shows it: `810 x 855`, or `-` when there is none.
    #[must_use]
    pub fn area_text(&self) -> String {
        self.area.map_or_else(
            || "-".to_owned(),
            |[x, y]| format!("{} x {}", number(x), number(y)),
        )
    }

    /// The kind as the list shows it.
    #[must_use]
    pub fn kind_text(&self) -> &'static str {
        match self.kind {
            Kind::Cnc => "CNC",
            Kind::Laser => "Laser",
        }
    }

    /// The controller as the list shows it: `grbl`, `grblHAL`, the database's name, or `-`.
    #[must_use]
    pub fn controller_text(&self) -> String {
        controller_text(self.controller.as_deref())
    }

    /// The text a search is matched against: name, vendor, id and every variant name.
    pub(crate) fn haystack(&self) -> String {
        let mut text = format!("{} {} {}", self.name, self.vendor, self.id);
        for axis in &self.axes {
            for variant in &axis.variants {
                text.push(' ');
                text.push_str(&variant.name);
            }
        }
        text.to_lowercase()
    }
}

/// A controller name as the list and the filter show it.
#[must_use]
pub fn controller_text(name: Option<&str>) -> String {
    match name {
        Some("grblhal") => "grblHAL".to_owned(),
        Some(other) => other.to_owned(),
        None => "-".to_owned(),
    }
}

/// A number without a trailing `.0`.
pub(crate) fn number(value: f64) -> String {
    format!("{value}")
}

/// Every machine: the files first (A to Z), then the catalog by vendor and name, both ignoring case.
#[must_use]
pub fn rows(sim: &Sim) -> Vec<Row> {
    let mut files: Vec<Row> = sim.info.as_ref().map_or_else(Vec::new, |info| {
        info.available
            .machines
            .iter()
            .map(|name| Row::of_file(name, info.available.laser_machines.contains(name)))
            .collect()
    });
    files.sort_by_key(|row| row.name.to_lowercase());
    let mut catalog: Vec<Row> = Vec::new();
    if let Some(shown) = &sim.start.catalog {
        let mut groups: BTreeMap<&str, Vec<&CatalogEntry>> = BTreeMap::new();
        for entry in &shown.entries {
            match &entry.base {
                Some(base) => groups.entry(base.as_str()).or_default().push(entry),
                None => catalog.push(Row::of_entry(entry)),
            }
        }
        for (base, group) in &groups {
            catalog.extend(Row::of_combinations(base, group));
        }
    }
    catalog.sort_by_key(|row| (row.vendor.to_lowercase(), row.name.to_lowercase()));
    files.extend(catalog);
    files
}

/// The controller names the catalog has, most machines first, then by name: the Controller filter's choices.
#[must_use]
pub fn controller_names(rows: &[Row]) -> Vec<String> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for row in rows.iter().filter(|row| !row.file && !row.placeholder) {
        if let Some(name) = &row.controller {
            *counts.entry(name.as_str()).or_default() += 1;
        }
    }
    let mut names: Vec<(&str, usize)> = counts.into_iter().collect();
    names.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    names.into_iter().map(|(name, _)| name.to_owned()).collect()
}
