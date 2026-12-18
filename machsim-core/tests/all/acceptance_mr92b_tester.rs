//! Tester's black-box acceptance tests of spec mr92 part B, criteria 15 to 20, 24 to 26, and the edges listed by the
//! tester (table smaller than the travel, offset off the table, `top_z` at and beyond the travel, laser with `top_z`,
//! tool longer than the Z travel, episodes that leave the table, a gauge-0 tool at the top, the database's VF1 with and
//! without `cnc.table`). Written from the specification and the shipped files, before reading the implementation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use machsim_core::catalog::{Catalog, Mapped};
use machsim_core::config::{parse_machine, parse_material, parse_tools};
use machsim_core::stock::StockBox;
use machsim_core::stream::WarningCode;
use machsim_core::table_run::TableRun;
use machsim_core::{Machine, Mm};
use serde_json::Value;

use crate::support::polyline_events;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn shipped(folder: &str, stem: &str) -> String {
    std::fs::read_to_string(root().join(format!("config/{folder}/{stem}.toml"))).unwrap()
}

fn fixture_text(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/config")
            .join(name),
    )
    .unwrap()
}

/// A mill of Z -100..0 on X 0..300, Y 0..180 at 250 steps/mm, with `extra` appended (a `[table]` section).
fn mill(extra: &str) -> String {
    format!(
        "format_version = 1\nname = \"Tester mill\"\n\n[axis.x]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 300\n\n\
         [axis.y]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 180\n\n[axis.z]\nsteps_per_mm = 250\n\
         travel_min = -100\ntravel_max = 0\n\n{extra}\n"
    )
}

fn table_of(text: &str) -> (f64, f64, f64, f64, Option<f64>) {
    let machine = parse_machine("t.toml", text).unwrap().machine;
    let t = machine.table();
    (t.x0.0, t.y0.0, t.x1.0, t.y1.0, t.top_z.map(|z| z.0))
}

/// The one-based line of the first line that starts with `key` (after blanks).
fn line_of(text: &str, key: &str) -> usize {
    text.lines()
        .position(|l| l.trim_start().starts_with(key))
        .unwrap_or_else(|| panic!("no line starting with {key}"))
        + 1
}

/// The error of a machine text must be one line `t.toml:<line>:<column>: <message>` on the line of `key`.
fn assert_error_on(text: &str, key: &str) {
    let error = parse_machine("t.toml", text).expect_err("the file must fail");
    assert_eq!(error.file, "t.toml");
    assert_eq!(error.line, line_of(text, key), "line of {key}: {error}");
    assert!(error.column >= 1, "{error}");
    assert!(
        error.message.contains(key),
        "the message must name {key}: {error}"
    );
    let text_line = error.to_string();
    assert!(
        text_line.starts_with(&format!("t.toml:{}:", error.line)),
        "{text_line}"
    );
    assert_eq!(text_line.lines().count(), 1, "one line only: {text_line}");
}

// Criterion 15

#[test]
fn c15_table_top_and_size_with_centred_offset_gives_the_expected_box() {
    let text = mill("[table]\ntop_z = -50\nsize = [800, 1200]");
    // travel X 0..300 here; the criterion's 560 x 910 travel is built below in the same way with its own numbers.
    let (x0, y0, x1, y1, top) = table_of(&text);
    assert_eq!(
        (x0, x1),
        (-250.0, 550.0),
        "300 travel, 800 table centred: offset (800 - 300) / 2"
    );
    assert_eq!(
        (y0, y1),
        (-510.0, 690.0),
        "180 travel, 1200 table centred: offset (1200 - 180) / 2"
    );
    assert_eq!(top, Some(-50.0));
}

#[test]
fn c15_the_criterion_numbers_560_by_910_with_800_by_1200_centred() {
    let text = "format_version = 1\nname = \"VF1 like\"\n\n[axis.x]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 560\n\n\
         [axis.y]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 910\n\n[axis.z]\nsteps_per_mm = 250\n\
         travel_min = -60\ntravel_max = 0\n\n[table]\ntop_z = -50\nsize = [800, 1200]\n";
    assert_eq!(table_of(text), (-120.0, -145.0, 680.0, 1055.0, Some(-50.0)));
    let zero = text.replace("size = [800, 1200]", "size = [800, 1200]\noffset = [0, 0]");
    assert_eq!(table_of(&zero), (0.0, 0.0, 800.0, 1200.0, Some(-50.0)));
}

#[test]
fn c15_without_a_table_section_the_table_is_the_travel_plus_20_and_top_at_the_lowest_z() {
    let hobby = shipped("machines", "hobby-router");
    let without = hobby.split("[table]").next().unwrap();
    assert_eq!(table_of(without), (-20.0, -20.0, 320.0, 200.0, Some(-60.0)));
    // The shipped hobby router states top_z -60 and nothing else: its table is the same box.
    assert_eq!(table_of(&hobby), (-20.0, -20.0, 320.0, 200.0, Some(-60.0)));
}

// Criterion 16: one error line per case, naming the key.

#[test]
fn c16_size_with_a_zero_side_fails_on_size() {
    assert_error_on(&mill("[table]\nsize = [800, 0]"), "size");
}

#[test]
fn c16_size_with_one_number_fails_on_size() {
    assert_error_on(&mill("[table]\nsize = [800]"), "size");
}

#[test]
fn c16_size_above_100000_fails_on_size() {
    assert_error_on(&mill("[table]\nsize = [100001, 10]"), "size");
}

#[test]
fn c16_offset_without_size_fails_on_offset() {
    assert_error_on(&mill("[table]\noffset = [5, 5]"), "offset");
}

#[test]
fn c16_offset_above_100000_fails_on_offset() {
    assert_error_on(
        &mill("[table]\nsize = [800, 1200]\noffset = [200000, 0]"),
        "offset",
    );
}

#[test]
fn c16_top_z_above_the_travel_max_fails_on_top_z() {
    assert_error_on(&mill("[table]\ntop_z = 5"), "top_z");
}

#[test]
fn c16_unknown_key_in_table_fails_on_that_key() {
    assert_error_on(&mill("[table]\ncolour = \"red\""), "colour");
}

#[test]
fn c16_top_z_on_a_laser_fails_on_top_z() {
    let text = format!(
        "{}\n[table]\ntop_z = -5\n",
        fixture_text("machine-laser-valid.toml")
    );
    assert_error_on(&text, "top_z");
}

// Edge: top_z exactly at the travel max and below the travel minimum are both accepted.

#[test]
fn edge_top_z_at_the_travel_max_is_accepted() {
    assert_eq!(table_of(&mill("[table]\ntop_z = 0")).4, Some(0.0));
}

#[test]
fn edge_top_z_below_the_travel_minimum_is_accepted_and_kept() {
    // Spec: at most the Z travel_max, no lower bound in the table; the table top is where it says.
    assert_eq!(table_of(&mill("[table]\ntop_z = -130")).4, Some(-130.0));
}

// Edge: a table smaller than the travel.

#[test]
fn edge_a_table_smaller_than_the_travel_is_centred_on_it() {
    // offset = (100 - 300) / 2 = -100 on X and (100 - 180) / 2 = -40 on Y: the table lies inside the travel's span.
    assert_eq!(
        table_of(&mill("[table]\nsize = [100, 100]")),
        (100.0, 40.0, 200.0, 140.0, Some(-100.0))
    );
}

// Edge: an offset that puts the travel partly off the table.

#[test]
fn edge_an_offset_that_leaves_the_travel_partly_off_the_table() {
    let text = mill("[table]\nsize = [300, 180]\noffset = [50, 0]");
    assert_eq!(table_of(&text), (-50.0, 0.0, 250.0, 180.0, Some(-100.0)));
}

// Criterion 17

#[test]
fn c17_the_built_in_machine_table_is_minus_20_to_320_by_minus_20_to_220_at_minus_20() {
    let machine = Machine::generic_3axis();
    let table = machine.table();
    assert_eq!(
        (
            table.x0.0,
            table.y0.0,
            table.x1.0,
            table.y1.0,
            table.top_z.map(|z| z.0)
        ),
        (-20.0, -20.0, 320.0, 220.0, Some(-20.0))
    );
}

#[test]
fn c17_the_built_in_default_stock_lies_at_z_minus_20_to_0_on_that_table() {
    let on_table = StockBox::default_box().resting_on(Mm(-20.0));
    assert_eq!(
        on_table,
        StockBox::default_box(),
        "the default box already lies at -20..0"
    );
    assert_eq!(on_table.top_z, Mm(0.0));
}

// Criterion 18

#[test]
fn c18_the_pine_blank_on_hobby_router_lies_at_z_minus_60_to_minus_40() {
    let material = parse_material("pine.toml", &shipped("materials", "pine")).unwrap();
    let blank = material.blank_on(Some(Mm(-60.0)));
    assert_eq!(blank.top_z, Mm(-40.0));
    assert_eq!(
        (blank.x0, blank.y0, blank.x1, blank.y1),
        (
            material.bounds.x0,
            material.bounds.y0,
            material.bounds.x1,
            material.bounds.y1
        )
    );
}

#[test]
fn c18_a_material_with_top_z_stays_where_it_says_on_any_table() {
    let material = parse_material("pine-probe.toml", &shipped("materials", "pine-probe")).unwrap();
    assert_eq!(material.blank_on(Some(Mm(-100.0))).top_z, Mm(-60.0));
    assert_eq!(
        material.blank_on(Some(Mm(-100.0))).top_z,
        material.bounds.top_z
    );
}

// Criterion 19 (the stock's bounds; the riser and the warning are in the server and app tests)

#[test]
fn c19_pine_probe_on_probe_router_spans_minus_80_to_minus_60() {
    let material = parse_material("pine-probe.toml", &shipped("materials", "pine-probe")).unwrap();
    let blank = material.blank_on(Some(Mm(-100.0)));
    assert_eq!(blank.top_z, Mm(-60.0));
}

#[test]
fn c19_a_material_top_at_minus_130_stays_at_minus_130_on_the_vf1_table() {
    // Thickness 20 with top -130 and the table at -145: the stock stays where it says (its bottom 5 mm into the table).
    let text = "format_version = 1\nname = \"Pine deep\"\ncolor = \"#d8b27a\"\n\n[stock]\nx0 = 0\ny0 = 0\nx1 = 100\ny1 = 60\n\
                thickness = 20\ntop_z = -130\ncell = 0.15\n";
    let material = parse_material("deep.toml", text).unwrap();
    assert_eq!(material.blank_on(Some(Mm(-145.0))).top_z, Mm(-130.0));
}

// Criterion 20: the database's VF1 with and without cnc.table.

fn db_entry(stem: &str) -> String {
    std::fs::read_to_string(
        root()
            .join("machsim-core/data/machine-database/data/machines")
            .join(format!("{stem}.toml")),
    )
    .unwrap()
}

fn facts_json(mapped: &Mapped) -> Value {
    serde_json::from_str(&serde_json::to_string(&mapped.machine_facts()).unwrap()).unwrap()
}

/// The JSON object that holds `text` as a string value (a fact row), if any.
fn object_with(value: &Value, text: &str) -> Option<Value> {
    match value {
        Value::Object(map) => {
            if map
                .values()
                .any(|v| v.as_str().is_some_and(|s| s.contains(text)))
            {
                return Some(value.clone());
            }
            map.values().find_map(|v| object_with(v, text))
        }
        Value::Array(items) => items.iter().find_map(|v| object_with(v, text)),
        _ => None,
    }
}

#[test]
fn c20_vf1_without_cnc_table_is_600_by_950_assumed_at_minus_20_to_930() {
    let text = db_entry("unclephil-volksfraese-vf1")
        .lines()
        .filter(|l| !l.trim_start().starts_with("table"))
        .collect::<Vec<_>>()
        .join("\n");
    let entry = Catalog::read_entry("unclephil-volksfraese-vf1", &text).unwrap();
    let mapped = Mapped::of(&entry).unwrap();
    let t = mapped.config.machine.table();
    assert_eq!(
        (t.x0.0, t.y0.0, t.x1.0, t.y1.0, t.top_z.map(|z| z.0)),
        (-20.0, -20.0, 580.0, 930.0, Some(-145.0))
    );
    let json = facts_json(&mapped);
    let table_row = object_with(&json, "600 × 950 mm").expect("a table fact of 600 x 950 mm");
    assert!(table_row.to_string().contains("assumed"), "{table_row}");
    let offset_row = object_with(&json, "20, 20 mm").expect("table_offset 20, 20 mm");
    assert!(offset_row.to_string().contains("assumed"), "{offset_row}");
    let top_row = object_with(&json, "-145 mm").expect("table_top_z -145 mm");
    assert!(top_row.to_string().contains("assumed"), "{top_row}");
}

#[test]
fn c20_vf1_with_cnc_table_is_800_by_1200_own_with_offset_120_145() {
    let mapped = Mapped::of(
        &Catalog::load()
            .unwrap()
            .lookup("unclephil-volksfraese-vf1")
            .unwrap()
            .clone(),
    )
    .unwrap();
    let t = mapped.config.machine.table();
    assert_eq!(
        (t.x0.0, t.y0.0, t.x1.0, t.y1.0, t.top_z.map(|z| z.0)),
        (-120.0, -145.0, 680.0, 1055.0, Some(-145.0))
    );
    let json = facts_json(&mapped);
    let row = object_with(&json, "800 × 1200 mm").expect("the 800 x 1200 table");
    assert!(row.to_string().contains("own"), "{row}");
    assert!(
        object_with(&json, "120, 145 mm")
            .expect("offset row")
            .to_string()
            .contains("assumed")
    );
}

#[test]
fn c20_sienci_altmill_4x8_table_is_1305_by_2500_assumed_at_minus_210() {
    let mapped = Catalog::load()
        .unwrap()
        .resolve("sienci-altmill-4x8")
        .unwrap();
    let t = mapped.config.machine.table();
    assert_eq!(t.x1.0 - t.x0.0, 1305.0);
    assert_eq!(t.y1.0 - t.y0.0, 2500.0);
    assert_eq!(t.top_z.map(|z| z.0), Some(-210.0));
    let json = facts_json(&mapped);
    assert!(
        object_with(&json, "1305")
            .expect("a 1305 fact")
            .to_string()
            .contains("assumed")
    );
}

#[test]
fn c20_falcon2_40w_has_assumed_table_and_no_table_top_row() {
    let mapped = Catalog::load()
        .unwrap()
        .resolve("creality-falcon2-40w")
        .unwrap();
    let json = facts_json(&mapped).to_string();
    assert!(json.contains("table"), "the laser's bed is a table fact");
    assert!(
        !json.contains("table_top_z"),
        "a laser has no table top row"
    );
    assert!(mapped.config.machine.table().top_z.is_none());
}

// Criterion 24: the tool in the table (probe-router, table top -100, probe-tools T1 gauge 40).

fn probe_router() -> Machine {
    parse_machine("probe-router.toml", &shipped("machines", "probe-router"))
        .unwrap()
        .machine
}

fn probe_tools() -> machsim_core::cut::ToolTable {
    parse_tools("probe-tools.toml", &shipped("tools", "probe-tools"))
        .unwrap()
        .tools
}

fn warnings_along(
    machine: &Machine,
    tools: machsim_core::cut::ToolTable,
    points: &[[f64; 3]],
    tool: u32,
) -> Vec<machsim_core::table_run::TableWarning> {
    let mut run = TableRun::new(machine, tools, None).expect("a mill has a table top");
    for event in polyline_events(points, tool) {
        run.apply(&event);
    }
    run.warnings().to_vec()
}

#[test]
fn c24_the_probe_router_tool_in_the_table_gives_exactly_two_warnings_with_the_stated_text_and_depth()
 {
    let path = [
        [0.0, 0.0, 0.0],
        [100.0, 100.0, 0.0],
        [100.0, 100.0, -70.0],
        [100.0, 100.0, -50.0],
        [100.0, 100.0, -65.0],
        [100.0, 100.0, 0.0],
    ];
    let w = warnings_along(&probe_router(), probe_tools(), &path, 1);
    assert_eq!(w.len(), 2, "{w:?}");
    for warning in &w {
        assert_eq!((warning.x.0, warning.y.0), (100.0, 100.0));
        assert!(
            (warning.tip_z.0 - -100.004).abs() < 1e-6,
            "tip {:?}",
            warning.tip_z
        );
        assert!(
            (warning.depth().0 - 0.004).abs() < 1e-6,
            "depth {:?}",
            warning.depth()
        );
        assert_eq!(warning.top_z.0, -100.0);
    }
    assert!(w[1].at > w[0].at);
    assert_eq!(
        w[0].text(),
        "Tool in the table at X 100 Y 100: tip Z -100.004 is 0.004 mm below the table top -100"
    );
}

#[test]
fn c24_moving_to_minus_60_puts_the_tip_exactly_on_the_top_and_gives_none() {
    let path = [
        [0.0, 0.0, 0.0],
        [100.0, 100.0, 0.0],
        [100.0, 100.0, -60.0],
        [100.0, 100.0, 0.0],
    ];
    assert!(warnings_along(&probe_router(), probe_tools(), &path, 1).is_empty());
}

#[test]
fn c24_the_same_moves_on_a_table_that_leaves_x100_y100_off_give_none() {
    let text = mill("[table]\ntop_z = -100\nsize = [50, 50]\noffset = [0, 0]");
    let machine = parse_machine("off.toml", &text).unwrap().machine;
    let path = [
        [0.0, 0.0, 0.0],
        [100.0, 100.0, 0.0],
        [100.0, 100.0, -70.0],
        [100.0, 100.0, -50.0],
        [100.0, 100.0, -65.0],
        [100.0, 100.0, 0.0],
    ];
    assert!(warnings_along(&machine, probe_tools(), &path, 1).is_empty());
}

#[test]
fn c24_a_laser_run_never_gives_a_tool_in_the_table() {
    let laser = parse_machine("laser.toml", &fixture_text("machine-laser-valid.toml"))
        .unwrap()
        .machine;
    assert!(TableRun::new(&laser, probe_tools(), None).is_none());
}

#[test]
fn c24_two_replays_give_identical_warnings() {
    let path = [
        [0.0, 0.0, 0.0],
        [100.0, 100.0, 0.0],
        [100.0, 100.0, -70.0],
        [100.0, 100.0, -50.0],
        [100.0, 100.0, -65.0],
        [100.0, 100.0, 0.0],
    ];
    let a = warnings_along(&probe_router(), probe_tools(), &path, 1);
    let b = warnings_along(&probe_router(), probe_tools(), &path, 1);
    assert_eq!(a, b);
}

// Edges of the warning

#[test]
fn edge_a_tool_longer_than_the_z_travel_warns_once_while_it_stays_over_the_table() {
    let tools = parse_tools(
        "long.toml",
        "format_version = 1\nname = \"Long\"\n\n[[tool]]\nnumber = 1\nname = \"Long\"\n\
        kind = \"flat\"\ndiameter = 6\ngauge_length = 150\n",
    )
    .unwrap()
    .tools;
    let path = [
        [0.0, 0.0, 0.0],
        [100.0, 100.0, 0.0],
        [100.0, 100.0, -50.0],
        [100.0, 100.0, -100.0],
    ];
    let w = warnings_along(&probe_router(), tools, &path, 1);
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].tip_z.0 < -100.001);
}

#[test]
fn edge_an_episode_ends_when_the_tool_leaves_the_table_sideways_and_a_return_starts_a_new_one() {
    let text = mill("[table]\ntop_z = -100\nsize = [100, 100]\noffset = [0, 0]");
    let machine = parse_machine("small.toml", &text).unwrap().machine;
    let path = [
        [50.0, 50.0, 0.0],
        [50.0, 50.0, -70.0],
        [150.0, 50.0, -70.0],
        [50.0, 50.0, -70.0],
    ];
    let w = warnings_along(&machine, probe_tools(), &path, 1);
    assert_eq!(w.len(), 2, "{w:?}");
    assert!(
        w[1].x.0 <= 100.0 + 1e-6,
        "the second warning is back over the table: {:?}",
        w[1]
    );
}

#[test]
fn edge_a_gauge_zero_tool_at_the_top_gives_none_and_one_step_lower_gives_one() {
    let zero = parse_tools(
        "zero.toml",
        "format_version = 1\nname = \"Zero\"\n\n[[tool]]\nnumber = 1\nname = \"Zero\"\n\
        kind = \"flat\"\ndiameter = 6\ngauge_length = 0\n",
    )
    .unwrap()
    .tools;
    let at_top = [[100.0, 100.0, 0.0], [100.0, 100.0, -100.0]];
    assert!(warnings_along(&probe_router(), zero.clone(), &at_top, 1).is_empty());
    let below = [[100.0, 100.0, 0.0], [100.0, 100.0, -100.01]];
    assert_eq!(warnings_along(&probe_router(), zero, &below, 1).len(), 1);
}

#[test]
fn edge_the_table_of_a_machine_without_a_table_section_is_the_travel_plus_20() {
    let text = mill("");
    assert_eq!(table_of(&text), (-20.0, -20.0, 320.0, 200.0, Some(-100.0)));
}

// Criterion 25: the warning codes' wire names.

#[test]
fn c25_both_new_warning_codes_have_their_wire_names() {
    assert_eq!(
        serde_json::to_string(&WarningCode::ToolInTable).unwrap(),
        "\"tool_in_table\""
    );
    assert_eq!(
        serde_json::to_string(&WarningCode::StockInTable).unwrap(),
        "\"stock_in_table\""
    );
}

// Criterion 26: the shipped files.

#[test]
fn c26_shipped_tables_are_as_the_spec_states() {
    let atc = parse_machine("atc-router.toml", &shipped("machines", "atc-router"))
        .unwrap()
        .machine
        .table();
    assert_eq!(
        (
            atc.x0.0,
            atc.x1.0,
            atc.y0.0,
            atc.y1.0,
            atc.top_z.map(|z| z.0)
        ),
        (-40.0, 640.0, -60.0, 460.0, Some(-120.0))
    );
    let hobby = parse_machine("hobby-router.toml", &shipped("machines", "hobby-router"))
        .unwrap()
        .machine
        .table();
    assert_eq!(hobby.top_z.map(|z| z.0), Some(-60.0));
    let probe = parse_machine("probe-router.toml", &shipped("machines", "probe-router"))
        .unwrap()
        .machine
        .table();
    assert_eq!(probe.top_z.map(|z| z.0), Some(-100.0));
}

#[test]
fn c26_the_shipped_lasers_have_bed_tables_with_a_null_top() {
    for stem in ["diode-laser-10w", "diode-laser-curve"] {
        let machine = parse_machine(&format!("{stem}.toml"), &shipped("machines", stem))
            .unwrap()
            .machine;
        let t = machine.table();
        assert_eq!(
            (t.x0.0, t.y0.0, t.x1.0, t.y1.0),
            (-20.0, -20.0, 420.0, 420.0),
            "{stem}"
        );
        assert!(t.top_z.is_none(), "{stem}");
    }
}

#[test]
fn c26_the_config_formats_doc_documents_the_table_and_both_warnings() {
    let doc = std::fs::read_to_string(root().join("docs/config-formats.md")).unwrap();
    for needle in ["[table]", "tool_in_table", "stock_in_table"] {
        assert!(
            doc.contains(needle),
            "docs/config-formats.md must name {needle}"
        );
    }
}
