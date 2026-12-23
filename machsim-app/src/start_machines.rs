//! The machine list of the start screen: rows from the catalog and the machine files, their order, the search and the
//! filters, and the details with where each value comes from (spec s9ke part B criteria 26 to 30, spec 95sn part C).
//!
//! Pure: no egui, no Bevy resources; the screen only draws what these functions say.

use std::collections::BTreeSet;

use machsim_core::catalog::{FactRow, Kind, Origin, stand_in_line_for};

use crate::model::Sim;
use crate::start_rows::number;
pub use crate::start_rows::{
    Axis, AxisVariant, Combination, LOCAL_FILE, Row, controller_names, controller_text, rows,
};

/// The tooltip of a value the simulator filled in.
pub const ASSUMED_HINT: &str = "not in the vendor's documents; the simulator's default";

/// The kind filter: All, CNC, Laser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KindFilter {
    /// Every kind.
    #[default]
    All,
    /// Mills.
    Cnc,
    /// Lasers.
    Laser,
}

/// The filters of the machine list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filters {
    /// All, CNC or Laser.
    pub kind: KindFilter,
    /// The vendors ticked; empty is Any.
    pub vendors: BTreeSet<String>,
    /// The controller the catalog names (`grbl`, `redline`); `None` is Any. A file matches any.
    pub controller: Option<String>,
    /// Area at least X, as typed.
    pub min_x: String,
    /// Area at least Y, as typed.
    pub min_y: String,
}

impl Filters {
    /// Nothing is filtered.
    #[must_use]
    pub fn is_clear(&self) -> bool {
        *self == Filters::default()
    }

    fn limit(text: &str) -> Option<f64> {
        text.trim().parse::<f64>().ok().filter(|value| *value > 0.0)
    }

    /// Whether a row passes every filter but the kind.
    fn passes_but_kind(&self, row: &Row) -> bool {
        if !self.vendors.is_empty() && !self.vendors.contains(&row.vendor) {
            return false;
        }
        // A machine file matches any controller; a placeholder that names none matches none.
        if let Some(wanted) = &self.controller
            && match &row.controller {
                Some(own) => wanted != own,
                None => row.placeholder,
            }
        {
            return false;
        }
        for (limit, index) in [
            (Filters::limit(&self.min_x), 0),
            (Filters::limit(&self.min_y), 1),
        ] {
            if let Some(limit) = limit
                && !row.area.is_some_and(|area| area[index] >= limit)
            {
                return false;
            }
        }
        true
    }

    fn passes_kind(&self, row: &Row) -> bool {
        match self.kind {
            KindFilter::All => true,
            KindFilter::Cnc => row.kind == Kind::Cnc,
            KindFilter::Laser => row.kind == Kind::Laser,
        }
    }
}

/// Whether every word of `search` is in the row's name, vendor, id or a variant name, ignoring case.
#[must_use]
pub fn matches_search(row: &Row, search: &str) -> bool {
    let haystack = row.haystack();
    search
        .split_whitespace()
        .all(|word| haystack.contains(&word.to_lowercase()))
}

/// The rows that pass the search and every filter, in order.
#[must_use]
pub fn visible<'a>(rows: &'a [Row], search: &str, filters: &Filters) -> Vec<&'a Row> {
    rows.iter()
        .filter(|row| {
            matches_search(row, search) && filters.passes_but_kind(row) && filters.passes_kind(row)
        })
        .collect()
}

/// The counts of the segmented control: the rows the search and the other filters leave, all and per kind.
#[must_use]
pub fn kind_counts(rows: &[Row], search: &str, filters: &Filters) -> (usize, usize, usize) {
    let left: Vec<&Row> = rows
        .iter()
        .filter(|row| matches_search(row, search) && filters.passes_but_kind(row))
        .collect();
    let cnc = left.iter().filter(|row| row.kind == Kind::Cnc).count();
    let laser = left.iter().filter(|row| row.kind == Kind::Laser).count();
    (left.len(), cnc, laser)
}

/// The vendors with the number of rows each has among the rows the search and the other filters leave, files first.
#[must_use]
pub fn vendors(rows: &[Row], search: &str, filters: &Filters) -> Vec<(String, usize)> {
    let without = Filters {
        vendors: BTreeSet::new(),
        ..filters.clone()
    };
    let mut out: Vec<(String, usize)> = Vec::new();
    for row in rows.iter().filter(|row| {
        matches_search(row, search) && without.passes_but_kind(row) && without.passes_kind(row)
    }) {
        match out.iter_mut().find(|(vendor, _)| *vendor == row.vendor) {
            Some((_, count)) => *count += 1,
            None => out.push((row.vendor.clone(), 1)),
        }
    }
    out
}

/// The count in the header: `6 machines`, `1 of 6 machines`.
#[must_use]
pub fn header(shown: usize, total: usize) -> String {
    if shown == total {
        if total == 1 {
            "1 machine".to_owned()
        } else {
            format!("{total} machines")
        }
    } else {
        format!("{shown} of {total} machines")
    }
}

/// Where a value of the details comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tag {
    /// The vendor's (or the maintainer's own) source: its id.
    Source(String),
    /// The simulator filled it in.
    Assumed,
    /// A machine file.
    File,
    /// Saved for this machine by the customer (spec a9j7 part B): the library its memory file names.
    Saved,
    /// Not given and not needed.
    None,
}

/// One row of the details: label, value, tag and the tooltip of the tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    /// What the value is.
    pub label: String,
    /// The value with its unit; `-` when not stated.
    pub value: String,
    /// Where it comes from.
    pub tag: Tag,
    /// The tooltip of the tag.
    pub hover: Option<String>,
}

/// The details of the selected machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Details {
    /// `Sienci Labs · CNC · catalog`.
    pub caption: String,
    /// The machine's name.
    pub name: String,
    /// The line under it for a GRBL machine on the grblHAL simulator.
    pub stand_in: Option<String>,
    /// Name, vendor, kind and controller as rows are in the caption and the list; these are the values.
    pub rows: Vec<Detail>,
}

fn label(key: &str) -> String {
    match key {
        "travel_z" => "Z travel",
        "table" => "Table",
        "table_offset" => "Table offset",
        "table_top_z" => "Table top",
        "max_rate_z" => "Max Z",
        "steps_per_mm" => "Steps/mm",
        "acceleration_xy" => "Accel X/Y",
        "acceleration_z" => "Accel Z",
        "changer" => "Changer",
        "tool_setter" => "Tool setter",
        "touch_plate" => "Touch plate",
        "limit_switches" => "Homing",
        "controller" => "Controller",
        "kind" => "Kind",
        "spindle_rpm" => "Spindle",
        "transport" => "Transport",
        "baud" => "Baud",
        "optical_power_w" => "Laser power",
        "wavelength_nm" => "Wavelength",
        "s_max" => "S max",
        "air_assist" => "Air assist",
        "tool_change_scenario" => "Tool change",
        "tool_change_sensor" => "Sensor",
        other => {
            let spaced = other.replace('_', " ");
            let mut chars = spaced.chars();
            return chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            });
        }
    }
    .to_owned()
}

fn detail_of(fact: &FactRow, label: String, value: String) -> Detail {
    let (tag, hover) = match fact.origin {
        Origin::Vendor | Origin::Own => {
            let id = fact.source.clone().unwrap_or_else(|| {
                if fact.origin == Origin::Own {
                    "own"
                } else {
                    "vendor"
                }
                .to_owned()
            });
            let mut hover = Vec::new();
            hover.extend(fact.title.clone());
            hover.extend(fact.at.clone());
            hover.extend(fact.url.clone());
            (Tag::Source(id), Some(hover.join("\n")))
        }
        Origin::Assumed => (Tag::Assumed, Some(ASSUMED_HINT.to_owned())),
        Origin::Unstated => (Tag::None, None),
    };
    let value = if fact.origin == Origin::Unstated {
        "-".to_owned()
    } else {
        value
    };
    Detail {
        label,
        value,
        tag,
        hover,
    }
}

/// The Z travel and the table facts of a catalog entry, shown under the work area, in this order.
const TABLE_KEYS: [&str; 4] = ["travel_z", "table", "table_offset", "table_top_z"];

/// The keys of the laser facts of a catalog entry.
const LASER_KEYS: [&str; 4] = ["optical_power_w", "wavelength_nm", "s_max", "air_assist"];

/// The rows of an entry's facts: the work area as one row, equal X and Y rates as one, the rest as the catalog gives them.
fn fact_rows(facts: &[FactRow]) -> Vec<Detail> {
    let find = |key: &str| facts.iter().find(|fact| fact.key == key);
    let mut out = Vec::new();
    // What the entry says about its laser (power, S max, air assist) comes right after the work area: the details list shows
    // few rows and these are what a laser buyer looks for. The Z travel and the three table rows follow (spec mr92 part B,
    // ux-notes "Facts"), then the rest.
    let laser_key = |fact: &&FactRow| LASER_KEYS.contains(&fact.key.as_str());
    let early = |fact: &&FactRow| {
        fact.key == "travel_x" || laser_key(fact) || TABLE_KEYS.contains(&fact.key.as_str())
    };
    let ordered: Vec<&FactRow> = facts
        .iter()
        .filter(|fact| fact.key == "travel_x")
        .chain(facts.iter().filter(laser_key))
        .chain(
            TABLE_KEYS
                .iter()
                .filter_map(|key| facts.iter().find(|fact| fact.key == *key)),
        )
        .chain(facts.iter().filter(|fact| !early(fact)))
        .collect();
    for fact in ordered {
        match fact.key.as_str() {
            "travel_x" => {
                if let Some(y) = find("travel_y") {
                    let value = format!("{} x {} mm", span(&fact.value), span(&y.value));
                    out.push(detail_of(fact, "Work area".to_owned(), value));
                }
            }
            "travel_y" => {}
            "max_rate_x" => {
                let same = find("max_rate_y").filter(|y| {
                    y.value == fact.value && y.origin == fact.origin && y.source == fact.source
                });
                out.push(detail_of(
                    fact,
                    if same.is_some() { "Max X/Y" } else { "Max X" }.to_owned(),
                    fact.value.clone(),
                ));
            }
            "max_rate_y" => {
                let same = find("max_rate_x").is_some_and(|x| {
                    x.value == fact.value && x.origin == fact.origin && x.source == fact.source
                });
                if !same {
                    out.push(detail_of(fact, "Max Y".to_owned(), fact.value.clone()));
                }
            }
            "travel_z" => out.push(detail_of(
                fact,
                label("travel_z"),
                format!("{} mm", span(&fact.value)),
            )),
            key => out.push(detail_of(fact, label(key), fact.value.clone())),
        }
    }
    out
}

/// The length of a travel text like `0..810 mm` or `-120..0 mm` (`810`, `120`); the text itself when it is no range.
fn span(text: &str) -> String {
    let range = text.strip_suffix(" mm").unwrap_or(text);
    range
        .split_once("..")
        .and_then(|(from, to)| Some(to.parse::<f64>().ok()? - from.parse::<f64>().ok()?))
        .map_or_else(|| range.to_owned(), number)
}

/// The details of `row`: from the entry's facts (the default combination's for an entry with variants), or for a machine
/// file what the server told of it.
#[must_use]
pub fn details(row: &Row, sim: &Sim) -> Details {
    details_of(row, None, sim)
}

/// The details of `row` with the combination `machine` chosen (`None` or a name the row does not have: the default).
#[must_use]
pub fn details_of(row: &Row, machine: Option<&str>, sim: &Sim) -> Details {
    if row.file {
        return file_details(row, sim);
    }
    let wanted = machine
        .filter(|name| row.combination(name).is_some())
        .unwrap_or_else(|| row.default_machine());
    let entry = sim
        .start
        .catalog
        .as_ref()
        .and_then(|catalog| catalog.entries.iter().find(|entry| entry.id == wanted));
    let stand_in = entry
        .filter(|entry| !entry.placeholder)
        .and_then(|entry| entry.controller.as_ref())
        .and_then(|name| {
            if name.is_grbl() {
                Some("GRBL machine, simulated with grblHAL".to_owned())
            } else {
                stand_in_line_for(name)
            }
        });
    let mut rows = entry.map_or_else(Vec::new, |entry| fact_rows(&entry.facts));
    if !rows.iter().any(|detail| detail.label == "Work area") {
        // A combination whose variants disagree on the work area states none: the row says so.
        rows.insert(
            0,
            Detail {
                label: "Work area".to_owned(),
                value: "-".to_owned(),
                tag: Tag::None,
                hover: None,
            },
        );
    }
    // The library the machine remembers comes right after the first row (spec a9j7 part B).
    if let Some(tools) = crate::start_tools::saved_row(row, machine, sim) {
        rows.insert(1.min(rows.len()), tools);
    }
    Details {
        caption: format!("{} \u{b7} {} \u{b7} catalog", row.vendor, row.kind_text()),
        name: row.name.clone(),
        stand_in,
        rows,
    }
}

fn file_details(row: &Row, sim: &Sim) -> Details {
    let file = |label: &str, value: String| Detail {
        label: label.to_owned(),
        value,
        tag: Tag::File,
        hover: Some(format!("machines/{}.toml", row.id)),
    };
    let mut rows = vec![file("File", format!("machines/{}.toml", row.id))];
    // The server tells the travel of the machine it runs, not of the others it lists.
    if let Some(info) = &sim.info
        && info.config.machine.as_deref() == Some(row.id.as_str())
        && info.travel.len() >= 3
    {
        // A laser without a Z axis has a phantom third axis with no travel: no row for it.
        let span = |axis: usize| info.travel[axis].1 - info.travel[axis].0;
        rows.insert(
            0,
            file(
                "Work area",
                format!("{} x {} mm", number(span(0)), number(span(1))),
            ),
        );
        if !info.phantom_z {
            rows.push(file("Z travel", format!("{} mm", number(span(2)))));
        }
        if let Some(laser) = &info.laser {
            let tagged = |label: &str, assumed: bool, value: String| {
                let mut detail = file(label, value);
                if assumed {
                    detail.tag = Tag::Assumed;
                }
                detail
            };
            rows.push(tagged(
                "Laser power",
                false,
                format!("{} W", number(laser.power_w.0)),
            ));
            rows.push(tagged("S max", laser.s_max_assumed, number(laser.s_max.0)));
            rows.push(tagged(
                "Air assist",
                laser.air_assist_assumed,
                if laser.air_assist { "yes" } else { "no" }.to_owned(),
            ));
        }
        // The switches of the machine file: the home switches and the shut-off switches, each at its own position (spec anjs
        // part A2).
        for (label, kind) in [
            ("Home switches", machsim_core::switch::Kind::Limit),
            ("Shut-off switches", machsim_core::switch::Kind::Stop),
        ] {
            let text: Vec<String> = info
                .switches
                .iter()
                .filter(|switch| switch.kind == kind)
                .map(|switch| {
                    let letter = machsim_core::switch::axis_letter(switch.axis).to_uppercase();
                    format!("{letter} {}", number(switch.at.0).replace('-', "\u{2212}"))
                })
                .collect();
            if !text.is_empty() {
                rows.push(file(label, format!("{} mm", text.join(", "))));
            }
        }
        // The table as the machine file and its defaults make it (spec mr92 part B, ux-notes "Facts").
        let table = &info.table;
        let size = (table.x1.0 - table.x0.0, table.y1.0 - table.y0.0);
        rows.push(file(
            "Table",
            format!("{} × {} mm", number(size.0), number(size.1)),
        ));
        rows.push(file(
            "Table offset",
            format!(
                "{}, {} mm",
                number(info.travel[0].0 - table.x0.0),
                number(info.travel[1].0 - table.y0.0)
            ),
        ));
        if let Some(top) = table.top_z {
            rows.push(file("Table top", format!("{} mm", number(top.0))));
        }
    }
    if let Some(tools) = crate::start_tools::saved_row(row, Some(&row.id), sim) {
        rows.insert(1.min(rows.len()), tools);
    }
    Details {
        caption: format!("{} \u{b7} {} \u{b7} file", row.vendor, row.kind_text()),
        name: row.name.clone(),
        stand_in: None,
        rows,
    }
}
