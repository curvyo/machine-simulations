//! Tester's black-box acceptance tests of spec a9j7 parts B and C in the core: criteria 24 (the memory file reader and writer),
//! 25 (the memory key per machine and its folder), 26 (the precedence, as one function) and 35 (slot errors of the file).
//! Written from the specification and its fixtures in `tests/fixtures/machine-tools/`; expected values are hand-written.

use std::path::Path;

use machsim_core::ToolNumber;
use machsim_core::config::{
    ToolsFrom, ToolsNames, machine_tools_toml, memory_key, memory_path, parse_machine_tools,
    resolve_tools,
};

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
}

fn fixture_text(name: &str) -> String {
    std::fs::read_to_string(root().join("tests/fixtures/machine-tools").join(name)).unwrap()
}

/// The error of a fixture, read as the file `name`.
fn error_of(name: &str) -> String {
    parse_machine_tools(name, &fixture_text(name))
        .expect_err(name)
        .to_string()
}

// ---- criterion 24: the reader and the writer ---------------------------------------------------------------------

#[test]
fn c24_the_reader_returns_the_library_name_and_the_slots() {
    let memory = parse_machine_tools("valid.toml", &fixture_text("valid.toml")).unwrap();
    assert_eq!(memory.tools, "my-tools");
    assert_eq!(memory.slots.len(), 2, "{memory:?}");
    let pairs: Vec<(u32, ToolNumber)> = memory.slots.iter().map(|s| (s.slot, s.tool)).collect();
    assert!(pairs.contains(&(3, ToolNumber(5))), "{pairs:?}");
    assert!(pairs.contains(&(1, ToolNumber(2))), "{pairs:?}");
}

#[test]
fn c24_each_bad_fixture_answers_exactly_one_located_error_on_the_line_of_its_key() {
    // (fixture, line of the key; the table header for a missing key; a word the message names)
    let cases: [(&str, u32, &str); 11] = [
        ("bad-name.toml", 2, "tools"),
        ("format-2.toml", 1, "format_version"),
        ("slot-0.toml", 5, "slot"),
        ("slot-100.toml", 5, "slot"),
        ("slot-twice.toml", 9, "slot"),
        ("slot-without-tool.toml", 4, "tool"),
        ("tool-0.toml", 6, "tool"),
        ("tool-100.toml", 6, "tool"),
        ("unknown-key.toml", 3, "library"),
        ("syntax.toml", 2, ""),
        ("wrong-type.toml", 2, ""),
    ];
    for (name, line, word) in cases {
        let message = error_of(name);
        assert!(
            !message.contains('\n'),
            "{name}: more than one line: {message}"
        );
        assert!(
            message.starts_with(&format!("{name}:{line}:")),
            "{name}: expected the line {line}, got {message}"
        );
        assert!(
            message
                .get(format!("{name}:{line}:").len()..)
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())),
            "{name}: no column after the line: {message}"
        );
        if !word.is_empty() {
            assert!(
                message.contains(word),
                "{name}: does not name {word}: {message}"
            );
        }
    }
}

#[test]
fn c24_a_missing_tools_key_is_one_error_at_the_table_header() {
    // The root table starts on line 1, so the error of a missing root key sits there.
    let message = error_of("missing-tools.toml");
    assert!(!message.contains('\n'), "{message}");
    assert!(message.starts_with("missing-tools.toml:1:"), "{message}");
    assert!(message.contains("tools"), "{message}");
}

#[test]
fn c24_the_writer_text_reads_back_to_equal_values() {
    let memory = parse_machine_tools("valid.toml", &fixture_text("valid.toml")).unwrap();
    let text = machine_tools_toml(&memory);
    assert!(text.contains("tools = \"my-tools\""), "{text}");
    let back = parse_machine_tools("written.toml", &text).unwrap();
    assert_eq!(back, memory, "{text}");
}

// ---- criterion 25: the key per machine and the folder ------------------------------------------------------------

#[test]
fn c25_a_machine_file_and_a_catalog_machine_have_their_own_memory_file() {
    let key = memory_key(Some("hobby-router")).expect("a key");
    assert!(
        memory_path(&key).ends_with("machine-tools/hobby-router.toml"),
        "{}",
        memory_path(&key)
    );
    let db = memory_key(Some("db:sienci-longmill-mk2-30x30")).expect("a key");
    assert!(
        memory_path(&db).ends_with("machine-tools/db/sienci-longmill-mk2-30x30.toml"),
        "{}",
        memory_path(&db)
    );
    let built_in = memory_key(None).expect("a key for the built-in machine");
    assert!(
        memory_path(&built_in).ends_with("machine-tools/generic-3axis.toml"),
        "{}",
        memory_path(&built_in)
    );
}

#[test]
fn c25_a_combination_shares_the_file_of_its_entry() {
    let entry = memory_key(Some("db:sienci-longmill-mk2-30x30")).expect("a key");
    for combination in [
        "db:sienci-longmill-mk2-30x30--v1--v2",
        "db:sienci-longmill-mk2-30x30--a--b",
    ] {
        let key = memory_key(Some(combination)).expect("a key for a combination");
        assert_eq!(memory_path(&key), memory_path(&entry), "{combination}");
    }
}

#[test]
fn c25_no_machine_name_makes_a_path_leave_the_folder() {
    let hostile = [
        "../escape",
        "/etc/passwd",
        "a/../../b",
        "..",
        "db:../x",
        "db:/abs",
        "x\\y",
        "",
        "hobby-router/../../x",
    ];
    for name in hostile {
        let Some(key) = memory_key(Some(name)) else {
            continue;
        };
        let path = memory_path(&key);
        assert!(!path.contains(".."), "{name} gives {path}");
        assert!(!path.starts_with('/'), "{name} gives {path}");
        assert!(!path.contains('\\'), "{name} gives {path}");
        assert!(
            path.starts_with("machine-tools/") || path.contains("machine-tools/"),
            "{name} gives {path}"
        );
    }
}

// ---- criterion 26: one function for the precedence ----------------------------------------------------------------

#[test]
fn c26_resolve_tools_takes_the_first_name_in_precedence_order() {
    let all = ToolsNames {
        flag: Some("flag-tools"),
        job: Some("job-tools"),
        chosen: Some("chosen-tools"),
        memory: Some("memory-tools"),
        so_far: Some("so-far-tools"),
    };
    let cases: [(ToolsNames<'_>, Option<(&str, ToolsFrom)>); 6] = [
        (all, Some(("flag-tools", ToolsFrom::Flag))),
        (
            ToolsNames { flag: None, ..all },
            Some(("job-tools", ToolsFrom::Job)),
        ),
        (
            ToolsNames {
                flag: None,
                job: None,
                ..all
            },
            Some(("chosen-tools", ToolsFrom::Chosen)),
        ),
        (
            ToolsNames {
                flag: None,
                job: None,
                chosen: None,
                ..all
            },
            Some(("memory-tools", ToolsFrom::Memory)),
        ),
        (
            ToolsNames {
                flag: None,
                job: None,
                chosen: None,
                memory: None,
                ..all
            },
            Some(("so-far-tools", ToolsFrom::SoFar)),
        ),
        (ToolsNames::default(), None),
    ];
    for (names, expected) in cases {
        let got = resolve_tools(&names);
        match (got, expected) {
            (None, None) => {}
            (Some((name, from)), Some((want, want_from))) => {
                assert_eq!(name, want, "{names:?}");
                assert_eq!(from, want_from, "{names:?}");
            }
            (got, expected) => panic!("{names:?}: got {got:?}, expected {expected:?}"),
        }
    }
}

// ---- criterion 35: the slot errors of the file --------------------------------------------------------------------

#[test]
fn c35_a_slot_or_tool_outside_one_to_ninety_nine_and_a_repeated_slot_are_file_errors() {
    for name in [
        "slot-0.toml",
        "slot-100.toml",
        "slot-twice.toml",
        "tool-0.toml",
        "tool-100.toml",
    ] {
        let message = error_of(name);
        assert!(message.starts_with(&format!("{name}:")), "{message}");
    }
}
