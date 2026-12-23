//! Spec a9j7 parts B and C in the core: the memory file (criteria 24, 35), the key of a machine (25), the choice of the library
//! (26), the slots laid over a magazine (34, 38) and the format 18 messages. Fixtures: `tests/fixtures/machine-tools/`.

use std::path::Path;

use machsim_core::ToolNumber;
use machsim_core::changer::Slot;
use machsim_core::config::{
    MachineTools, ToolsFrom, ToolsNames, machine_of_key, machine_tools_toml, memory_key,
    memory_path, parse_machine, parse_machine_tools, resolve_tools,
};
use machsim_core::stream::{
    Available, ClientMessage, FORMAT_VERSION, MachineToolsInfo, MachineToolsName, ServerMessage,
    StreamError, decode_client, decode_server, encode_client, encode_server,
};

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
}

fn fixture(name: &str) -> (String, String) {
    let file = format!("tests/fixtures/machine-tools/{name}");
    let text = std::fs::read_to_string(root().join(&file)).unwrap();
    (file, text)
}

fn error_of(name: &str) -> String {
    let (file, text) = fixture(name);
    parse_machine_tools(&file, &text).unwrap_err().to_string()
}

fn slot(slot: u32, tool: u32) -> Slot {
    Slot {
        slot,
        tool: ToolNumber(tool),
    }
}

// ---- criterion 24: the reader and the writer -----------------------------------------------------------------------------

#[test]
fn c24_the_memory_file_gives_the_library_and_the_slots_in_slot_order() {
    let (file, text) = fixture("valid.toml");
    let memory = parse_machine_tools(&file, &text).unwrap();
    assert_eq!(memory.tools, "my-tools");
    assert_eq!(memory.slots, [slot(1, 2), slot(3, 5)]);
}

#[test]
fn c24_each_fault_is_one_line_with_the_place_of_its_key() {
    let cases = [
        // A missing key is reported at the table header (the start of the file for the top table).
        ("missing-tools.toml", ":1:1: missing key `tools`"),
        (
            "bad-name.toml",
            ":2:9: `tools` is `My Tools`: a library name is 1 to 64 characters of a-z, 0-9, - and _, starting with a letter or digit",
        ),
        (
            "unknown-key.toml",
            ":3:1: unknown key `library`, expected one of `format_version`, `tools`, `slot`",
        ),
        (
            "wrong-type.toml",
            ":2:9: invalid type: integer `5`, expected a string",
        ),
        (
            "format-2.toml",
            ":1:18: `format_version` 2 is not supported; this build reads 1",
        ),
    ];
    for (name, tail) in cases {
        let file = format!("tests/fixtures/machine-tools/{name}");
        assert_eq!(error_of(name), format!("{file}{tail}"), "{name}");
    }
    let syntax = error_of("syntax.toml");
    assert!(
        syntax.starts_with("tests/fixtures/machine-tools/syntax.toml:2:"),
        "{syntax}"
    );
}

#[test]
fn c24_the_written_text_reads_back_to_the_same_values() {
    let memory = MachineTools {
        tools: "my-tools".to_owned(),
        slots: vec![slot(5, 1), slot(3, 5)],
    };
    let text = machine_tools_toml(&memory);
    assert_eq!(
        text,
        "format_version = 1\ntools = \"my-tools\"\n\n[[slot]]\nslot = 3\ntool = 5\n\n[[slot]]\nslot = 5\ntool = 1\n"
    );
    let read = parse_machine_tools("written", &text).unwrap();
    assert_eq!(read.tools, "my-tools");
    assert_eq!(read.slots, [slot(3, 5), slot(5, 1)]);
    let plain = machine_tools_toml(&MachineTools {
        tools: "hobby-tools".to_owned(),
        slots: Vec::new(),
    });
    assert_eq!(plain, "format_version = 1\ntools = \"hobby-tools\"\n");
}

// ---- criterion 25: where the file lives -----------------------------------------------------------------------------------

#[test]
fn c25_the_key_of_a_machine_names_its_memory_file() {
    let key = |name: Option<&str>| memory_key(name).map(|key| memory_path(&key));
    assert_eq!(
        key(Some("hobby-router")).as_deref(),
        Some("machine-tools/hobby-router.toml")
    );
    assert_eq!(
        key(Some("db:sienci-longmill-mk2-30x30")).as_deref(),
        Some("machine-tools/db/sienci-longmill-mk2-30x30.toml")
    );
    // Every combination of an entry shares the entry's file.
    assert_eq!(
        key(Some("db:unclephil-volksfraese-vf1--a--b")).as_deref(),
        Some("machine-tools/db/unclephil-volksfraese-vf1.toml")
    );
    assert_eq!(
        key(Some("db:unclephil-volksfraese-vf1")).as_deref(),
        Some("machine-tools/db/unclephil-volksfraese-vf1.toml")
    );
    assert_eq!(
        key(None).as_deref(),
        Some("machine-tools/generic-3axis.toml")
    );
    assert_eq!(machine_of_key("db/x-y"), "db:x-y");
    assert_eq!(machine_of_key("hobby-router"), "hobby-router");
}

#[test]
fn c25_no_machine_name_can_make_a_path_leave_the_folder() {
    for name in [
        "../x",
        "..",
        ".hidden",
        "a/b",
        "a\\b",
        "",
        "x..y",
        "db:../x",
        "db:a/b",
        "db:",
        "/etc/passwd",
    ] {
        assert_eq!(memory_key(Some(name)), None, "{name:?}");
    }
}

// ---- criterion 26: which library a run uses -------------------------------------------------------------------------------

#[test]
fn c26_the_flag_then_the_job_then_the_request_then_the_memory_then_the_library_so_far() {
    let names = ToolsNames {
        flag: Some("flag"),
        job: Some("job"),
        chosen: Some("chosen"),
        memory: Some("memory"),
        so_far: Some("so-far"),
    };
    let expected = [
        ("flag", ToolsFrom::Flag),
        ("job", ToolsFrom::Job),
        ("chosen", ToolsFrom::Chosen),
        ("memory", ToolsFrom::Memory),
        ("so-far", ToolsFrom::SoFar),
    ];
    let mut names = names;
    for (name, from) in expected {
        assert_eq!(resolve_tools(&names), Some((name.to_owned(), from)));
        match from {
            ToolsFrom::Flag => names.flag = None,
            ToolsFrom::Job => names.job = None,
            ToolsFrom::Chosen => names.chosen = None,
            ToolsFrom::Memory => names.memory = None,
            ToolsFrom::SoFar => names.so_far = None,
        }
    }
    assert_eq!(resolve_tools(&names), None);
}

// ---- criteria 34 and 38: the slots laid over a magazine -------------------------------------------------------------------

fn atc_router() -> machsim_core::changer::Changer {
    let text = std::fs::read_to_string(root().join("config/machines/atc-router.toml")).unwrap();
    parse_machine("atc-router", &text).unwrap().changer
}

#[test]
fn c34_a_remembered_slot_is_laid_over_the_machine_files_magazine() {
    let file = atc_router();
    let (changer, unknown) = file.with_slots(&[slot(3, 5)]);
    assert!(unknown.is_empty());
    let tools: Vec<u32> = changer.slots().iter().map(|s| s.tool.0).collect();
    assert_eq!(tools, [1, 2, 5, 4, 5, 6]);
    assert_eq!(changer.rack(), file.rack());
    assert_eq!(changer.change_time(), file.change_time());
}

#[test]
fn c34_a_slot_the_magazine_lacks_is_named_and_left_out() {
    let (changer, unknown) = atc_router().with_slots(&[slot(9, 5), slot(2, 3)]);
    assert_eq!(unknown, [9]);
    assert_eq!(changer.slots()[1].tool, ToolNumber(3));
    // A manual machine has no slot at all.
    let manual = machsim_core::changer::Changer::default();
    assert_eq!(manual.with_slots(&[slot(1, 1)]).1, [1]);
}

#[test]
fn c38_the_slots_that_differ_from_the_machine_file_are_the_ones_to_remember() {
    let file = atc_router();
    assert!(file.slots_differing(&file).is_empty());
    let (changed, _) = file.with_slots(&[slot(3, 5), slot(6, 1)]);
    assert_eq!(changed.slots_differing(&file), [slot(3, 5), slot(6, 1)]);
    // A slot put back to the machine file's tool is not remembered.
    let (back, _) = changed.with_slots(&[slot(3, 3)]);
    assert_eq!(back.slots_differing(&file), [slot(6, 1)]);
}

// ---- the messages of format 18 -----------------------------------------------------------------------------------------

#[test]
fn the_messages_of_format_18_round_trip_as_one_line_each() {
    for message in [
        ClientMessage::UseTools,
        ClientMessage::ForgetTools,
        ClientMessage::SetSlots {
            slots: vec![slot(1, 1), slot(3, 5)],
        },
        ClientMessage::SaveTools {
            name: "my-tools".to_owned(),
            replace: false,
            use_for_machine: true,
        },
        ClientMessage::Open {
            machine: "hobby-router".to_owned(),
            controller: None,
            program: None,
            recording: Some("3axis-lines.events.txt.gz".to_owned()),
            sender: None,
            pace: None,
            job: None,
            tools: Some("my-tools".to_owned()),
        },
    ] {
        let line = encode_client(&message);
        assert!(!line.contains('\n'), "{line}");
        assert_eq!(decode_client(1, &line).unwrap(), Some(message));
    }
    let message = ServerMessage::MachineTools {
        machine_tools: MachineToolsInfo {
            key: "db/unclephil-volksfraese-vf1".to_owned(),
            tools: Some("my-tools".to_owned()),
            slots: vec![slot(1, 1)],
            tools_from: Some(machsim_core::config::ToolsFrom::Memory),
            slots_dirty: true,
        },
        available: vec![MachineToolsName {
            machine: "db:unclephil-volksfraese-vf1".to_owned(),
            tools: "my-tools".to_owned(),
        }],
    };
    let line = encode_server(&message);
    assert!(!line.contains('\n'), "{line}");
    assert_eq!(decode_server(1, &line).unwrap(), Some(message));
}

#[test]
fn the_new_keys_are_optional_on_the_wire() {
    // A message of this format without the keys of parts B and C: the defaults apply.
    let save = decode_client(1, r#"{"t":"SaveTools","name":"x"}"#).unwrap();
    assert_eq!(
        save,
        Some(ClientMessage::SaveTools {
            name: "x".to_owned(),
            replace: false,
            use_for_machine: false,
        })
    );
    assert_eq!(Available::default().machine_tools, []);
}

#[test]
fn a_hello_of_format_17_fails_naming_18_and_17() {
    let line = format!(r#"{{"t":"Hello","format_version":{}}}"#, FORMAT_VERSION - 1);
    let error = decode_server(1, &line).unwrap_err();
    assert_eq!(
        error,
        StreamError::Version {
            line: 1,
            found: 17,
            supported: 18
        }
    );
}
