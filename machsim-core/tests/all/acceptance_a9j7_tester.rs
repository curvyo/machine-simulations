//! Tester's black-box acceptance tests of spec a9j7 part A in `machsim-core`: the limits of criterion 3 at their edges
//! (accepted at the limit, refused one step beyond, read as a file), the docs of criterion 21, and the no-I/O rule of
//! criterion 22. Written from the specification, not from the implementation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use machsim_core::config::parse_tools;

fn tool(number: &str, name: &str, kind: &str, extra: &str) -> String {
    format!(
        "\n[[tool]]\nnumber = {number}\nname = \"{name}\"\nkind = \"{kind}\"\ndiameter = 6\n{extra}"
    )
}

fn library(title: &str, tools: &[String]) -> String {
    let mut text = format!("format_version = 1\nname = \"{title}\"\n");
    for t in tools {
        text.push_str(t);
    }
    text
}

#[test]
fn c3_the_limits_are_inclusive_at_the_edges() {
    let at_limits = [
        library(
            "Edges",
            &[tool(
                "1",
                "Flat",
                "flat",
                "flutes = 1\nlength = 500\ngauge_length = 500\n",
            )],
        ),
        library(
            "Edges",
            &[tool(
                "99",
                "Flat",
                "flat",
                "flutes = 20\nlength = 0.5\ngauge_length = 0\n",
            )],
        ),
        library("Edges", &[tool("5", "Ball", "ball", "")]),
        library("Edges", &[tool("2", &"n".repeat(64), "flat", "")]),
        library(&"t".repeat(64), &[tool("3", "Flat", "flat", "")]),
        library("Edges", &[tool("4", "V", "v", "angle = 10\n")]),
        library("Edges", &[tool("4", "V", "v", "angle = 170\n")]),
        library(
            "Edges",
            &[tool("1", "Big", "flat", "").replace("diameter = 6", "diameter = 100")],
        ),
    ];
    for (index, text) in at_limits.iter().enumerate() {
        let parsed = parse_tools("edge.toml", text);
        assert!(
            parsed.is_ok(),
            "edge case {index} is refused: {:?}",
            parsed.err().map(|e| e.to_string())
        );
    }
}

#[test]
fn c3_one_step_beyond_each_limit_is_refused() {
    let beyond = [
        (
            "number 100",
            library("X", &[tool("100", "Flat", "flat", "")]),
        ),
        (
            "flutes 21",
            library("X", &[tool("1", "Flat", "flat", "flutes = 21\n")]),
        ),
        (
            "angle 171",
            library("X", &[tool("1", "V", "v", "angle = 171\n")]),
        ),
        (
            "angle 9",
            library("X", &[tool("1", "V", "v", "angle = 9\n")]),
        ),
        (
            "flute length 500.5",
            library("X", &[tool("1", "Flat", "flat", "length = 500.5\n")]),
        ),
        (
            "gauge length 500.5",
            library("X", &[tool("1", "Flat", "flat", "gauge_length = 500.5\n")]),
        ),
        (
            "name of 65",
            library("X", &[tool("1", &"n".repeat(65), "flat", "")]),
        ),
        (
            "title of 65",
            library(&"t".repeat(65), &[tool("1", "Flat", "flat", "")]),
        ),
        (
            "flute length 0",
            library("X", &[tool("1", "Flat", "flat", "length = 0\n")]),
        ),
        ("no tool", library("X", &[])),
    ];
    for (label, text) in &beyond {
        assert!(
            parse_tools("edge.toml", text).is_err(),
            "{label} is accepted"
        );
    }
}

#[test]
fn c3_a_file_with_comments_above_inline_and_at_the_end_reads() {
    let text = "format_version = 1\nname = \"Commented\"\n\n# above tool 1\n[[tool]]\nnumber = 1  # inline\nname = \"Flat 6\"\nkind = \"flat\"\ndiameter = 6 # inline\n\n# the end comment\n";
    assert!(parse_tools("commented.toml", text).is_ok());
}

fn crate_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn c22_the_core_source_does_no_io_clock_or_threads() {
    let mut files = Vec::new();
    rust_files(&crate_root().join("machsim-core/src"), &mut files);
    assert!(!files.is_empty());
    let forbidden = [
        "std::fs",
        "std::net",
        "std::process",
        "std::env",
        "SystemTime",
        "Instant::now",
        "std::thread",
    ];
    let mut hits = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        for word in forbidden {
            if text.contains(word) {
                hits.push(format!("{} uses {word}", file.display()));
            }
        }
    }
    // The core's own readers of files are the ones of earlier specs; the new tool library code must add none.
    let new_tool_code = [
        "config/tools.rs",
        "config/tool_check.rs",
        "config/tool_out.rs",
    ];
    let hits: Vec<&String> = hits
        .iter()
        .filter(|hit| new_tool_code.iter().any(|f| hit.contains(f)))
        .collect();
    assert!(
        hits.is_empty(),
        "the tool library code does I/O or reads the clock: {hits:?}"
    );
}

#[test]
fn c21_the_document_has_a_tool_library_section_saying_the_app_writes_it() {
    let text = std::fs::read_to_string(crate_root().join("docs/config-formats.md")).unwrap();
    assert!(text.contains("Tool library"), "no Tool library section");
    let lower = text.to_lowercase();
    assert!(
        lower.contains("the app writes") || lower.contains("written by the app"),
        "the section does not say how the app writes the file"
    );
}

#[test]
fn c19_a_comment_set_apart_from_a_deleted_tool_stays_above_the_tools_that_follow_it() {
    // Tester round 2: one tool deleted and one added in the same save. The comment that stood apart from T1 is about the file,
    // so it must stay above the table of the tool that is in the file (T2), not move below it.
    use machsim_core::config::{parse_tools_values, tools_toml_into};
    use machsim_core::stream::ToolInfo;
    let old = "format_version = 1\nname = \"L\"\n\n# about this file\n\n[[tool]]\nnumber = 1\nname = \"A\"\nkind = \"flat\"\ndiameter = 6\n\n[[tool]]\nnumber = 2\nname = \"B\"\nkind = \"flat\"\ndiameter = 3\n";
    let mut values = parse_tools_values("old", old).unwrap();
    values.tools.remove(0);
    let mut added: ToolInfo = values.tools[0].clone();
    added.number = machsim_core::ToolNumber(3);
    added.name = Some("C".to_owned());
    values.tools.push(added);
    let text = tools_toml_into(old, &values).unwrap();
    let comment = text.find("# about this file").expect("the comment is kept");
    let first_table = text.find("[[tool]]").expect("a table is left");
    assert!(
        comment < first_table,
        "the comment moved below the tools it was above:\n{text}"
    );
    assert_eq!(parse_tools_values("new", &text).unwrap(), values);
}
