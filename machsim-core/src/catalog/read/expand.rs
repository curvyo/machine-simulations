//! Expands an entry with `[[variants]]` into its combinations the way the database's `scripts/machines.py` does: one
//! variant per axis, the chosen variants' values laid over the entry's, a key two chosen variants disagree on dropped.

use std::ops::Range;

use super::Reader;
use crate::catalog::entry::{
    CncValues, ConnectionValues, Entry, EntrySource, LaserValues, Sourced, ToolChangeValues,
    Values, Variant,
};
use crate::catalog::wire::{Kind, VariantChoice};

/// What every machine of a file shares.
pub(super) struct Head {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub sources: Vec<EntrySource>,
    pub kind: Sourced<Kind>,
    /// `Some` for a placeholder.
    pub note: Option<String>,
}

/// The value of one key for a combination: the base's, the chosen variants' agreed one, or none when two chosen
/// variants disagree (their positions among the chosen are the second item).
fn pick<T: Clone + PartialEq>(
    base: &Values,
    chosen: &[&Variant],
    get: impl Fn(&Values) -> Option<&Sourced<T>>,
) -> (Option<Sourced<T>>, Option<[usize; 2]>) {
    let mut found: Option<(usize, &Sourced<T>)> = None;
    for (at, variant) in chosen.iter().enumerate() {
        let Some(value) = get(&variant.values) else {
            continue;
        };
        match found {
            Some((first, seen)) if seen.value != value.value => {
                return (None, Some([first, at]));
            }
            Some(_) => {}
            None => found = Some((at, value)),
        }
    }
    let value = found.map(|(_, value)| value).or_else(|| get(base));
    (value.cloned(), None)
}

/// The settings of a combination: every number any of them states, picked like any other key.
fn settings(base: &Values, chosen: &[&Variant]) -> Vec<(u16, Sourced<f64>)> {
    let mut numbers: Vec<u16> = std::iter::once(base)
        .chain(chosen.iter().map(|v| &v.values))
        .flat_map(|values| values.settings.iter().map(|(number, _)| *number))
        .collect();
    numbers.sort_unstable();
    numbers.dedup();
    numbers
        .into_iter()
        .filter_map(|number| {
            let of = |values: &Values| {
                values
                    .settings
                    .iter()
                    .find(|(n, _)| *n == number)
                    .map(|(_, value)| value.clone())
            };
            let layered = chosen.iter().filter_map(|v| of(&v.values)).fold(
                (None::<Sourced<f64>>, false),
                |(first, disagree), value| match first {
                    Some(first) if (first.value - value.value).abs() > f64::EPSILON => {
                        (Some(first), true)
                    }
                    Some(first) => (Some(first), disagree),
                    None => (Some(value), disagree),
                },
            );
            match layered {
                (_, true) => None,
                (Some(value), false) => Some((number, value)),
                (None, false) => of(base).map(|value| (number, value)),
            }
        })
        .collect()
}

/// The combination of `chosen` laid over `base`, and the two variants that disagree on the work area, if any.
fn merge(base: &Values, chosen: &[&Variant], kind: Kind) -> (Values, Option<[usize; 2]>) {
    let (work_area, conflict) = pick(base, chosen, |v| v.work_area.as_ref());
    let any_change =
        base.tool_change.is_some() || chosen.iter().any(|v| v.values.tool_change.is_some());
    let merged = Values {
        controller: pick(base, chosen, |v| v.controller.as_ref()).0,
        work_area,
        max_speed: pick(base, chosen, |v| v.max_speed.as_ref()).0,
        homing: pick(base, chosen, |v| v.homing.as_ref()).0,
        laser: (kind == Kind::Laser).then(|| LaserValues {
            optical_power_w: pick(base, chosen, |v| v.laser.as_ref()?.optical_power_w.as_ref()).0,
            wavelength_nm: pick(base, chosen, |v| v.laser.as_ref()?.wavelength_nm.as_ref()).0,
            s_max: pick(base, chosen, |v| v.laser.as_ref()?.s_max.as_ref()).0,
            air_assist: pick(base, chosen, |v| v.laser.as_ref()?.air_assist.as_ref()).0,
        }),
        cnc: (kind == Kind::Cnc).then(|| CncValues {
            z_travel: pick(base, chosen, |v| v.cnc.as_ref()?.z_travel.as_ref()).0,
            spindle_rpm: pick(base, chosen, |v| v.cnc.as_ref()?.spindle_rpm.as_ref()).0,
            table: pick(base, chosen, |v| v.cnc.as_ref()?.table.as_ref()).0,
        }),
        connection: ConnectionValues {
            transport: pick(base, chosen, |v| v.connection.transport.as_ref()).0,
            baud: pick(base, chosen, |v| v.connection.baud.as_ref()).0,
        },
        tool_change: any_change.then(|| ToolChangeValues {
            scenario: pick(base, chosen, |v| v.tool_change.as_ref()?.scenario.as_ref()).0,
            sensor: pick(base, chosen, |v| v.tool_change.as_ref()?.sensor.as_ref()).0,
        }),
        settings: settings(base, chosen),
    };
    (merged, conflict)
}

/// The axes in the order they first appear, each with its variants in file order.
fn axes(variants: &[Variant]) -> Vec<(&str, Vec<&Variant>)> {
    let mut out: Vec<(&str, Vec<&Variant>)> = Vec::new();
    for variant in variants {
        match out.iter_mut().find(|(axis, _)| *axis == variant.axis) {
            Some((_, group)) => group.push(variant),
            None => out.push((&variant.axis, vec![variant])),
        }
    }
    out
}

/// One variant per axis, the last axis varying fastest (`itertools.product`); each with the indexes it took.
type Chosen<'a> = Vec<(&'a Variant, u32)>;

fn product<'a>(axes: &[(&str, Vec<&'a Variant>)]) -> Vec<(Chosen<'a>, bool)> {
    let total: usize = axes.iter().map(|(_, group)| group.len()).product();
    (0..total)
        .map(|mut n| {
            let mut indexes = vec![0; axes.len()];
            for (slot, (_, group)) in indexes.iter_mut().zip(axes).rev() {
                *slot = n % group.len();
                n /= group.len();
            }
            let chosen = indexes
                .iter()
                .zip(axes)
                .map(|(i, (_, g))| (g[*i], u32::try_from(*i).unwrap_or(u32::MAX)))
                .collect();
            (chosen, indexes.iter().all(|i| *i == 0))
        })
        .collect()
}

impl Head {
    fn entry(&self, values: Values) -> Entry {
        Entry {
            id: self.id.clone(),
            name: self.name.clone(),
            vendor: self.vendor.clone(),
            sources: self.sources.clone(),
            kind: self.kind.clone(),
            note: self.note.clone(),
            controller: values.controller,
            work_area: values.work_area,
            max_speed: values.max_speed,
            homing: values.homing,
            laser: values.laser,
            cnc: values.cnc,
            connection: values.connection,
            tool_change: values.tool_change,
            settings: values.settings,
            base: None,
            variants: Vec::new(),
            default: true,
            work_area_conflict: None,
        }
    }

    fn combination(
        &self,
        chosen: &[(&Variant, u32)],
        values: Values,
        conflict: Option<[usize; 2]>,
        default: bool,
    ) -> Entry {
        let mut entry = self.entry(values);
        entry.id = std::iter::once(self.id.as_str())
            .chain(chosen.iter().map(|(v, _)| v.id.as_str()))
            .collect::<Vec<_>>()
            .join("--");
        let names: Vec<&str> = chosen.iter().map(|(v, _)| v.name.as_str()).collect();
        entry.name = format!("{} ({})", self.name, names.join(", "));
        entry.base = Some(self.id.clone());
        entry.default = default;
        entry.variants = chosen
            .iter()
            .map(|(v, index)| VariantChoice {
                axis: v.axis.clone(),
                id: v.id.clone(),
                name: v.name.clone(),
                index: *index,
            })
            .collect();
        entry.work_area_conflict =
            conflict.map(|[a, b]| [names[a].to_owned(), names[b].to_owned()]);
        entry
    }
}

impl Reader<'_> {
    /// The machines of the file; records what a described entry lacks.
    pub(super) fn finish(
        &mut self,
        head: &Head,
        base: &Values,
        variants: &[Variant],
        machine_key: &Range<usize>,
    ) -> Vec<Entry> {
        if head.note.is_some() {
            return vec![head.entry(base.clone())];
        }
        let kind = head.kind.value;
        let groups = axes(variants);
        let entries: Vec<Entry> = if groups.is_empty() {
            vec![head.entry(base.clone())]
        } else {
            product(&groups)
                .into_iter()
                .map(|(chosen, default)| {
                    let variants: Vec<&Variant> = chosen.iter().map(|(v, _)| *v).collect();
                    let (values, conflict) = merge(base, &variants, kind);
                    head.combination(&chosen, values, conflict, default)
                })
                .collect()
        };
        // What a value that is present but wrong already reported is not reported again as missing.
        if !self.problems.is_empty() {
            return entries;
        }
        for entry in &entries {
            if entry.controller.is_none() {
                let message = if entry.base.is_none() {
                    "missing key `machine.controller`".to_owned()
                } else {
                    format!(
                        "`machine.controller` is unknown for the combination `{}`; the base or every variant must state it",
                        entry.id
                    )
                };
                self.fail(machine_key, message);
            }
        }
        if entries.iter().all(|entry| entry.work_area.is_none()) {
            let message = if variants.is_empty() {
                "missing key `machine.work_area`"
            } else {
                "`machine.work_area` is unknown in every combination; the base or a variant must state it"
            };
            self.fail(machine_key, message);
        }
        entries
    }
}
