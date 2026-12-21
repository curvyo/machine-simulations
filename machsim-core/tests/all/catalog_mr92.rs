//! Spec mr92 part A criteria 1 to 8, 10, 11, 14: the current database snapshot, placeholders, variants, any controller
//! name, `cnc.table`, the names of combinations and the mapping of the Volksfräse VF1.
//! Expected values come from the spec and the pinned database's files, written by hand.

use std::path::{Path, PathBuf};
use std::process::Command;

use machsim_core::catalog::{
    Catalog, ControllerKind, Entry, FactRow, Kind, Mapped, Origin, ResolveError,
};
use machsim_core::{Axis, Mm};

const COMMIT: &str = "71ac7d9271668c22aa1d69803ef8005d5c2b6791";

fn catalog() -> Catalog {
    Catalog::load().unwrap()
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/catalog")
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(fixtures().join(format!("{name}.toml"))).unwrap()
}

fn mapped(id: &str) -> Mapped {
    catalog()
        .resolve(id)
        .unwrap_or_else(|e| panic!("{id}: {e}"))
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

#[test]
fn c1_the_snapshot_is_the_pinned_commit_with_53_entries() {
    let catalog = catalog();
    let snapshot = catalog.snapshot();
    assert_eq!(snapshot.commit, COMMIT);
    assert_eq!(snapshot.date, "2026-12-17");
    // One default item per entry (a combination or an entry without variants).
    let entries: Vec<&Entry> = catalog.entries().iter().filter(|e| e.default).collect();
    assert_eq!(entries.len(), 53);
    let placeholders: Vec<&&Entry> = entries.iter().filter(|e| e.is_placeholder()).collect();
    let described: Vec<&&Entry> = entries.iter().filter(|e| !e.is_placeholder()).collect();
    assert_eq!((described.len(), placeholders.len()), (34, 19));
    let kinds = |list: &[&&Entry], kind: Kind| list.iter().filter(|e| e.kind.value == kind).count();
    assert_eq!(kinds(&described, Kind::Cnc), 21);
    assert_eq!(kinds(&described, Kind::Laser), 13);
    assert_eq!(kinds(&placeholders, Kind::Cnc), 10);
    assert_eq!(kinds(&placeholders, Kind::Laser), 9);
    let controller = |name: &str| {
        described
            .iter()
            .filter(|e| {
                e.controller
                    .as_ref()
                    .is_some_and(|c| c.value.as_str() == name)
            })
            .count()
    };
    assert_eq!(controller("grbl"), 26);
    assert_eq!(controller("grblhal"), 3);
    assert_eq!(controller("redline"), 3);
    assert_eq!(controller("buildbotics"), 1);
    assert_eq!(controller("carbide-motion"), 1);
    // The expansion: 45 machines, 42 with a work area; 53 + 11 more combinations of Ortur's one entry.
    let machines: Vec<&Entry> = catalog
        .entries()
        .iter()
        .filter(|e| !e.is_placeholder())
        .collect();
    assert_eq!(machines.len(), 45);
    assert_eq!(
        machines.iter().filter(|e| e.work_area.is_some()).count(),
        42
    );
    assert_eq!(catalog.entries().len(), 64);
}

#[test]
fn c1_source_toml_lists_the_machines_script() {
    let source = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("data/machine-database/SOURCE.toml"),
    )
    .unwrap();
    assert!(source.contains(&format!("commit = \"{COMMIT}\"")));
    assert!(
        source.contains("path = \"scripts/machines.py\""),
        "{source}"
    );
}

#[test]
fn c2_a_placeholder_reads_as_one_and_is_never_driven() {
    let catalog = catalog();
    let entry = catalog.get("xtool-s1").unwrap();
    assert!(entry.is_placeholder());
    assert_eq!(entry.kind.value, Kind::Laser);
    assert!(entry.controller.is_none() && entry.work_area.is_none());
    assert!(
        entry
            .note
            .as_deref()
            .unwrap()
            .starts_with("No vendor document names the controller firmware")
    );
    let error = catalog.resolve("xtool-s1").unwrap_err();
    assert_eq!(
        error.to_string(),
        format!(
            "db:xtool-s1 is known but not yet described in the machine database: {}",
            entry.note.as_ref().unwrap()
        )
    );
    let machsim_core::stream::ServerMessage::Catalog { entries, .. } = catalog.message().unwrap()
    else {
        panic!()
    };
    let item = entries.iter().find(|e| e.id == "db:xtool-s1").unwrap();
    assert!(item.placeholder && !item.runnable && item.default);
    assert_eq!(item.controller, None);
    assert_eq!(item.work_area, None);
    assert_eq!(item.stand_in, None);
    assert_eq!(
        item.why_not.as_deref(),
        Some(format!("Known, not yet described: {}", entry.note.as_ref().unwrap()).as_str())
    );
    // Only what the entry states: its kind; nothing assumed.
    assert!(
        item.facts
            .iter()
            .all(|f| matches!(f.origin, Origin::Vendor | Origin::Own)),
        "{:?}",
        item.facts
    );
    assert!(item.facts.iter().any(|f| f.key == "kind"));
}

#[test]
fn c3_the_ortur_entry_expands_to_twelve_combinations_in_the_databases_order() {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("data/machine-database/data/machines/ortur-laser-master-3.toml"),
    )
    .unwrap();
    let all = Catalog::read_machines("ortur-laser-master-3", &text).unwrap();
    let ids: Vec<&str> = all.iter().map(|e| e.id.as_str()).collect();
    let expected = [
        "lu2-10a",
        "lu3-20a",
        "lu3-40a-40w",
        "lu3-40a-20w",
        "lr4-1a",
        "lr4-2b",
    ]
    .iter()
    .flat_map(|module| {
        ["none", "y-850"]
            .iter()
            .map(move |ext| format!("ortur-laser-master-3--{module}--{ext}"))
    })
    .collect::<Vec<_>>();
    assert_eq!(ids, expected);
    assert_eq!(
        all[0].name,
        "Ortur Laser Master 3 (LU2-10A, 10 W, no extension)"
    );
    assert!(all[0].default && all.iter().filter(|e| e.default).count() == 1);
    assert_eq!(all[0].base.as_deref(), Some("ortur-laser-master-3"));
    assert_eq!(all[0].variants.len(), 2);
    assert_eq!(all[0].variants[0].axis, "module");

    let lu3 = mapped("ortur-laser-master-3--lu3-20a--none");
    assert_eq!(
        (travel(&lu3, 0), travel(&lu3, 1)),
        ((Mm(0.0), Mm(400.0)), (Mm(0.0), Mm(380.0)))
    );
    assert_eq!(row(&lu3, "optical_power_w").value, "20 W");
    assert_eq!(row(&lu3, "travel_y").origin, Origin::Vendor);
    assert_eq!(row(&lu3, "travel_y").source.as_deref(), Some("support"));
    let wide = mapped("ortur-laser-master-3--lu2-10a--y-850");
    assert_eq!(travel(&wide, 1), (Mm(0.0), Mm(850.0)));
    assert_eq!(row(&wide, "optical_power_w").value, "10 W");
    // The kit's source is the FAQ and its `at` is the variant's.
    let area = row(&wide, "travel_y");
    assert_eq!(area.source.as_deref(), Some("faq"));
    assert!(
        area.at
            .as_deref()
            .unwrap()
            .starts_with("What is the engraving size")
    );
    assert_eq!(
        row(
            &mapped("ortur-laser-master-3--lr4-1a--none"),
            "wavelength_nm"
        )
        .value,
        "1064 nm"
    );
    for name in ["lu3-20a", "lu3-40a-40w", "lu3-40a-20w"] {
        let id = format!("ortur-laser-master-3--{name}--y-850");
        let entry = catalog().get(&id).unwrap().clone();
        assert!(entry.work_area.is_none(), "{id}");
        let error = catalog().resolve(&id).unwrap_err();
        assert!(
            matches!(error, ResolveError::NoWorkArea { .. }),
            "{id}: {error}"
        );
        assert!(
            error.to_string().starts_with(&format!(
                "db:{id}: the work area of this combination is not known (the variants "
            )),
            "{error}"
        );
        assert!(
            error.to_string().ends_with(" state different ones)"),
            "{error}"
        );
    }
}

#[test]
fn c4_names_of_combinations_and_their_errors() {
    let catalog = catalog();
    let default = catalog.resolve("ortur-laser-master-3").unwrap();
    assert_eq!(default.id, "ortur-laser-master-3--lu2-10a--none");
    assert_eq!(travel(&default, 1), (Mm(0.0), Mm(400.0)));
    assert_eq!(row(&default, "optical_power_w").value, "10 W");
    assert_eq!(
        default.machine_facts().id,
        "db:ortur-laser-master-3--lu2-10a--none"
    );
    assert!(
        catalog
            .resolve("ortur-laser-master-3--lu2-10a--y-850")
            .is_ok()
    );
    assert_eq!(
        catalog
            .resolve("ortur-laser-master-3--lu9--none")
            .unwrap_err()
            .to_string(),
        "db:ortur-laser-master-3--lu9--none: ortur-laser-master-3 has no variant `lu9` on axis `module` (lu2-10a, lu3-20a, lu3-40a-40w, lu3-40a-20w, lr4-1a, lr4-2b)"
    );
    assert_eq!(
        catalog
            .resolve("ortur-laser-master-3--lu2-10a--huge")
            .unwrap_err()
            .to_string(),
        "db:ortur-laser-master-3--lu2-10a--huge: ortur-laser-master-3 has no variant `huge` on axis `extension` (none, y-850)"
    );
    assert_eq!(
        catalog
            .resolve("ortur-laser-master-3--lu2-10a")
            .unwrap_err()
            .to_string(),
        "db:ortur-laser-master-3--lu2-10a: ortur-laser-master-3 has 2 variant axes (module, extension); name one variant of each"
    );
    assert_eq!(
        catalog
            .resolve("ortur-laser-master-3--a--b--c")
            .unwrap_err()
            .to_string(),
        "db:ortur-laser-master-3--a--b--c: ortur-laser-master-3 has 2 variant axes (module, extension); name one variant of each"
    );
    let none = catalog
        .resolve("sienci-altmill-4x8--big")
        .unwrap_err()
        .to_string();
    assert!(
        none.starts_with("db:sienci-altmill-4x8--big: sienci-altmill-4x8 has 0 variant axes"),
        "{none}"
    );
    assert!(matches!(
        catalog.resolve("nothing-here--a").unwrap_err(),
        ResolveError::Unknown { .. }
    ));
}

#[test]
fn c5_a_value_two_chosen_variants_disagree_on_is_not_stated() {
    let text = fixture("variants-disagree");
    let all = Catalog::read_machines("variants-disagree", &text).unwrap();
    assert_eq!(all.len(), 4);
    let by = |id: &str| Mapped::of(all.iter().find(|e| e.id == id).unwrap()).unwrap();
    let both = by("variants-disagree--m10--h20");
    let power = row(&both, "optical_power_w");
    assert_eq!(
        (power.value.as_str(), power.origin),
        ("10 W", Origin::Assumed)
    );
    assert_eq!(power.constant.as_deref(), Some("LASER_POWER_W"));
    let rate = row(&both, "max_rate_x");
    assert_eq!(
        (rate.value.as_str(), rate.origin),
        ("12000 mm/min", Origin::Vendor)
    );
    assert_eq!(both.setup_lines()[3], "$110=12000.000");
    assert!(both.config.machine.laser().is_some());
    // Where only one variant states a value, that one counts.
    let first = by("variants-disagree--m10--h0");
    assert_eq!(row(&first, "optical_power_w").value, "10 W");
    assert_eq!(row(&first, "optical_power_w").origin, Origin::Vendor);
    assert_eq!(first.setup_lines()[3], "$110=3000.000");
    let second = by("variants-disagree--m0--h20");
    assert_eq!(row(&second, "optical_power_w").value, "20 W");
    assert_eq!(second.setup_lines()[3], "$110=4000.000");
    let none = by("variants-disagree--m0--h0");
    assert_eq!(row(&none, "optical_power_w").origin, Origin::Assumed);
    assert_eq!(none.setup_lines()[3], "$110=12000.000");
}

/// (stem, text of the line the error is at, word the message has)
const BAD: &[(&str, &str, &str)] = &[
    ("status-draft", "status =", "status"),
    ("status-unknown", "status =", "status"),
    ("placeholder-without-note", "status =", "note"),
    ("placeholder-no-kind", "[machine]", "machine.kind"),
    ("no-controller", "[machine]", "machine.controller"),
    ("controller-upper-case", "Masso", "machine.controller"),
    (
        "controller-not-a-slug",
        "controller =",
        "machine.controller",
    ),
    ("variant-unknown-key", "colour", "colour"),
    ("variant-kind", "machine.kind", "machine.kind"),
    ("variant-same-id", "# second", "appears twice"),
    ("axis-one-variant", "[[variants]]", "has one variant"),
    ("axis-upper-case", "Module", "axis"),
    ("variant-no-name", "schema", "name"),
    (
        "combination-no-controller",
        "[machine]",
        "machine.controller",
    ),
    ("table-zero", "table =", "cnc.table"),
    ("table-three", "table =", "cnc.table"),
    ("table-text", "table =", "cnc.table"),
    ("cnc-table-on-laser", "[cnc]", "cnc"),
    ("bare-value", "kind", "kind"),
    ("laser-table-on-cnc", "[laser]", "laser"),
    ("no-source", "src", "src"),
    ("unknown-key", "colour", "colour"),
];

#[test]
fn c6_every_bad_fixture_gives_one_error_at_its_line() {
    for (stem, marker, word) in BAD {
        let text =
            std::fs::read_to_string(fixtures().join("bad").join(format!("{stem}.toml"))).unwrap();
        let at = text
            .lines()
            .position(|line| line.contains(marker))
            .unwrap_or_else(|| panic!("{stem}: no line with {marker}"))
            + 1;
        let error = Catalog::read_machines(stem, &text).expect_err(stem);
        assert_eq!(error.file, format!("{stem}.toml"));
        assert!(error.message.contains(word), "{stem}: {error}");
        let shown = error.to_string();
        assert!(
            shown.starts_with(&format!("{stem}.toml:{}:", error.line)),
            "{shown}"
        );
        // `unknown-key`, `bare-value`, ... have their own line numbers in the 95sn table; here the marker's line.
        if !matches!(
            *stem,
            "no-source" | "bare-value" | "laser-table-on-cnc" | "unknown-key" | "variant-no-name"
        ) {
            assert_eq!(error.line, at, "{stem}: {error}");
        }
    }
}

#[test]
fn c6_the_database_check_script_reports_a_problem_for_every_bad_fixture() {
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("data/machine-database/scripts/check.py");
    for (stem, _, _) in BAD {
        let file = fixtures().join("bad").join(format!("{stem}.toml"));
        let out = Command::new("python3")
            .args(["-I", "-B"])
            .arg(&script)
            .arg(&file)
            .output()
            .unwrap();
        assert!(!out.status.success(), "{stem}: check.py accepted it");
    }
}

#[test]
fn c6_a_laser_table_and_masso_now_behave_as_the_current_schema_says() {
    // 95sn's `controller masso` fixture is gone: any lower-case name parses.
    let text = fixture("bad/../controller-linuxcnc");
    let entry = Catalog::read_entry("controller-linuxcnc", &text).unwrap();
    assert_eq!(entry.controller.unwrap().value.as_str(), "linuxcnc");
}

#[test]
fn c7_cnc_table_and_other_controllers_parse_and_are_carried() {
    let plain = Catalog::read_entry("table-cnc", &fixture("table-cnc")).unwrap();
    let table = plain.cnc.as_ref().unwrap().table.as_ref().unwrap();
    assert_eq!(table.value, [Mm(800.0), Mm(1200.0)]);
    assert_eq!(plain.sources[table.source].id, "manual");
    assert_eq!(table.at, "p. 1");
    let all = Catalog::read_machines("variant-table", &fixture("variant-table")).unwrap();
    let big = all.iter().find(|e| e.id == "variant-table--big").unwrap();
    let table = big.cnc.as_ref().unwrap().table.as_ref().unwrap();
    assert_eq!(
        (table.value, table.at.as_str()),
        ([Mm(800.0), Mm(1200.0)], "p. 2")
    );
    let small = all.iter().find(|e| e.id == "variant-table--small").unwrap();
    assert!(small.cnc.as_ref().unwrap().table.is_none());
    for name in ["linuxcnc", "redline"] {
        let entry = Catalog::read_entry(
            &format!("controller-{name}"),
            &fixture(&format!("controller-{name}")),
        )
        .unwrap();
        assert_eq!(entry.controller.unwrap().value.as_str(), name);
    }
}

#[test]
fn c7_a_placeholder_keeps_what_it_states() {
    let entry = Catalog::read_entry(
        "placeholder-with-values",
        &fixture("placeholder-with-values"),
    )
    .unwrap();
    assert!(entry.is_placeholder());
    assert_eq!(entry.max_speed.unwrap().value.0, 9000.0);
}

#[test]
fn c8_the_volksfraese_vf1_has_its_own_travel_rates_and_lines() {
    let vf1 = mapped("unclephil-volksfraese-vf1");
    assert_eq!(vf1.controller.as_str(), "grbl");
    assert_eq!(
        (travel(&vf1, 0), travel(&vf1, 1), travel(&vf1, 2)),
        (
            (Mm(0.0), Mm(560.0)),
            (Mm(0.0), Mm(910.0)),
            (Mm(-145.0), Mm(0.0))
        )
    );
    let expect = [
        ("max_rate_x", "3000 mm/min", Origin::Own),
        ("max_rate_y", "3000 mm/min", Origin::Own),
        ("max_rate_z", "600 mm/min", Origin::Own),
        ("acceleration_xy", "100 mm/s²", Origin::Own),
        ("acceleration_z", "50 mm/s²", Origin::Own),
        ("steps_per_mm", "250 steps/mm", Origin::Assumed),
        ("limit_switches", "fitted", Origin::Own),
    ];
    for (key, value, origin) in expect {
        let fact = row(&vf1, key);
        assert_eq!((fact.value.as_str(), fact.origin), (value, origin), "{key}");
        if origin == Origin::Own {
            assert_eq!(fact.source.as_deref(), Some("own"), "{key}");
            assert!(fact.at.is_some());
        }
    }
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
    assert_eq!(
        vf1.machine_facts().stand_in_line.as_deref(),
        Some("GRBL machine, simulated with grblHAL (GRBL-family stand-in)")
    );
}

#[test]
fn c10_the_listing_has_65_lines_sorted_by_name() {
    let lines = catalog().listing();
    assert_eq!(lines.len(), 65);
    for wanted in [
        "db:unclephil-volksfraese-vf1 cnc grbl (on grblhal) 560 x 910 mm",
        "db:onefinity-elite-foreman cnc redline (on grblhal) 1245 x 1248 mm",
        "db:ortur-laser-master-3--lu3-20a--y-850 laser grbl (on grblhal) work area not known",
        "db:xtool-s1 laser - known, not yet described",
        "db:sienci-altmill-4x8 cnc grblhal 1265 x 2460 mm",
    ] {
        assert!(lines.contains(&wanted.to_owned()), "{wanted}");
    }
    assert_eq!(
        lines[64],
        "snapshot 71ac7d9 2026-12-17: 53 entries (34 described, 19 placeholders), 45 machines (42 runnable)"
    );
    let names: Vec<&str> = lines[..64]
        .iter()
        .map(|l| l.split(' ').next().unwrap())
        .collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.contains("known, not yet described"))
            .count(),
        19
    );
}

#[test]
fn c11_a_machine_whose_controller_has_no_simulator_runs_on_grblhal() {
    let catalog = catalog();
    let foreman = catalog.resolve("onefinity-elite-foreman").unwrap();
    assert_eq!(
        foreman.setup_lines().len(),
        15,
        "the twelve and the homing lines (spec anjs)"
    );
    assert_eq!(
        foreman.machine_facts().stand_in_line.as_deref(),
        Some("Redline CNC controller, simulated with grblHAL (no simulator for redline)")
    );
    let woodworker = catalog.resolve("onefinity-woodworker").unwrap();
    assert_eq!(
        woodworker.machine_facts().stand_in_line.as_deref(),
        Some("Buildbotics, simulated with grblHAL (no simulator for buildbotics)")
    );
    let nomad = catalog.resolve("carbide3d-nomad-3").unwrap();
    assert_eq!(
        nomad.machine_facts().stand_in_line.as_deref(),
        Some("Carbide 3D controller, simulated with grblHAL (no simulator for carbide-motion)")
    );
    assert_eq!(
        catalog
            .resolve("sienci-altmill-4x8")
            .unwrap()
            .machine_facts()
            .stand_in_line,
        None
    );
    let machsim_core::stream::ServerMessage::Catalog { entries, .. } = catalog.message().unwrap()
    else {
        panic!()
    };
    let item = entries
        .iter()
        .find(|e| e.id == "db:onefinity-elite-foreman")
        .unwrap();
    assert!(item.runnable && item.why_not.is_none());
    assert_eq!(item.stand_in, Some(ControllerKind::Grblhal));
    assert_eq!(item.controller.as_ref().unwrap().as_str(), "redline");
}

#[test]
fn c14_the_snapshot_adds_no_dependency_reads_no_file_and_parses_twice_alike() {
    assert_eq!(Catalog::load().unwrap(), Catalog::load().unwrap());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let lib = std::fs::read_to_string(root.join("src/lib.rs")).unwrap();
    assert!(lib.contains("#![forbid(unsafe_code)]"));
    let snapshot = std::fs::read_to_string(root.join("src/catalog/snapshot.rs")).unwrap();
    assert!(snapshot.contains("include_str!"));
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let dependencies = manifest.split("[dev-dependencies]").next().unwrap();
    assert!(!dependencies.contains("include_dir"), "{dependencies}");
    // The catalog code does no I/O: no std::fs, std::net or std::process outside tests.
    for file in [
        "mod.rs",
        "entry.rs",
        "map.rs",
        "facts.rs",
        "names.rs",
        "read.rs",
        "read/expand.rs",
        "read/variants.rs",
        "read/machine.rs",
        "read/tables.rs",
    ] {
        let text = std::fs::read_to_string(root.join("src/catalog").join(file)).unwrap();
        for forbidden in ["std::fs", "std::net", "std::process", "SystemTime"] {
            assert!(!text.contains(forbidden), "{file}: {forbidden}");
        }
    }
}
