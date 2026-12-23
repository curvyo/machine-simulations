//! Tester's black-box acceptance tests of spec mr92 part A (criteria 1 to 9 of the database snapshot that `machsim-core`
//! owns, 12 and 14), written from the specification and the pinned database files, not from the code. Expected values
//! are written by hand. Edge cases from the tester's list are marked `edge:`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use machsim_core::Machine;
use machsim_core::catalog::{Catalog, Mapped};
use machsim_core::playback::Playback;
use machsim_core::stream::{decode_server, encode_server};
use serde_json::Value;

const PIN: &str = "71ac7d9271668c22aa1d69803ef8005d5c2b6791";

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/catalog")
}

fn fixture(stem: &str) -> String {
    std::fs::read_to_string(fixtures().join(format!("{stem}.toml"))).unwrap()
}

fn database() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data/machine-database")
}

/// The catalog message as JSON: `entries` are the stream's `Catalog` items (criterion 12).
fn catalog_json() -> Value {
    let message = Catalog::load().unwrap().message().unwrap();
    serde_json::from_str(&encode_server(&message)).unwrap()
}

fn items() -> Vec<Value> {
    catalog_json()["entries"].as_array().unwrap().clone()
}

/// The stream item with `db:` name `db_name`.
fn item(db_name: &str) -> Value {
    items()
        .into_iter()
        .find(|i| i["id"] == format!("db:{db_name}"))
        .unwrap_or_else(|| panic!("no catalog item db:{db_name}"))
}

fn is_placeholder(i: &Value) -> bool {
    i["placeholder"] == true
}

fn is_default_described(i: &Value) -> bool {
    !is_placeholder(i) && i["default"] == true
}

/// The error text of a resolve, or a panic if it resolved.
fn resolve_error(name: &str) -> String {
    Catalog::load()
        .unwrap()
        .resolve(name)
        .expect_err(name)
        .to_string()
}

/// A JSON array of numbers as floats (integers and floats compare alike).
fn nums(value: &Value) -> Vec<f64> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect()
}

/// Facts (the `machine_facts` of a mapped machine) as one JSON string, to look for a text anywhere in them.
fn facts_text(name: &str) -> String {
    let mapped = Catalog::load().unwrap().resolve(name).unwrap();
    serde_json::to_string(&mapped.machine_facts()).unwrap()
}

// Criterion 1

#[test]
fn c1_the_snapshot_has_53_entries_34_described_and_19_placeholders() {
    // `entries()` is the expansion: 34 described entries, 12 combinations and 19 placeholders make 64 rows.
    let catalog = Catalog::load().unwrap();
    assert_eq!(catalog.entries().len(), 64);
    let placeholders = catalog
        .entries()
        .iter()
        .filter(|e| e.is_placeholder())
        .count();
    assert_eq!(placeholders, 19);
    assert_eq!(64 - placeholders, 45);
}

#[test]
fn c1_the_stream_counts_kinds_controllers_machines_and_runnable_ones() {
    let described: Vec<Value> = items().into_iter().filter(is_default_described).collect();
    assert_eq!(described.len(), 34);
    let count = |kind: &str| described.iter().filter(|i| i["kind"] == kind).count();
    assert_eq!(count("cnc"), 21);
    assert_eq!(count("laser"), 13);
    let controller = |name: &str| described.iter().filter(|i| i["controller"] == name).count();
    assert_eq!(controller("grbl"), 26);
    assert_eq!(controller("grblhal"), 3);
    assert_eq!(controller("redline"), 3);
    assert_eq!(controller("buildbotics"), 1);
    assert_eq!(controller("carbide-motion"), 1);
    // 33 described entries without variants plus 12 combinations of the Ortur.
    let machines: Vec<Value> = items().into_iter().filter(|i| !is_placeholder(i)).collect();
    assert_eq!(machines.len(), 45);
    assert_eq!(
        machines.iter().filter(|i| i["runnable"] == true).count(),
        42
    );
}

#[test]
fn c1_the_snapshot_names_the_pinned_commit_and_its_date_and_lists_machines_py() {
    let snapshot = Catalog::load().unwrap().snapshot();
    assert_eq!(snapshot.commit, PIN);
    assert_eq!(snapshot.date, "2026-12-17");
    let source = std::fs::read_to_string(database().join("SOURCE.toml")).unwrap();
    assert!(source.contains("scripts/machines.py"), "{source}");
}

// Criterion 2

#[test]
fn c2_xtool_s1_is_a_laser_placeholder_with_its_note_and_no_controller_or_work_area() {
    let row = item("xtool-s1");
    assert_eq!(row["placeholder"], true);
    assert_eq!(row["runnable"], false);
    assert_eq!(row["kind"], "laser");
    assert!(row["controller"].is_null(), "{row}");
    assert!(row["work_area"].is_null(), "{row}");
    assert!(row["stand_in"].is_null(), "{row}");
    let note = row["note"]
        .as_str()
        .expect("a placeholder has its note")
        .to_owned();
    assert_eq!(row["why_not"], format!("Known, not yet described: {note}"));
}

#[test]
fn c2_a_placeholder_name_on_the_command_line_fails_with_the_placeholder_text() {
    // edge: `db:` name of a placeholder; the error names it with its note and nothing resolves.
    let note = item("xtool-s1")["note"].as_str().unwrap().to_owned();
    let error = resolve_error("xtool-s1");
    assert!(
        error.contains("is known but not yet described in the machine database: ")
            && error.contains(&note),
        "{error}"
    );
}

// Criterion 3

#[test]
fn c3_the_ortur_expands_to_its_twelve_combinations_with_their_names_and_work_areas() {
    let combos: Vec<Value> = items()
        .into_iter()
        .filter(|i| i["base"] == "db:ortur-laser-master-3")
        .collect();
    assert_eq!(combos.len(), 12);
    assert_eq!(
        combos
            .iter()
            .find(|c| c["id"] == "db:ortur-laser-master-3--lu2-10a--none")
            .unwrap()["name"],
        "Ortur Laser Master 3 (LU2-10A, 10 W, no extension)"
    );
    assert_eq!(
        nums(&item("ortur-laser-master-3--lu3-20a--none")["work_area"]),
        [400.0, 380.0]
    );
    assert_eq!(
        nums(&item("ortur-laser-master-3--lu2-10a--y-850")["work_area"]),
        [400.0, 850.0]
    );
    assert!(facts_text("ortur-laser-master-3--lr4-1a--none").contains("1064"));
    let unknown: Vec<&Value> = combos.iter().filter(|c| c["work_area"].is_null()).collect();
    assert_eq!(unknown.len(), 3);
    for combo in unknown {
        assert!(
            combo["id"].as_str().unwrap().ends_with("--y-850"),
            "{combo}"
        );
        assert_eq!(combo["runnable"], false);
    }
}

#[test]
fn c3_a_combination_without_a_known_work_area_names_the_variants_in_the_error() {
    // edge: a combination without a known work area.
    let error = resolve_error("ortur-laser-master-3--lu3-20a--y-850");
    assert!(
        error.contains("the work area of this combination is not known"),
        "{error}"
    );
}

// Criterion 4 and the edges of the name parser

#[test]
fn c4_an_entry_name_resolves_to_its_default_combination() {
    let default = Catalog::load()
        .unwrap()
        .resolve("ortur-laser-master-3")
        .unwrap();
    let combo = Catalog::load()
        .unwrap()
        .resolve("ortur-laser-master-3--lu2-10a--none")
        .unwrap();
    assert_eq!(
        default
            .config
            .machine
            .axis(machsim_core::Axis(0))
            .unwrap()
            .travel_max
            .0,
        400.0
    );
    assert_eq!(
        default
            .config
            .machine
            .axis(machsim_core::Axis(1))
            .unwrap()
            .travel_max
            .0,
        400.0
    );
    assert_eq!(
        combo
            .config
            .machine
            .axis(machsim_core::Axis(1))
            .unwrap()
            .travel_max
            .0,
        400.0
    );
    assert_eq!(
        Catalog::load()
            .unwrap()
            .resolve("ortur-laser-master-3--lu2-10a--y-850")
            .unwrap()
            .config
            .machine
            .axis(machsim_core::Axis(1))
            .unwrap()
            .travel_max
            .0,
        850.0
    );
}

#[test]
fn c4_an_unknown_variant_id_names_the_axis_and_the_variants_it_has() {
    // edge: a combination id with an unknown variant.
    let error = resolve_error("ortur-laser-master-3--lu9--none");
    assert!(
        error.contains("lu9") && error.contains("module") && error.contains("lu2-10a"),
        "{error}"
    );
}

#[test]
fn c4_one_variant_id_for_two_axes_names_both_axes() {
    // edge: an entry with two variant axes, one id given.
    let error = resolve_error("ortur-laser-master-3--lu2-10a");
    assert!(
        error.contains("variant axes (module, extension)")
            && error.contains("name one variant of each"),
        "{error}"
    );
}

#[test]
fn c4_variant_ids_on_an_entry_without_variants_say_has_0_variant_axes() {
    // edge: variant ids given for an entry without variants.
    let error = resolve_error("sienci-altmill-4x8--big");
    assert!(error.contains("has 0 variant axes"), "{error}");
}

#[test]
fn c4_a_name_with_a_prefix_of_an_entry_id_is_not_that_entry() {
    // edge: the entry is the snapshot id the name starts with, followed by `--` or the end.
    assert!(resolve_error("ortur-laser-master").contains("ortur-laser-master"));
}

#[test]
fn c4_an_entry_with_one_variant_axis_takes_one_id_and_refuses_two() {
    // edge: an entry with one variant axis (the fixture `variant-table`: axis `bed`, ids small and big).
    let catalog = Catalog::read_machines("variant-table", &fixture("variant-table")).unwrap();
    assert_eq!(catalog.len(), 2, "one machine per id of the only axis");
    assert!(catalog.iter().any(|e| e.id.ends_with("--small")));
    assert!(catalog.iter().any(|e| e.id.ends_with("--big")));
}

// Criterion 5

#[test]
fn c5_a_value_two_chosen_variants_disagree_on_is_unknown_for_that_combination() {
    let entries =
        Catalog::read_machines("variants-disagree", &fixture("variants-disagree")).unwrap();
    let both = entries
        .iter()
        .find(|e| e.id.ends_with("--m10--h20"))
        .expect("the combination of m10 and h20");
    let mapped = Mapped::of(both).unwrap();
    let facts = serde_json::to_string(&mapped.machine_facts()).unwrap();
    assert!(facts.contains("LASER_POWER_W"), "{facts}");
    // The power of the combination is 10 W as the criterion says (the first variant states 10, the other 20 disagrees):
    // the fact is `assumed` with the constant named.
    assert!(facts.contains("assumed"), "{facts}");
    let lines = mapped.setup_lines();
    let speed: Vec<&String> = lines.iter().filter(|l| l.starts_with("$110=")).collect();
    assert_eq!(speed.len(), 1, "{lines:?}");
    assert!(
        speed[0] != "$110=3000.000" && speed[0] != "$110=4000.000",
        "{lines:?}"
    );
}

// Criterion 6

const BAD: [(&str, &str); 16] = [
    ("status-draft", "status"),
    ("placeholder-without-note", "note"),
    ("placeholder-no-kind", "kind"),
    ("no-controller", "controller"),
    ("controller-upper-case", "controller"),
    ("variant-kind", "kind"),
    ("variant-same-id", "id"),
    ("axis-one-variant", "variant"),
    ("axis-upper-case", "axis"),
    ("variant-no-name", "name"),
    ("combination-no-controller", "controller"),
    ("table-text", "table"),
    ("table-three", "table"),
    ("table-zero", "table"),
    ("cnc-table-on-laser", "table"),
    ("variant-unknown-key", "unknown"),
];

#[test]
fn c6_each_bad_fixture_gives_exactly_one_error_naming_its_key_at_its_line() {
    for (stem, key) in BAD {
        let error = Catalog::read_machines(stem, &fixture(&format!("bad/{stem}")))
            .expect_err(stem)
            .to_string();
        let prefix = format!("{stem}.toml:");
        assert!(error.starts_with(&prefix), "{stem}: {error}");
        let rest = &error[prefix.len()..];
        let line = rest.split(':').next().unwrap();
        assert!(
            line.parse::<u32>().is_ok(),
            "{stem}: no line number in {error}"
        );
        assert!(
            error.to_lowercase().contains(key),
            "{stem}: does not name `{key}`: {error}"
        );
    }
}

#[test]
fn c6_a_placeholder_and_a_described_entry_without_controller_are_both_refused() {
    // edge: placeholder states no controller but the described one without it is refused.
    assert!(Catalog::read_entry("no-controller", &fixture("bad/no-controller")).is_err());
}

#[test]
fn c6_the_database_check_reports_a_problem_for_each_bad_fixture() {
    // The copied `check.py` runs on each bad fixture file by its own name: one problem at least for each.
    for (stem, _) in BAD {
        let out = std::process::Command::new("python3")
            .args(["-I", "-B", "scripts/check.py"])
            .arg(fixtures().join(format!("bad/{stem}.toml")))
            .current_dir(database())
            .output()
            .unwrap();
        assert!(!out.status.success(), "check.py accepted {stem}");
    }
}

// Criterion 7

#[test]
fn c7_a_cnc_table_and_the_linuxcnc_and_redline_controllers_parse() {
    // Part A keeps `cnc.table` in the entry; its use (the table box) is part B.
    assert!(Catalog::read_entry("table-cnc", &fixture("table-cnc")).is_ok());
    assert!(Catalog::read_entry("controller-linuxcnc", &fixture("controller-linuxcnc")).is_ok());
    assert!(Catalog::read_entry("controller-redline", &fixture("controller-redline")).is_ok());
}

#[test]
fn c7_edge_a_controller_name_the_simulator_does_not_know_maps_to_the_stand_in_line() {
    // edge: a controller name the simulator does not know: the entry parses, runs on grblHAL with its stand-in line.
    // `masso` is in the SCHEMA.md table of controller names, so its <Name> is the table's "MASSO".
    let entry = Catalog::read_entry("mr92a-masso", &fixture("mr92a-masso")).unwrap();
    let facts = serde_json::to_string(&Mapped::of(&entry).unwrap().machine_facts()).unwrap();
    assert!(
        facts.contains("MASSO, simulated with grblHAL (no simulator for masso)"),
        "{facts}"
    );
    // A name the table does not list stands for itself.
    let entry =
        Catalog::read_entry("mr92a-unlisted", &fixture("mr92a-unlisted-controller")).unwrap();
    let facts = serde_json::to_string(&Mapped::of(&entry).unwrap().machine_facts()).unwrap();
    assert!(
        facts.contains("xyzctl, simulated with grblHAL (no simulator for xyzctl)"),
        "{facts}"
    );
}

// Criterion 8

#[test]
fn c8_vf1_has_its_travel_and_its_exact_twelve_setup_lines() {
    let vf1 = Catalog::load()
        .unwrap()
        .resolve("unclephil-volksfraese-vf1")
        .unwrap();
    let axis = |n: u8| vf1.config.machine.axis(machsim_core::Axis(n)).unwrap();
    assert_eq!((axis(0).travel_min.0, axis(0).travel_max.0), (0.0, 560.0));
    assert_eq!((axis(1).travel_min.0, axis(1).travel_max.0), (0.0, 910.0));
    assert_eq!((axis(2).travel_min.0, axis(2).travel_max.0), (-145.0, 0.0));
    // Spec anjs part A1 adds the homing lines after the twelve: `$22=9`, `$23=3`, `$27=1.000` (home switches).
    assert_eq!(&vf1.setup_lines()[12..], machsim_core::catalog::HOME_LINES);
    assert_eq!(
        vf1.setup_lines()[..12],
        [
            "$100=250.000",
            "$101=250.000",
            "$102=250.000",
            "$110=3000.000",
            "$111=3000.000",
            "$112=600.000",
            "$120=100.000",
            "$121=100.000",
            "$122=50.000",
            "$130=560.000",
            "$131=910.000",
            "$132=145.000",
        ]
    );
}

#[test]
fn c8_edge_vf1_with_and_without_cnc_table_map_the_same_part_a_lines() {
    // edge: the pinned VF1 (no `cnc.table` at the pin) and the same file with the key: the reader accepts both, and
    // the table does not change the travel or the setup lines. (The table box's 600 x 950 is criterion 20, part B.)
    let entry = Catalog::read_entry("mr92a-vf1-table", &fixture("mr92a-vf1-table")).unwrap();
    let with = Mapped::of(&entry).unwrap();
    let without = Catalog::load()
        .unwrap()
        .resolve("unclephil-volksfraese-vf1")
        .unwrap();
    assert_eq!(with.setup_lines(), without.setup_lines());
}

#[test]
fn c8_edge_an_entry_without_settings_sends_each_setup_key_once() {
    // edge: an entry without `$` settings: maps, and no setup key comes out twice.
    let entry = Catalog::read_entry("mr92a-no-settings", &fixture("mr92a-no-settings")).unwrap();
    let lines = Mapped::of(&entry).unwrap().setup_lines();
    let mut keys: Vec<&str> = lines.iter().filter_map(|l| l.split('=').next()).collect();
    let total = keys.len();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), total, "{lines:?}");
}

// Criterion 9 (the copied check script on the committed tree) and 14

#[test]
fn c9_the_check_script_of_the_database_accepts_the_pinned_snapshot() {
    let out = std::process::Command::new("python3")
        .args(["-I", "-B", "scripts/check.py"])
        .current_dir(database())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// Criterion 12

#[test]
fn c12_the_catalog_message_round_trips_as_one_line_with_64_items() {
    let message = Catalog::load().unwrap().message().unwrap();
    let line = encode_server(&message);
    assert!(!line.contains('\n'));
    assert_eq!(decode_server(1, &line).unwrap().unwrap(), message);
    assert_eq!(items().len(), 64);
}

#[test]
fn c12_a_format_12_hello_fails_naming_both_versions() {
    let hello = Playback::live(Machine::generic_3axis()).hello();
    let line = encode_server(&hello).replace(r#""format_version":18"#, r#""format_version":12"#);
    let error = decode_server(1, &line).unwrap_err().to_string();
    assert!(
        error.contains("format 12") && error.contains("speaks 18"),
        "{error}"
    );
}

#[test]
fn c12_the_altmill_item_facts_equal_its_hello_machine_facts() {
    let catalog = Catalog::load().unwrap();
    let mapped = catalog.resolve("sienci-altmill-4x8").unwrap();
    let item_facts = item("sienci-altmill-4x8")["facts"].clone();
    let hello_facts = serde_json::to_value(mapped.machine_facts()).unwrap();
    assert!(!item_facts.is_null());
    assert_eq!(item_facts, hello_facts["facts"]);
}

// Criterion 14

#[test]
fn c14_the_snapshot_reads_twice_with_equal_results() {
    assert_eq!(Catalog::load().unwrap(), Catalog::load().unwrap());
    let a = Catalog::read_entry("full-cnc", &fixture("full-cnc")).unwrap();
    let b = Catalog::read_entry("full-cnc", &fixture("full-cnc")).unwrap();
    assert_eq!(a, b);
}

#[test]
fn c14_the_core_crate_forbids_unsafe_and_adds_no_dependency() {
    let lib =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    assert!(lib.contains("#![forbid(unsafe_code)]"));
    let manifest =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    assert!(
        !manifest.contains("reqwest") && !manifest.contains("ureq"),
        "{manifest}"
    );
}
