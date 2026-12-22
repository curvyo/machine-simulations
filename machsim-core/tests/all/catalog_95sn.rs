//! Spec 95sn part A criteria 1 to 9: the snapshot, the strict reader, the mapping with its origins, the setup lines.
//! Expected values come from the spec and the snapshot's files, written by hand.

use std::path::{Path, PathBuf};
use std::process::Command;

use machsim_core::catalog::{Catalog, FactRow, Mapped, Origin};
use machsim_core::{Axis, Mm};

fn catalog() -> Catalog {
    Catalog::load().unwrap()
}

/// The 23 entries of the snapshot `a8e705b` this spec was written for (spec mr92 moved the pin; the counts below are those entries').
const A8E705B: [&str; 23] = [
    "atomstack-a5-pro",
    "creality-falcon2-12w",
    "creality-falcon2-22w",
    "creality-falcon2-40w",
    "foxalien-4040-xe",
    "foxalien-masuter-pro",
    "neje-master-2s-max",
    "ortur-laser-master-3",
    "sainsmart-genmitsu-3018-prover-v2",
    "sainsmart-genmitsu-3020-pro-max-v2",
    "sainsmart-genmitsu-3020-pro-max",
    "sainsmart-genmitsu-4040-pro",
    "sainsmart-genmitsu-proverxl-4030-v2",
    "sainsmart-genmitsu-proverxl-4030",
    "sculpfun-s10",
    "sienci-altmill-2x4",
    "sienci-altmill-4x4",
    "sienci-altmill-4x8",
    "sienci-longmill-mk2-12x30",
    "sienci-longmill-mk2-30x30",
    "sienci-longmill-mk2-48x30",
    "twotrees-tts-55-pro",
    "xtool-d1-pro",
];

/// A mapping of any entry, a laser included; an entry with variants is its default combination.
fn mapped(id: &str) -> Mapped {
    catalog().resolve(id).unwrap()
}

fn old_entries() -> Vec<Mapped> {
    A8E705B.iter().map(|id| mapped(id)).collect()
}

fn row<'a>(mapped: &'a Mapped, key: &str) -> &'a FactRow {
    mapped
        .facts
        .iter()
        .find(|row| row.key == key)
        .unwrap_or_else(|| panic!("no fact `{key}`"))
}

fn travel(mapped: &Mapped, axis: u8) -> (Mm, Mm) {
    let axis = mapped.config.machine.axis(Axis(axis)).unwrap();
    (axis.travel_min, axis.travel_max)
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/catalog")
}

#[test]
fn c1_the_snapshot_names_its_commit_and_keeps_the_ids_sorted() {
    // The counts of the pinned snapshot are spec mr92 criterion 1 (catalog_mr92.rs).
    let catalog = catalog();
    let ids: Vec<&str> = catalog.entries().iter().map(|e| e.id.as_str()).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
    assert!(A8E705B.iter().all(|id| catalog.resolve(id).is_ok()));
    let snapshot = catalog.snapshot();
    assert_eq!(snapshot.commit, "71ac7d9271668c22aa1d69803ef8005d5c2b6791");
    assert_eq!(snapshot.date, "2026-12-17");
}

#[test]
fn c2_origins_of_the_rates_steps_acceleration_and_z_travel() {
    let all = old_entries();
    let with =
        |key: &str, origin: Origin| all.iter().filter(|m| row(m, key).origin == origin).count();
    assert_eq!(with("max_rate_x", Origin::Vendor), 15);
    assert_eq!(with("max_rate_x", Origin::Assumed), 8);
    assert_eq!(with("max_rate_z", Origin::Vendor), 5);
    assert_eq!(with("max_rate_z", Origin::Assumed), 18);
    for key in ["steps_per_mm", "acceleration_xy", "acceleration_z"] {
        assert_eq!(with(key, Origin::Assumed), 23, "{key}");
    }
    assert_eq!(with("travel_z", Origin::Vendor), 14);
    assert_eq!(with("travel_z", Origin::Assumed), 9);
    // the two FoxAliens are the X rates that come from `$110`, not from `max_speed`
    let from_setting: Vec<&str> = all
        .iter()
        .filter(|m| row(m, "max_rate_x").source.as_deref() == Some("defaults"))
        .map(|m| m.id.as_str())
        .collect();
    assert_eq!(from_setting, ["foxalien-4040-xe", "foxalien-masuter-pro"]);
}

#[test]
fn c3_the_altmill_4x8() {
    let m = mapped("sienci-altmill-4x8");
    assert_eq!(travel(&m, 0), (Mm(0.0), Mm(1265.0)));
    assert_eq!(travel(&m, 1), (Mm(0.0), Mm(2460.0)));
    assert_eq!(travel(&m, 2), (Mm(-210.0), Mm(0.0)));
    for axis in 0..3 {
        let a = m.config.machine.axis(Axis(axis)).unwrap();
        assert!((a.steps_per_mm.0 - 250.0).abs() < 1e-9);
    }
    assert_eq!(m.config.machine.name(), "Sienci AltMill 4x8");
    for (key, value) in [
        ("travel_x", "0..1265 mm"),
        ("travel_y", "0..2460 mm"),
        ("travel_z", "-210..0 mm"),
    ] {
        let r = row(&m, key);
        assert_eq!(
            (r.value.as_str(), r.origin),
            (value, Origin::Vendor),
            "{key}"
        );
        assert_eq!(r.source.as_deref(), Some("specs"));
    }
    assert_eq!(
        row(&m, "travel_z").at.as_deref(),
        Some("Machine Dimensions and Cutting Areas: 4x8 Cutting Area 1265 x 2460 x 210 mm")
    );
    let steps = row(&m, "steps_per_mm");
    assert_eq!(
        (steps.value.as_str(), steps.origin),
        ("250 steps/mm", Origin::Assumed)
    );
    assert_eq!(steps.constant.as_deref(), Some("STEPS_PER_MM"));
    for key in ["max_rate_x", "max_rate_y"] {
        let r = row(&m, key);
        assert_eq!(
            (r.value.as_str(), r.origin),
            ("25000 mm/min", Origin::Vendor),
            "{key}"
        );
    }
    let z = row(&m, "max_rate_z");
    assert_eq!(
        (z.value.as_str(), z.origin),
        ("1000 mm/min", Origin::Assumed)
    );
    assert_eq!(z.constant.as_deref(), Some("MAX_RATE_Z"));
    assert_eq!(row(&m, "controller").value, "grblhal");
    assert_eq!(m.machine_facts().stand_in_line, None);
    assert_eq!(row(&m, "limit_switches").value, "fitted");
    assert_eq!(row(&m, "limit_switches").origin, Origin::Vendor);
    let changer = row(&m, "changer");
    assert_eq!(
        (
            changer.value.as_str(),
            changer.origin,
            changer.constant.as_deref()
        ),
        ("manual, change time 0 s", Origin::Assumed, Some("CHANGER"))
    );
    assert_eq!(m.config.changer, machsim_core::changer::Changer::default());
    assert!(m.config.setter.is_none() && m.config.plate.is_none());
    assert_eq!(
        row(&m, "tool_setter").constant.as_deref(),
        Some("NO_SETTER")
    );
    assert_eq!(row(&m, "touch_plate").constant.as_deref(), Some("NO_PLATE"));
}

#[test]
fn c4_the_longmill_takes_its_rates_from_the_eeprom_settings() {
    let m = mapped("sienci-longmill-mk2-30x30");
    for (key, value) in [
        ("max_rate_x", "4000 mm/min"),
        ("max_rate_y", "4000 mm/min"),
        ("max_rate_z", "3000 mm/min"),
    ] {
        let r = row(&m, key);
        assert_eq!(
            (r.value.as_str(), r.origin),
            (value, Origin::Vendor),
            "{key}"
        );
        assert_eq!(r.source.as_deref(), Some("eeprom"), "{key}");
    }
    assert_eq!(travel(&m, 0), (Mm(0.0), Mm(810.0)));
    assert_eq!(travel(&m, 1), (Mm(0.0), Mm(855.0)));
    assert_eq!(travel(&m, 2), (Mm(-120.0), Mm(0.0)));
    let spindle = row(&m, "spindle_rpm");
    assert_eq!(
        (spindle.value.as_str(), spindle.origin),
        ("15000..25000 rpm", Origin::Vendor)
    );
    assert_eq!(row(&m, "controller").value, "grbl");
    assert!(m.machine_facts().stand_in_line.unwrap().contains("grblHAL"));
    assert_eq!(m.machine_facts().id, "db:sienci-longmill-mk2-30x30");
}

#[test]
fn c5_a_genmitsu_a_laser_and_the_xtool() {
    let g = mapped("sainsmart-genmitsu-3020-pro-max");
    for (key, value) in [
        ("max_rate_x", "3000 mm/min"),
        ("max_rate_y", "3000 mm/min"),
        ("max_rate_z", "1000 mm/min"),
    ] {
        let r = row(&g, key);
        assert_eq!(
            (r.value.as_str(), r.origin),
            (value, Origin::Assumed),
            "{key}"
        );
    }
    assert_eq!(
        row(&g, "max_rate_x").constant.as_deref(),
        Some("MAX_RATE_XY")
    );
    assert_eq!(travel(&g, 2), (Mm(-72.0), Mm(0.0)));
    assert_eq!(row(&g, "travel_z").origin, Origin::Vendor);
    for key in ["transport", "baud"] {
        assert_eq!(row(&g, key).origin, Origin::Unstated, "{key}");
    }

    let o = mapped("ortur-laser-master-3");
    let controller = row(&o, "controller");
    assert_eq!(controller.origin, Origin::Own);
    assert_eq!(
        controller.title.as_deref(),
        Some("Own measurements (Curvyo maintainer's Ortur Laser Master 3)")
    );
    assert_eq!(controller.url, None);
    let x = row(&o, "max_rate_x");
    assert_eq!(
        (x.value.as_str(), x.origin),
        ("20000 mm/min", Origin::Vendor)
    );
    let z = row(&o, "travel_z");
    assert_eq!((z.value.as_str(), z.origin), ("-50..0 mm", Origin::Assumed));
    assert_eq!(z.constant.as_deref(), Some("LASER_Z_TRAVEL"));
    let s_max = row(&o, "s_max");
    assert_eq!(
        (s_max.value.as_str(), s_max.origin),
        ("1000", Origin::Vendor)
    );
    let catalog = catalog();
    let message = catalog.message().unwrap();
    let machsim_core::stream::ServerMessage::Catalog { entries, .. } = message else {
        panic!("not a Catalog");
    };
    let ortur = entries
        .iter()
        .find(|e| e.id == "db:ortur-laser-master-3--lu2-10a--none")
        .unwrap();
    // Spec qrdr part B: a laser runs.
    assert!(ortur.runnable);
    assert_eq!(ortur.why_not, None);

    let x = mapped("xtool-d1-pro");
    let baud = row(&x, "baud");
    assert_eq!(
        (baud.value.as_str(), baud.origin),
        ("230400 baud", Origin::Vendor)
    );
    // Spec qrdr criterion 17: what the entry leaves out the simulation needs, so it is assumed.
    let power = row(&x, "optical_power_w");
    assert_eq!(
        (power.value.as_str(), power.origin),
        ("10 W", Origin::Assumed)
    );
    assert_eq!(power.constant.as_deref(), Some("LASER_POWER_W"));
    assert_eq!(row(&x, "wavelength_nm").origin, Origin::Unstated);
}

/// `(fixture, line of the offending key, a word the message names)`; lines counted by hand in the files.
const BAD: [(&str, usize, &str); 26] = [
    ("syntax-error", 14, "unclosed inline table"),
    ("schema-2", 1, "schema 1"),
    ("no-schema", 1, "schema"),
    ("unknown-key", 5, "colour"),
    ("unknown-machine-key", 15, "colour"),
    ("bare-value", 10, "kind"),
    ("fourth-key", 12, "extra"),
    ("no-source", 10, "src"),
    ("blank-at", 12, "at"),
    ("id-differs", 2, "id"),
    ("Upper-Case", 2, "id"),
    ("empty-name", 3, "name"),
    ("no-sources", 1, "sources"),
    ("duplicate-source", 12, "sources.id"),
    ("source-no-https", 7, "url"),
    ("kind-lathe", 12, "machine.kind"),
    ("work-area-three", 14, "machine.work_area"),
    ("work-area-zero", 14, "machine.work_area"),
    ("laser-table-on-cnc", 13, "laser"),
    ("cnc-on-laser", 16, "cnc"),
    ("tool-change-on-laser", 16, "tool_change"),
    ("no-work-area", 11, "machine.work_area"),
    ("settings-key-abc", 17, "$abc"),
    ("settings-negative", 17, "$110"),
    ("baud-zero", 17, "baud"),
    ("transport-bluetooth", 17, "transport"),
];

#[test]
fn c6_every_bad_fixture_gives_one_error_at_the_offending_line() {
    for (stem, line, word) in BAD {
        let text =
            std::fs::read_to_string(fixtures().join("bad").join(format!("{stem}.toml"))).unwrap();
        let error = Catalog::read_entry(stem, &text).expect_err(stem);
        assert_eq!(error.file, format!("{stem}.toml"), "{stem}");
        assert_eq!(error.line, line, "{stem}: {error}");
        assert!(error.message.contains(word), "{stem}: {error}");
        let shown = error.to_string();
        assert!(
            shown.starts_with(&format!("{stem}.toml:{line}:")),
            "{shown}"
        );
    }
}

#[test]
fn c6_schema_2_says_this_build_reads_schema_1() {
    let text = std::fs::read_to_string(fixtures().join("bad/schema-2.toml")).unwrap();
    let error = Catalog::read_entry("schema-2", &text).unwrap_err();
    assert!(
        error.message.contains("this build reads schema 1"),
        "{error}"
    );
}

#[test]
fn c6_the_database_check_script_refuses_every_bad_fixture_too() {
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("data/machine-database/scripts/check.py");
    for (stem, _, _) in BAD {
        let file = fixtures().join("bad").join(format!("{stem}.toml"));
        // `-B`: check.py imports machines.py, and no bytecode cache may land in the snapshot folder.
        let out = Command::new("python3")
            .args(["-I", "-B"])
            .arg(&script)
            .arg(&file)
            .output()
            .unwrap();
        assert!(!out.status.success(), "check.py accepts {stem}");
    }
}

#[test]
fn c7_the_full_fixtures_parse_and_their_tool_change_is_a_vendor_fact() {
    let cnc = std::fs::read_to_string(fixtures().join("full-cnc.toml")).unwrap();
    let entry = Catalog::read_entry("full-cnc", &cnc).unwrap();
    let m = Mapped::of(&entry).unwrap();
    let scenario = row(&m, "tool_change_scenario");
    assert_eq!(
        (scenario.value.as_str(), scenario.origin),
        ("sensor", Origin::Vendor)
    );
    let sensor = row(&m, "tool_change_sensor");
    assert_eq!(
        (sensor.value.as_str(), sensor.origin),
        ("[-5, -170.5, -60] mm", Origin::Vendor)
    );
    assert_eq!(m.config.changer, machsim_core::changer::Changer::default());
    assert_eq!(row(&m, "limit_switches").origin, Origin::Own);
    assert_eq!(row(&m, "spindle_rpm").value, "8000..24000.5 rpm");
    assert_eq!(travel(&m, 0), (Mm(0.0), Mm(600.5)));
    let laser = std::fs::read_to_string(fixtures().join("full-laser.toml")).unwrap();
    let l = Mapped::of(&Catalog::read_entry("full-laser", &laser).unwrap()).unwrap();
    assert_eq!(row(&l, "optical_power_w").value, "10 W");
    assert_eq!(row(&l, "wavelength_nm").value, "455 nm");
    assert_eq!(row(&l, "air_assist").value, "yes");
    assert_eq!(row(&l, "transport").value, "wifi");
}

#[test]
fn c8_the_setup_lines_of_an_altmill_and_a_foxalien() {
    let altmill = mapped("sienci-altmill-4x8").setup_lines();
    // Spec anjs part A1 adds the homing lines after the twelve: `$22=9`, `$23=3`, `$27=1.000` (home switches).
    assert_eq!(&altmill[12..], machsim_core::catalog::HOME_LINES);
    assert_eq!(
        altmill[..12],
        [
            "$100=250.000",
            "$101=250.000",
            "$102=250.000",
            "$110=25000.000",
            "$111=25000.000",
            "$112=1000.000",
            "$120=500.000",
            "$121=500.000",
            "$122=200.000",
            "$130=1265.000",
            "$131=2460.000",
            "$132=210.000",
        ]
    );
    let fox = mapped("foxalien-masuter-pro").setup_lines();
    assert_eq!(
        fox.len(),
        15,
        "the twelve and the homing lines (spec anjs part A1)"
    );
    for (line, wanted) in fox[3..6]
        .iter()
        .zip(["$110=2000.000", "$111=2000.000", "$112=500.000"])
    {
        assert_eq!(line, wanted);
    }
    for (line, wanted) in fox[9..12]
        .iter()
        .zip(["$130=380.000", "$131=380.000", "$132=50.000"])
    {
        assert_eq!(line, wanted);
    }
    for entry in catalog()
        .entries()
        .iter()
        .filter(|e| !e.is_placeholder() && e.work_area.is_some())
    {
        let lines = Mapped::of(entry).unwrap().setup_lines();
        // After the twelve: the three homing lines of a machine with home switches or `$22=0` for one without (spec
        // anjs part A1, Frage 8jfp), then a laser entry's `$32=1`, `$30`, `$31=0` (spec qrdr).
        let laser = entry.kind.value == machsim_core::stream::Kind::Laser;
        // A laser with home switches adds its one X and Y cycle: `$44=3`, `$45=0`, `$46=0` (spec anjs part A2).
        let machine = Mapped::of(entry).unwrap().config.machine;
        let homing = if machine.switches().is_empty() {
            1
        } else if laser {
            6
        } else {
            3
        };
        assert_eq!(
            lines.len(),
            12 + homing + if laser { 3 } else { 0 },
            "{}",
            entry.id
        );
        assert!(lines[0].starts_with("$100=") && lines[11].starts_with("$132="));
        if laser {
            assert_eq!(lines[12 + homing], "$32=1");
            assert_eq!(lines[14 + homing], "$31=0");
        }
    }
}

#[test]
fn c8_own_settings_replace_derived_lines_and_the_rest_follow_in_number_order() {
    let text = std::fs::read_to_string(fixtures().join("full-cnc.toml")).unwrap();
    let m = Mapped::of(&Catalog::read_entry("full-cnc", &text).unwrap()).unwrap();
    let lines = m.setup_lines();
    // The twelve, the homing lines of its switches (spec anjs part A1), then its own `$22`, which wins.
    assert_eq!(lines.len(), 16);
    assert_eq!(&lines[12..15], machsim_core::catalog::HOME_LINES);
    assert_eq!(lines[3], "$110=7500.000");
    assert_eq!(lines[4], "$111=9000.000", "max_speed for Y");
    assert_eq!(lines[6], "$120=800.000");
    assert_eq!(lines[7], "$121=500.000");
    assert_eq!(lines[15], "$22=1.000");
}

#[test]
fn c9_reading_twice_gives_equal_results_and_the_core_stays_pure() {
    assert_eq!(Catalog::load().unwrap(), Catalog::load().unwrap());
    let manifest =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let dependencies = manifest.split("[dev-dependencies]").next().unwrap();
    assert!(!dependencies.contains("include_dir"), "{dependencies}");
    let lib =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    assert!(lib.contains("#![forbid(unsafe_code)]"));
}

#[test]
fn c19_the_listing_has_one_line_per_machine_and_the_snapshot_line() {
    // The 65 lines of the pinned snapshot are spec mr92 criterion 10 (catalog_mr92.rs).
    let lines = catalog().listing();
    assert!(lines.contains(&"db:sienci-altmill-4x8 cnc grblhal 1265 x 2460 mm".to_owned()));
    assert!(lines.contains(&"db:xtool-d1-pro laser grbl (on grblhal) 430 x 400 mm".to_owned()));
    let last = lines.last().unwrap();
    assert!(last.starts_with("snapshot 71ac7d9 2026-12-17: "), "{last}");
}

#[test]
fn b_resolve_runs_a_laser_and_refuses_an_unknown_id_with_the_text_of_the_spec() {
    let catalog = catalog();
    let laser = catalog.resolve("xtool-d1-pro").unwrap();
    assert!(laser.config.machine.laser().is_some());
    assert_eq!(
        catalog.resolve("nothing-here").unwrap_err().to_string(),
        "db:nothing-here is not in the machine database snapshot (71ac7d9, 2026-12-17); machsim-ctl machines lists the 64 machines"
    );
    assert!(catalog.resolve("sienci-altmill-4x8").is_ok());
    assert_eq!(machsim_core::catalog::db_id("db:abc"), Some("abc"));
    assert_eq!(machsim_core::catalog::db_id("hobby-router"), None);
}
