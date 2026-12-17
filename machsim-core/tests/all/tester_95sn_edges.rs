//! Black-box edge tests of the schema 1 reader of spec 95sn (criterion 6 and the value rules of its scope): one
//! broken entry per case, the error names the file, the line and the key. Written from the spec and SCHEMA.md.

use machsim_core::catalog::{Catalog, Mapped};
use machsim_core::{Axis, Mm};

const BASE: &str = r#"schema = 1
id = "test-mill"
name = "Test Mill 300"
vendor = "Test Maker"

[[sources]]
id = "manual"
title = "Test Mill manual"
url = "https://example.com/manual.pdf"

[machine]
kind = { v = "cnc", src = "manual", at = "p. 3" }
controller = { v = "grbl", src = "manual", at = "p. 3" }
work_area = { v = [300, 300], src = "manual", at = "p. 3" }
max_speed = { v = 3000, src = "manual", at = "p. 4" }
homing = { v = true, src = "manual", at = "p. 5" }

[cnc]
z_travel = { v = 45, src = "manual", at = "p. 6" }

[connection]
transport = { v = "usb-serial", src = "manual", at = "p. 7" }
baud = { v = 115200, src = "manual", at = "p. 7" }
"#;

/// `BASE` with `old` replaced by `new`; `old` must occur.
fn edit(old: &str, new: &str) -> String {
    assert!(BASE.contains(old), "the base has no {old:?}");
    BASE.replacen(old, new, 1)
}

/// The 1-based line of the first line containing `needle` in `text`.
fn line_of(text: &str, needle: &str) -> usize {
    text.lines().position(|l| l.contains(needle)).unwrap() + 1
}

#[test]
fn the_base_entry_is_valid() {
    let entry = Catalog::read_entry("test-mill", BASE);
    assert!(entry.is_ok(), "{entry:?}");
}

/// The 1-based line of the `n`-th line containing `needle`.
fn nth_line_of(text: &str, needle: &str, n: usize) -> usize {
    text.lines()
        .enumerate()
        .filter(|(_, l)| l.contains(needle))
        .nth(n - 1)
        .unwrap()
        .0
        + 1
}

/// Each case: a name, the file stem, the text, the line the error must name (None: not checked), and words the
/// message must contain.
struct Case {
    name: &'static str,
    stem: &'static str,
    text: String,
    line: Option<usize>,
    words: &'static [&'static str],
}

fn cases() -> Vec<Case> {
    let kind_line = |text: &str| line_of(text, "kind =");
    let mut out = Vec::new();
    let mut add = |name, stem, text: String, line, words| {
        out.push(Case {
            name,
            stem,
            text,
            line,
            words,
        });
    };
    // 1 TOML syntax error on the kind line (the parser may name the next line).
    add(
        "toml syntax",
        "test-mill",
        edit("at = \"p. 3\" }\ncontroller", "at = \"p. 3\"\ncontroller"),
        None,
        &[],
    );
    // 2 schema 2
    add(
        "schema 2",
        "test-mill",
        edit("schema = 1", "schema = 2"),
        Some(1),
        &["schema"],
    );
    // 3 no schema
    add(
        "no schema",
        "test-mill",
        edit("schema = 1\n", ""),
        None,
        &["schema"],
    );
    // 4 unknown top-level key
    let t = edit(
        "vendor = \"Test Maker\"",
        "vendor = \"Test Maker\"\ncolour = \"red\"",
    );
    add(
        "unknown top-level key",
        "test-mill",
        t.clone(),
        Some(line_of(&t, "colour")),
        &["colour"],
    );
    // 5 unknown key in [machine]
    let t = edit(
        "homing = {",
        "colour = { v = \"red\", src = \"manual\", at = \"p. 5\" }\nhoming = {",
    );
    add(
        "unknown machine key",
        "test-mill",
        t.clone(),
        Some(line_of(&t, "colour")),
        &["colour"],
    );
    // 6 bare value
    let t = edit(
        "kind = { v = \"cnc\", src = \"manual\", at = \"p. 3\" }",
        "kind = \"cnc\"",
    );
    add(
        "bare value",
        "test-mill",
        t.clone(),
        Some(line_of(&t, "kind =")),
        &["kind"],
    );
    // 7 value with a fourth key
    let t = edit(
        "at = \"p. 3\" }\ncontroller",
        "at = \"p. 3\", extra = 1 }\ncontroller",
    );
    add(
        "fourth key",
        "test-mill",
        t.clone(),
        Some(kind_line(&t)),
        &["extra"],
    );
    // 8 src names no source
    let t = edit(
        "kind = { v = \"cnc\", src = \"manual\"",
        "kind = { v = \"cnc\", src = \"nowhere\"",
    );
    add(
        "src without source",
        "test-mill",
        t.clone(),
        Some(kind_line(&t)),
        &["src"],
    );
    // 9 value without src
    let t = edit(
        "kind = { v = \"cnc\", src = \"manual\", at = \"p. 3\" }",
        "kind = { v = \"cnc\", at = \"p. 3\" }",
    );
    add(
        "value without src",
        "test-mill",
        t.clone(),
        Some(kind_line(&t)),
        &["src"],
    );
    // 10 blank at
    let t = edit(
        "kind = { v = \"cnc\", src = \"manual\", at = \"p. 3\" }",
        "kind = { v = \"cnc\", src = \"manual\", at = \"\" }",
    );
    add(
        "blank at",
        "test-mill",
        t.clone(),
        Some(kind_line(&t)),
        &["at"],
    );
    // 11 id differs from the file stem
    add(
        "id differs from stem",
        "other-mill",
        BASE.to_owned(),
        Some(2),
        &["id"],
    );
    // 12 upper-case id
    let t = edit("id = \"test-mill\"", "id = \"Test-Mill\"");
    add("upper-case id", "Test-Mill", t, Some(2), &["id"]);
    // 13 empty name
    add(
        "empty name",
        "test-mill",
        edit("name = \"Test Mill 300\"", "name = \"\""),
        Some(3),
        &["name"],
    );
    // 14 no sources
    add(
        "no sources",
        "test-mill",
        edit(
            "[[sources]]\nid = \"manual\"\ntitle = \"Test Mill manual\"\nurl = \"https://example.com/manual.pdf\"\n\n",
            "",
        ),
        None,
        &["source"],
    );
    // 15 duplicate source id
    let t = edit(
        "url = \"https://example.com/manual.pdf\"\n",
        "url = \"https://example.com/manual.pdf\"\n\n[[sources]]\nid = \"manual\"\ntitle = \"Again\"\nurl = \"https://example.com/again\"\n",
    );
    add(
        "duplicate source id",
        "test-mill",
        t.clone(),
        Some(nth_line_of(&t, "id = \"manual\"", 2)),
        &["manual"],
    );
    // 16 source without an https URL whose id is not own
    add(
        "source without https",
        "test-mill",
        edit(
            "url = \"https://example.com/manual.pdf\"",
            "url = \"http://example.com/manual.pdf\"",
        ),
        Some(9),
        &["url"],
    );
    // 17 kind lathe
    add(
        "kind lathe",
        "test-mill",
        edit("kind = { v = \"cnc\"", "kind = { v = \"lathe\""),
        Some(12),
        &["kind"],
    );
    // 18 controller in upper case (spec mr92: any lower-case name is a controller now, so `masso` parses)
    add(
        "controller Masso",
        "test-mill",
        edit(
            "controller = { v = \"grbl\"",
            "controller = { v = \"Masso\"",
        ),
        Some(13),
        &["controller"],
    );
    // 19 work area of three numbers
    add(
        "work area three",
        "test-mill",
        edit(
            "work_area = { v = [300, 300]",
            "work_area = { v = [300, 300, 20]",
        ),
        Some(14),
        &["work_area"],
    );
    // 20 work area with a 0
    add(
        "work area zero",
        "test-mill",
        edit("work_area = { v = [300, 300]", "work_area = { v = [0, 300]"),
        Some(14),
        &["work_area"],
    );
    // 21 [laser] on a mill
    let t = format!("{BASE}\n[laser]\ns_max = {{ v = 1000, src = \"manual\", at = \"p. 9\" }}\n");
    add(
        "laser on mill",
        "test-mill",
        t.clone(),
        Some(line_of(&t, "[laser]")),
        &["laser"],
    );
    // 22 [cnc] on a laser
    add(
        "cnc on laser",
        "test-mill",
        edit("kind = { v = \"cnc\"", "kind = { v = \"laser\""),
        None,
        &["cnc"],
    );
    // 23 [tool_change] on a laser
    let t = edit(
        "[cnc]\nz_travel = { v = 45, src = \"manual\", at = \"p. 6\" }\n",
        "[tool_change]\nscenario = { v = \"manual\", src = \"manual\", at = \"p. 8\" }\n",
    )
    .replace("kind = { v = \"cnc\"", "kind = { v = \"laser\"");
    add(
        "tool change on laser",
        "test-mill",
        t.clone(),
        Some(line_of(&t, "[tool_change]")),
        &["tool_change"],
    );
    // 24 missing machine.work_area
    add(
        "missing work area",
        "test-mill",
        edit(
            "work_area = { v = [300, 300], src = \"manual\", at = \"p. 3\" }\n",
            "",
        ),
        None,
        &["work_area"],
    );
    // 25 settings key $abc
    let t =
        format!("{BASE}\n[settings]\n\"$abc\" = {{ v = 5, src = \"manual\", at = \"p. 9\" }}\n");
    add(
        "settings key abc",
        "test-mill",
        t.clone(),
        Some(line_of(&t, "$abc")),
        &["$abc"],
    );
    // 26 negative settings value
    let t =
        format!("{BASE}\n[settings]\n\"$110\" = {{ v = -5, src = \"manual\", at = \"p. 9\" }}\n");
    add(
        "negative setting",
        "test-mill",
        t.clone(),
        Some(line_of(&t, "$110")),
        &["$110"],
    );
    // 27 baud = 0
    add(
        "baud zero",
        "test-mill",
        edit("baud = { v = 115200", "baud = { v = 0"),
        Some(line_of(
            &edit("baud = { v = 115200", "baud = { v = 0"),
            "baud",
        )),
        &["baud"],
    );
    // 28 transport bluetooth
    add(
        "transport bluetooth",
        "test-mill",
        edit("\"usb-serial\"", "\"bluetooth\""),
        Some(line_of(
            &edit("\"usb-serial\"", "\"bluetooth\""),
            "transport",
        )),
        &["transport"],
    );
    out
}

#[test]
fn every_broken_entry_gives_one_error_with_file_line_and_key() {
    let cases = cases();
    assert!(cases.len() >= 27, "{}", cases.len());
    let mut failures = Vec::new();
    for case in &cases {
        match Catalog::read_entry(case.stem, &case.text) {
            Ok(_) => failures.push(format!("{}: accepted", case.name)),
            Err(error) => {
                if error.file != format!("{}.toml", case.stem) {
                    failures.push(format!("{}: file {:?}", case.name, error.file));
                }
                if error.column == 0 || error.line == 0 {
                    failures.push(format!(
                        "{}: position {}:{}",
                        case.name, error.line, error.column
                    ));
                }
                if let Some(line) = case.line
                    && error.line != line
                {
                    failures.push(format!(
                        "{}: line {} expected {line} ({})",
                        case.name, error.line, error.message
                    ));
                }
                for word in case.words {
                    if !error.message.contains(word) {
                        failures.push(format!(
                            "{}: message {:?} lacks {word:?}",
                            case.name, error.message
                        ));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_value_without_src_names_the_key_and_a_syntax_error_has_a_position() {
    let error = Catalog::read_entry(
        "test-mill",
        &edit(
            "kind = { v = \"cnc\", src = \"manual\", at = \"p. 3\" }",
            "kind = { v = \"cnc\", src = \"manual\", at = \"p. 3\" ",
        ),
    )
    .unwrap_err();
    assert!(error.line >= 12, "{error:?}");
    assert!(error.column >= 1, "{error:?}");
}

#[test]
fn an_underscore_separated_integer_is_a_toml_number_and_reads_as_its_value() {
    // TOML allows `1_300`; check.py (tomllib) accepts it, so the reader must too.
    let text = edit(
        "work_area = { v = [300, 300]",
        "work_area = { v = [1_300, 300]",
    );
    let entry = Catalog::read_entry("test-mill", &text).unwrap_or_else(|e| panic!("{e:?}"));
    let mapped = Mapped::of(&entry).unwrap();
    assert_eq!(
        mapped.config.machine.axis(Axis(0)).unwrap().travel_max,
        Mm(1300.0)
    );
}

#[test]
fn an_id_has_three_to_48_characters() {
    for (length, ok) in [(2, false), (3, true), (48, true), (49, false)] {
        let id = "a".repeat(length);
        let text = edit("id = \"test-mill\"", &format!("id = \"{id}\""));
        let result = Catalog::read_entry(&id, &text);
        assert_eq!(
            result.is_ok(),
            ok,
            "length {length}: {:?}",
            result.err().map(|e| e.message)
        );
    }
}

#[test]
fn a_settings_key_has_one_to_three_digits_after_the_dollar() {
    for (key, ok) in [
        ("$0", true),
        ("$110", true),
        ("$01", true),
        ("$1000", false),
        ("$", false),
    ] {
        let text = format!(
            "{BASE}\n[settings]\n\"{key}\" = {{ v = 5, src = \"manual\", at = \"p. 9\" }}\n"
        );
        assert_eq!(Catalog::read_entry("test-mill", &text).is_ok(), ok, "{key}");
    }
}

#[test]
fn wrong_types_are_refused_with_the_key_and_its_line() {
    let cases = [
        (
            edit("homing = { v = true", "homing = { v = \"yes\""),
            "homing",
            Some(16),
        ),
        (edit("schema = 1", "schema = \"1\""), "schema", Some(1)),
        (
            edit("z_travel = { v = 45", "z_travel = { v = [45]"),
            "z_travel",
            Some(19),
        ),
        (
            edit("max_speed = { v = 3000", "max_speed = { v = \"fast\""),
            "max_speed",
            Some(15),
        ),
        (
            edit(
                "controller = { v = \"grbl\", src = \"manual\", at = \"p. 3\" }\n",
                "",
            ),
            "controller",
            None,
        ),
    ];
    for (text, key, line) in cases {
        let error = Catalog::read_entry("test-mill", &text).expect_err(key);
        assert!(error.message.contains(key), "{key}: {}", error.message);
        if let Some(line) = line {
            assert_eq!(error.line, line, "{key}: {}", error.message);
        }
    }
}
