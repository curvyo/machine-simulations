//! Spec a9j7 part A in the core: criterion 1 (the stream), 2 (the written file), 3 (one validation for the file and the
//! stream) and 19 (Save keeps the comments of the file it replaces). Expected texts are the golden files of
//! `tests/fixtures/tool-library/`, written by hand.

use std::fmt::Write as _;
use std::path::Path;

use machsim_core::config::{
    check_library, parse_tools, parse_tools_values, tools_toml, tools_toml_into,
};
use machsim_core::stream::{
    ClientMessage, ErrorCode, LibraryInfo, LibraryValues, ServerMessage, ToolInfo, ToolShape,
    decode_client, decode_server, encode_client, encode_server,
};
use machsim_core::{Degrees, Mm, ToolNumber};

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap()
}

fn golden(name: &str) -> String {
    read(&format!("tests/fixtures/tool-library/{name}"))
}

fn values_of(path: &str) -> LibraryValues {
    parse_tools_values(path, &read(path)).unwrap()
}

fn tool(number: u32) -> ToolInfo {
    ToolInfo {
        number: ToolNumber(number),
        kind: ToolShape::Flat,
        diameter: Mm(6.0),
        angle: None,
        name: Some("Flat end mill 6 mm".to_owned()),
        flutes: None,
        length: None,
        gauge_length: Mm(0.0),
    }
}

// ---- criterion 1: the messages -----------------------------------------------------------------------------------

#[test]
fn c1_every_message_of_the_spec_round_trips_as_one_line() {
    let library = values_of("config/tools/hobby-tools.toml");
    for message in [
        ClientMessage::SetTools {
            library: library.clone(),
        },
        ClientMessage::NewTools,
        ClientMessage::SaveTools {
            name: "my-tools".to_owned(),
            replace: true,
            use_for_machine: false,
        },
    ] {
        let line = encode_client(&message);
        assert!(!line.contains('\n'), "{line}");
        assert_eq!(decode_client(1, &line).unwrap(), Some(message));
    }
    let message = ServerMessage::Library {
        library: LibraryInfo {
            name: Some("my-tools".to_owned()),
            title: "Hobby tools".to_owned(),
            dirty: false,
        },
        tools: vec!["hobby-tools".to_owned(), "my-tools".to_owned()],
    };
    let line = encode_server(&message);
    assert!(!line.contains('\n'), "{line}");
    assert_eq!(decode_server(1, &line).unwrap(), Some(message));
    let error = ServerMessage::Error {
        code: ErrorCode::Tools,
        text: "T1 diameter: is 0 mm".to_owned(),
    };
    assert!(encode_server(&error).contains(r#""code":"tools""#));
    assert_eq!(
        decode_server(1, &encode_server(&error)).unwrap(),
        Some(error)
    );
}

// ---- criterion 2: the written file -------------------------------------------------------------------------------

#[test]
fn c2_the_written_text_reads_back_to_the_same_values_and_equals_the_goldens() {
    let cases = [
        (
            "config/tools/hobby-tools.toml",
            "hobby-tools.canonical.toml",
        ),
        ("config/tools/atc-tools.toml", "atc-tools.canonical.toml"),
        (
            "config/tools/probe-tools.toml",
            "probe-tools.canonical.toml",
        ),
    ];
    for (shipped, golden_name) in cases {
        let values = values_of(shipped);
        let text = tools_toml(&values);
        assert_eq!(text, golden(golden_name), "{shipped}");
        assert_eq!(parse_tools_values("written", &text).unwrap(), values);
    }
    let v_bit = LibraryValues {
        name: "Every key".to_owned(),
        tools: vec![ToolInfo {
            number: ToolNumber(3),
            kind: ToolShape::V,
            diameter: Mm(12.5),
            angle: Some(Degrees(60.0)),
            name: Some("V-bit 60 degrees".to_owned()),
            flutes: Some(2),
            length: Some(Mm(10.25)),
            gauge_length: Mm(31.75),
        }],
    };
    let text = tools_toml(&v_bit);
    assert_eq!(text, golden("v-bit-every-key.canonical.toml"));
    assert_eq!(parse_tools_values("written", &text).unwrap(), v_bit);
}

#[test]
fn c2_the_tools_are_written_in_number_order_and_a_gauge_length_of_zero_is_left_out() {
    let library = LibraryValues {
        name: "Order".to_owned(),
        tools: vec![tool(7), tool(2)],
    };
    let text = tools_toml(&library);
    assert!(text.find("number = 2").unwrap() < text.find("number = 7").unwrap());
    assert!(
        !text.contains("gauge_length") && !text.contains("angle"),
        "{text}"
    );
    // The library title may hold characters TOML must quote.
    let quoted = LibraryValues {
        name: "A \"quoted\" \\ name".to_owned(),
        tools: vec![tool(1)],
    };
    let back = parse_tools_values("q", &tools_toml(&quoted)).unwrap();
    assert_eq!(back.name, quoted.name);
}

// ---- criterion 3: one validation ---------------------------------------------------------------------------------

/// Edits applied to the second tool of a valid library; (what changes, the key the error names, words of the limit).
type Edit = fn(&mut ToolInfo);

fn library_with(edit: Edit) -> LibraryValues {
    let mut library = values_of("config/tools/hobby-tools.toml");
    edit(&mut library.tools[1]);
    library
}

/// The file text of `library`, written by hand here rather than by `tools_toml` (which a bad value must not reach).
fn file_of(library: &LibraryValues) -> String {
    let mut out = format!(
        "format_version = 1\nname = \"{}\"\n",
        library.name.escape_default()
    );
    for tool in &library.tools {
        write!(
            out,
            "\n[[tool]]\nnumber = {}\nname = \"{}\"\nkind = \"{}\"\ndiameter = {:?}\n",
            tool.number.0,
            tool.name.clone().unwrap_or_default().escape_default(),
            match tool.kind {
                ToolShape::Flat => "flat",
                ToolShape::Ball => "ball",
                ToolShape::V => "v",
            },
            tool.diameter.0
        )
        .unwrap();
        if let Some(angle) = tool.angle {
            writeln!(out, "angle = {:?}", angle.0).unwrap();
        }
        if let Some(flutes) = tool.flutes {
            writeln!(out, "flutes = {flutes}").unwrap();
        }
        if let Some(length) = tool.length {
            writeln!(out, "length = {:?}", length.0).unwrap();
        }
        writeln!(out, "gauge_length = {:?}", tool.gauge_length.0).unwrap();
    }
    out
}

#[test]
fn c3_the_file_reader_and_the_stream_check_name_the_same_key_and_limit() {
    let cases: Vec<(&str, Edit, &str, &str)> = vec![
        (
            "number 0",
            |t| t.number = ToolNumber(0),
            "number",
            "1 to 99",
        ),
        (
            "number 100",
            |t| t.number = ToolNumber(100),
            "number",
            "1 to 99",
        ),
        ("duplicate", |t| t.number = ToolNumber(1), "number", "twice"),
        (
            "diameter 0",
            |t| t.diameter = Mm(0.0),
            "diameter",
            "above 0 and at most 100 mm",
        ),
        (
            "diameter 100.5",
            |t| t.diameter = Mm(100.5),
            "diameter",
            "above 0 and at most 100 mm",
        ),
        (
            "V without angle",
            |t| {
                t.kind = ToolShape::V;
                t.angle = None;
            },
            "angle",
            "10 to 170",
        ),
        (
            "angle 9",
            |t| {
                t.kind = ToolShape::V;
                t.angle = Some(Degrees(9.0));
            },
            "angle",
            "10 to 170",
        ),
        (
            "angle 171",
            |t| {
                t.kind = ToolShape::V;
                t.angle = Some(Degrees(171.0));
            },
            "angle",
            "10 to 170",
        ),
        (
            "angle on flat",
            |t| t.angle = Some(Degrees(60.0)),
            "angle",
            "only for kind",
        ),
        ("flutes 0", |t| t.flutes = Some(0), "flutes", "1 to 20"),
        ("flutes 21", |t| t.flutes = Some(21), "flutes", "1 to 20"),
        (
            "length 0",
            |t| t.length = Some(Mm(0.0)),
            "length",
            "above 0 and at most 500 mm",
        ),
        (
            "length 500.1",
            |t| t.length = Some(Mm(500.1)),
            "length",
            "above 0 and at most 500 mm",
        ),
        (
            "gauge -1",
            |t| t.gauge_length = Mm(-1.0),
            "gauge_length",
            "0 to 500 mm",
        ),
        (
            "gauge 500.1",
            |t| t.gauge_length = Mm(500.1),
            "gauge_length",
            "0 to 500 mm",
        ),
        (
            "name empty",
            |t| t.name = Some(String::new()),
            "name",
            "1 to 64 characters",
        ),
        (
            "name 65",
            |t| t.name = Some("x".repeat(65)),
            "name",
            "1 to 64 characters",
        ),
        (
            "name with a line break",
            |t| t.name = Some("a\nb".to_owned()),
            "name",
            "control",
        ),
    ];
    for (what, edit, key, limit) in cases {
        let library = library_with(edit);
        let issue = check_library(&library).expect_err(what);
        assert_eq!(issue.key, key, "{what}");
        let text = issue.text(&library);
        let number = library.tools[issue.tool.unwrap()].number.0;
        assert!(
            text.starts_with(&format!("T{number} {key}: ")) && text.contains(limit),
            "{what}: {text}"
        );
        // The same values as a file: the reader names the same key and limit.
        let error = parse_tools("bad.toml", &file_of(&library)).expect_err(what);
        assert!(
            error.message.contains(&format!("`{key}`")) && error.message.contains(limit),
            "{what}: {}",
            error.message
        );
    }
}

#[test]
fn c3_the_title_and_an_empty_library_are_checked_too() {
    let mut library = values_of("config/tools/hobby-tools.toml");
    for (title, words) in [(String::new(), "empty"), ("x".repeat(65), "65 characters")] {
        library.name = title;
        let text = check_library(&library).unwrap_err().text(&library);
        assert!(text.starts_with("name: ") && text.contains(words), "{text}");
        let error = parse_tools("bad.toml", &file_of(&library)).unwrap_err();
        assert!(error.message.contains("`name`"), "{}", error.message);
    }
    library.name = "Title".to_owned();
    library.tools.clear();
    let text = check_library(&library).unwrap_err().text(&library);
    assert!(text.contains("at least one tool"), "{text}");
}

#[test]
fn c3_the_shipped_libraries_pass() {
    for stem in ["hobby-tools", "atc-tools", "probe-tools"] {
        let values = values_of(&format!("config/tools/{stem}.toml"));
        check_library(&values).unwrap();
        let library = parse_tools(stem, &read(&format!("config/tools/{stem}.toml"))).unwrap();
        assert_eq!(library.values, values);
    }
}

// ---- criterion 19 (the dated note): Save keeps what the file has -------------------------------------------------

fn probe_text() -> String {
    read("config/tools/probe-tools.toml")
}

#[test]
fn c19_a_changed_diameter_changes_that_line_and_nothing_else() {
    let mut values = values_of("config/tools/probe-tools.toml");
    values.tools[0].diameter = Mm(8.0);
    let text = tools_toml_into(&probe_text(), &values).unwrap();
    assert_eq!(text, golden("probe-tools.diameter-8.toml"));
    let (old, new) = (probe_text(), text);
    let differing: Vec<_> = old
        .lines()
        .zip(new.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(differing, vec![("diameter = 6", "diameter = 8")]);
    assert_eq!(old.lines().count(), new.lines().count());
}

#[test]
fn c19_an_unchanged_library_gives_the_same_text_byte_for_byte() {
    let values = values_of("config/tools/probe-tools.toml");
    assert_eq!(
        tools_toml_into(&probe_text(), &values).unwrap(),
        probe_text()
    );
}

#[test]
fn c19_a_new_tool_is_appended_after_the_last_tool_in_the_style_of_the_file() {
    let mut values = values_of("config/tools/probe-tools.toml");
    values.tools.push(ToolInfo {
        number: ToolNumber(3),
        kind: ToolShape::Ball,
        diameter: Mm(3.0),
        angle: None,
        name: Some("Ball end mill 3 mm".to_owned()),
        flutes: Some(2),
        length: None,
        gauge_length: Mm(35.0),
    });
    let text = tools_toml_into(&probe_text(), &values).unwrap();
    assert_eq!(text, golden("probe-tools.added-t3.toml"));
    assert_eq!(parse_tools_values("w", &text).unwrap(), values);
}

#[test]
fn c19_a_deleted_tool_goes_with_the_comments_directly_above_its_table() {
    let mut values = values_of("config/tools/probe-tools.toml");
    values.tools.remove(0);
    let text = tools_toml_into(&probe_text(), &values).unwrap();
    assert_eq!(text, golden("probe-tools.deleted-t1.toml"));
}

#[test]
fn c19_a_deleted_tool_leaves_a_comment_that_is_set_apart_by_blank_lines() {
    // Only the comment lines directly above the table go with it; the section note between blank lines belongs to the file.
    let old = "format_version = 1\nname = \"L\"\n\n[[tool]]\nnumber = 1\nname = \"A\"\nkind = \"flat\"\ndiameter = 6\n\n# ---- small tools ----\n\n# the 3 mm cutter\n[[tool]]\nnumber = 2\nname = \"B\"\nkind = \"flat\"\ndiameter = 3\n\n[[tool]]\nnumber = 3\nname = \"C\"\nkind = \"flat\"\ndiameter = 2\n";
    let mut values = parse_tools_values("old", old).unwrap();
    values.tools.remove(1);
    let text = tools_toml_into(old, &values).unwrap();
    let expected = "format_version = 1\nname = \"L\"\n\n[[tool]]\nnumber = 1\nname = \"A\"\nkind = \"flat\"\ndiameter = 6\n\n# ---- small tools ----\n\n[[tool]]\nnumber = 3\nname = \"C\"\nkind = \"flat\"\ndiameter = 2\n";
    assert_eq!(text, expected);
}

#[test]
fn c19_removing_the_first_tool_keeps_a_general_comment_set_apart_from_it() {
    let old = "format_version = 1\nname = \"L\"\n\n# about this file\n\n# the big one\n[[tool]]\nnumber = 1\nname = \"A\"\nkind = \"flat\"\ndiameter = 6\n\n# the small one\n[[tool]]\nnumber = 2\nname = \"B\"\nkind = \"flat\"\ndiameter = 3\n";
    let mut values = parse_tools_values("old", old).unwrap();
    values.tools.remove(0);
    let text = tools_toml_into(old, &values).unwrap();
    let expected = "format_version = 1\nname = \"L\"\n\n# about this file\n\n# the small one\n[[tool]]\nnumber = 2\nname = \"B\"\nkind = \"flat\"\ndiameter = 3\n";
    assert_eq!(text, expected);
}

#[test]
fn c19_the_order_of_the_tools_is_not_a_difference() {
    let mut values = values_of("config/tools/probe-tools.toml");
    let sorted = values.clone();
    values.tools.reverse();
    assert!(values.same_as(&sorted));
    assert!(values.same_tools(&sorted));
    values.tools[0].diameter = Mm(9.0);
    assert!(!values.same_as(&sorted));
    assert!(!values.same_tools(&sorted));
    let mut renamed = sorted.clone();
    renamed.name = "Other".to_owned();
    assert!(!renamed.same_as(&sorted));
    assert!(renamed.same_tools(&sorted));
}

#[test]
fn c19_a_comment_after_a_value_and_the_other_tools_comments_stay() {
    let old = "format_version = 1\nname = \"Mine\" # my own\n\n# the big one\n[[tool]]\nnumber = 1\nname = \"A\"\nkind = \"flat\"\ndiameter = 6 # mm\n\n# the small one\n[[tool]]\nnumber = 2\nname = \"B\"\nkind = \"ball\"\ndiameter = 3.0\nflutes = 2\n";
    let mut values = parse_tools_values("old", old).unwrap();
    values.name = "Mine, edited".to_owned();
    values.tools[0].diameter = Mm(7.5);
    values.tools[1].flutes = None;
    values.tools[1].diameter = Mm(3.0);
    let text = tools_toml_into(old, &values).unwrap();
    let expected = "format_version = 1\nname = \"Mine, edited\" # my own\n\n# the big one\n[[tool]]\nnumber = 1\nname = \"A\"\nkind = \"flat\"\ndiameter = 7.5 # mm\n\n# the small one\n[[tool]]\nnumber = 2\nname = \"B\"\nkind = \"ball\"\ndiameter = 3.0\n";
    assert_eq!(text, expected);
}

#[test]
fn c19_text_that_is_not_a_library_file_is_an_error_for_the_caller() {
    let values = values_of("config/tools/probe-tools.toml");
    assert!(tools_toml_into("this is = = not toml", &values).is_err());
}

#[test]
fn c1_a_hello_carries_the_library_and_a_format_16_hello_fails_naming_17_and_16() {
    use machsim_core::playback::{HelloConfig, Playback};
    use machsim_core::stream::StreamError;
    let info = LibraryInfo {
        name: Some("hobby-tools".to_owned()),
        title: "Hobby tools".to_owned(),
        dirty: false,
    };
    let config = HelloConfig {
        library: Some(info.clone()),
        ..HelloConfig::default()
    };
    let hello = Playback::idle(machsim_core::Machine::generic_3axis())
        .with_config(config)
        .hello();
    let line = encode_server(&hello);
    assert!(
        line.contains(r#""library":{"name":"hobby-tools","title":"Hobby tools","dirty":false}"#),
        "{line}"
    );
    assert_eq!(decode_server(1, &line).unwrap(), Some(hello));
    let none = encode_server(&Playback::idle(machsim_core::Machine::generic_3axis()).hello());
    assert!(none.contains(r#""library":null"#), "{none}");
    let old = line.replace(r#""format_version":18"#, r#""format_version":16"#);
    match decode_server(1, &old) {
        Err(StreamError::Version {
            found, supported, ..
        }) => assert_eq!((found, supported), (16, 18)),
        other => panic!("{other:?}"),
    }
    let text = decode_server(1, &old).unwrap_err().to_string();
    assert!(
        text.contains("format 16") && text.contains("speaks 18"),
        "{text}"
    );
}
