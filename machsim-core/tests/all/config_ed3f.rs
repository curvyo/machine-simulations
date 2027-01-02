//! Spec ed3f criteria 1 to 7: the shipped files, the values they give, one error fixture per case with its line written
//! by hand, slot warnings, and reading the same text twice.

use std::path::{Path, PathBuf};

use machsim_core::changer::{Changer, ChangerKind};
use machsim_core::config::{
    ConfigError, parse_machine, parse_material, parse_tools, slot_warnings,
};
use machsim_core::stock::ToolKind;
use machsim_core::stream::WarningCode;
use machsim_core::{Axis, Degrees, Mm, Ns, ToolNumber};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture(name: &str) -> (String, String) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/config")
        .join(name);
    (name.to_owned(), std::fs::read_to_string(path).unwrap())
}

fn shipped(folder: &str, stem: &str) -> (String, String) {
    let name = format!("config/{folder}/{stem}.toml");
    (
        name.clone(),
        std::fs::read_to_string(root().join(&name)).unwrap(),
    )
}

fn stems(folder: &str) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(root().join("config").join(folder))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "toml"))
        .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

#[test]
fn c1_every_shipped_file_parses_and_validates() {
    assert_eq!(
        stems("machines"),
        [
            "atc-router",
            "diode-laser-10w",
            "diode-laser-curve",
            "hobby-router",
            "limits-router",
            "limits-setter-router",
            "probe-router",
            "volksfraese-vf1"
        ]
    );
    assert_eq!(stems("tools"), ["atc-tools", "hobby-tools", "probe-tools"]);
    assert_eq!(
        stems("materials"),
        [
            "acrylic",
            "acrylic-3mm",
            "anodised-aluminium",
            "cardboard-2mm",
            "pine",
            "pine-probe",
            "plywood-3mm"
        ]
    );
    for stem in stems("machines") {
        let (name, text) = shipped("machines", &stem);
        parse_machine(&name, &text).unwrap();
    }
    for stem in stems("tools") {
        let (name, text) = shipped("tools", &stem);
        parse_tools(&name, &text).unwrap();
    }
    for stem in stems("materials") {
        let (name, text) = shipped("materials", &stem);
        parse_material(&name, &text).unwrap();
    }
}

/// The keys `docs/config-formats.md` documents: the first column of its key tables, `` `key` `` at a row start.
fn documented_keys() -> Vec<String> {
    let doc = std::fs::read_to_string(root().join("docs/config-formats.md")).unwrap();
    doc.lines()
        .filter_map(|line| line.strip_prefix("| `"))
        .filter_map(|rest| rest.split_once('`'))
        .map(|(key, _)| key.to_owned())
        .collect()
}

#[test]
fn c1_every_documented_key_occurs_in_a_shipped_file_or_a_fixture() {
    let keys = documented_keys();
    assert!(keys.len() >= 25, "{keys:?}");
    let mut texts = String::new();
    for folder in ["machines", "tools", "materials", "jobs"] {
        for stem in stems(folder) {
            texts.push_str(&shipped(folder, &stem).1);
        }
    }
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/config");
    for entry in std::fs::read_dir(fixtures).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            texts.push_str(&std::fs::read_to_string(path).unwrap());
        }
    }
    let lines: Vec<&str> = texts.lines().map(str::trim).collect();
    for key in keys {
        // A key `a.b` is a table header `[a.b]` or `[[a.b]]`; a plain key starts a `key = value` line.
        let found = lines.iter().any(|line| {
            line.starts_with(&format!("{key} ="))
                || *line == format!("[{key}]")
                || *line == format!("[[{key}]]")
                || line.starts_with(&format!("[{key}."))
        });
        assert!(found, "documented key `{key}` occurs nowhere");
    }
}

#[test]
fn c2_the_hobby_router_and_the_atc_router() {
    let (name, text) = shipped("machines", "hobby-router");
    let hobby = parse_machine(&name, &text).unwrap();
    let expect = [(0.0, 300.0), (0.0, 180.0), (-60.0, 0.0)];
    for (index, (min, max)) in expect.into_iter().enumerate() {
        let axis = hobby.machine.axis(Axis(index as u8)).unwrap();
        assert_eq!((axis.travel_min, axis.travel_max), (Mm(min), Mm(max)));
        assert_eq!(axis.steps_per_mm.0, 250.0);
    }
    assert_eq!(hobby.changer.kind(), ChangerKind::Manual);
    assert_eq!(hobby.changer.change_time(), Ns(0));

    let (name, text) = shipped("machines", "atc-router");
    let atc = parse_machine(&name, &text).unwrap();
    assert_eq!(atc.changer.kind(), ChangerKind::Magazine);
    // Spec zr2q part B: the macro's own moves are the time a change takes, so `change_time_s` is 0 (it was 8).
    assert_eq!(atc.changer.change_time(), Ns(0));
    let slots: Vec<(u32, u32)> = atc
        .changer
        .slots()
        .iter()
        .map(|slot| (slot.slot, slot.tool.0))
        .collect();
    assert_eq!(slots, [(1, 1), (2, 2), (3, 3), (4, 4), (5, 5), (6, 6)]);
    let travel_x = atc.machine.axis(Axis(0)).unwrap();
    assert_eq!(travel_x.travel_max, Mm(600.0));
}

#[test]
fn c3_the_hobby_tools_and_pine() {
    let (name, text) = shipped("tools", "hobby-tools");
    let library = parse_tools(&name, &text).unwrap();
    let tool = |n| library.tools.get(Some(ToolNumber(n)));
    assert_eq!(
        (tool(1).kind(), tool(1).diameter()),
        (ToolKind::Flat, Mm(6.0))
    );
    assert_eq!(
        (tool(2).kind(), tool(2).diameter()),
        (ToolKind::Flat, Mm(3.0))
    );
    assert_eq!(
        (tool(3).kind(), tool(3).diameter()),
        (ToolKind::Ball, Mm(3.0))
    );
    assert_eq!(
        (tool(4).kind(), tool(4).diameter(), tool(4).angle()),
        (ToolKind::V, Mm(10.0), Some(Degrees(60.0)))
    );

    let (name, text) = shipped("materials", "pine");
    let pine = parse_material(&name, &text).unwrap();
    let b = pine.bounds;
    assert_eq!(
        (b.x0, b.y0, b.x1, b.y1),
        (Mm(0.0), Mm(0.0), Mm(100.0), Mm(60.0))
    );
    assert_eq!(
        (b.top_z, b.bottom_z, pine.cell),
        (Mm(0.0), Mm(-20.0), Mm(0.15))
    );
    let colour = pine.color.strip_prefix('#').unwrap();
    assert_eq!(colour.len(), 6);
    assert!(u32::from_str_radix(colour, 16).is_ok(), "{}", pine.color);
}

/// Which parser reads a fixture, by its name.
fn load(name: &str) -> Result<(), ConfigError> {
    let (name, text) = fixture(name);
    if name.starts_with("machine") {
        parse_machine(&name, &text).map(drop)
    } else if name.starts_with("tools") {
        parse_tools(&name, &text).map(drop)
    } else {
        parse_material(&name, &text).map(drop)
    }
}

#[test]
fn c4_each_error_fixture_gives_one_line_with_the_hand_written_position() {
    // (fixture, line, column, words the message must hold): the line of the offending key, of the second occurrence
    // for a duplicate, of the table header for a missing key. Written by hand from the fixture files.
    let cases: [(&str, usize, usize, &[&str]); 14] = [
        ("machine-syntax-error.toml", 7, 14, &[]),
        (
            "machine-unknown-key.toml",
            6,
            1,
            &["`travel_minimum`", "unknown"],
        ),
        ("machine-wrong-type.toml", 10, 16, &["`steps_per_mm`"]),
        (
            "machine-missing-key.toml",
            9,
            1,
            &["`travel_max`", "missing"],
        ),
        (
            "machine-change-time-601.toml",
            21,
            17,
            &["`change_time_s`", "601", "0 to 600"],
        ),
        (
            "machine-steps-per-mm-0.toml",
            15,
            16,
            &["`steps_per_mm`", "above 0"],
        ),
        (
            "machine-travel-min-not-below-max.toml",
            12,
            14,
            &["`travel_max`", "`travel_min`"],
        ),
        ("machine-duplicate-slot.toml", 32, 8, &["`slot` 1", "twice"]),
        (
            "machine-format-version-2.toml",
            1,
            18,
            &["`format_version` 2", "reads 1"],
        ),
        ("tools-angle-5.toml", 15, 9, &["`angle`", "10 to 170"]),
        (
            "tools-number-100.toml",
            11,
            10,
            &["`number`", "100", "1 to 99"],
        ),
        (
            "tools-duplicate-number.toml",
            11,
            10,
            &["`number` 1", "twice"],
        ),
        (
            "tools-v-without-angle.toml",
            10,
            1,
            &["`angle`", "10 to 170"],
        ),
        ("material-cell-6.toml", 11, 8, &["`cell`", "0.05 to 5"]),
    ];
    for (name, line, column, words) in cases {
        let error = load(name).expect_err(name);
        let text = error.to_string();
        println!("{text}");
        assert!(!text.contains('\n'), "{name}: more than one line: {text}");
        assert_eq!(
            (error.file.as_str(), error.line, error.column),
            (name, line, column),
            "{text}"
        );
        assert!(
            text.starts_with(&format!("{name}:{line}:{column}: ")),
            "{text}"
        );
        for word in words {
            assert!(text.contains(word), "{name}: `{word}` missing in: {text}");
        }
    }
}

#[test]
fn c4_the_valid_fixtures_load() {
    for name in [
        "machine-valid.toml",
        "tools-valid.toml",
        "material-valid.toml",
    ] {
        load(name).unwrap();
    }
}

#[test]
fn c5_a_slot_tool_missing_from_the_library_is_one_warning() {
    let (name, text) = fixture("machine-slot-unknown-tool.toml");
    let machine = parse_machine(&name, &text).unwrap();
    let (tools_name, tools_text) = fixture("tools-valid.toml");
    let library = parse_tools(&tools_name, &tools_text).unwrap();
    let warnings = slot_warnings(&name, &machine.changer, &library.tools);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].code, WarningCode::UnknownSlotTool);
    let text = &warnings[0].text;
    assert!(text.contains("machine-slot-unknown-tool.toml"), "{text}");
    assert!(text.contains("slot 2") && text.contains("tool 7"), "{text}");
}

#[test]
fn c7_the_same_text_twice_gives_equal_values() {
    for (folder, stem) in [("machines", "atc-router"), ("machines", "hobby-router")] {
        let (name, text) = shipped(folder, stem);
        assert_eq!(parse_machine(&name, &text), parse_machine(&name, &text));
    }
    let (name, text) = shipped("tools", "atc-tools");
    assert_eq!(parse_tools(&name, &text), parse_tools(&name, &text));
    let (name, text) = shipped("materials", "acrylic");
    assert_eq!(parse_material(&name, &text), parse_material(&name, &text));
}

#[test]
fn a_manual_changer_without_a_table_waits_nothing() {
    let (name, text) = fixture("machine-valid.toml");
    let machine = parse_machine(&name, &text).unwrap();
    assert_eq!(machine.changer, Changer::Manual { change_time: Ns(0) });
}
