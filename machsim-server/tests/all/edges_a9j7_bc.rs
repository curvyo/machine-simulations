//! Tester's edge tests of spec a9j7 parts B and C for the binary: the inputs the acceptance criteria do not name (a machine file
//! renamed on disk, two memory files with one stem in different folders, a remembered library deleted or broken, a laser, a
//! read-only config folder, a manual machine in the slot editor, a slot put back to the machine file's tool, a name that would
//! leave the folder). Written from the spec, after the acceptance file, before the implementation's diff was read.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]

use std::time::Duration;

use machsim_core::config::parse_machine_tools;
use serde_json::json;

use super::acceptance_a9j7_bc::{
    atc_machine_slots, atc_run, connect, hello_of, idle, kind, memory_of, of, read_only, recorded,
    remember, set_slots, setup, slots_of, snapshot,
};
use crate::support::fixture;

/// A laser's recorded run (its `laser-line` events) with the given flags.
fn laser_run(name: &str, extra: &[&str]) -> (crate::support::Server, PathBuf) {
    let (dir, config) = setup(name);
    let events = fixture("laser-line.events.txt.gz");
    let mut args: Vec<String> = vec![
        "--config".into(),
        config.display().to_string(),
        "--events".into(),
        events.display().to_string(),
    ];
    args.extend(extra.iter().map(ToString::to_string));
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    (crate::support::Server::start(&dir, &refs), config)
}

use std::path::PathBuf;

// ---- a machine file renamed on disk: the memory is keyed by the stem, so the new name starts without one ----------------

#[test]
fn edge_a_renamed_machine_file_does_not_inherit_the_memory_of_its_old_name() {
    let (dir, config) = setup("bc-e-rename");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    std::fs::rename(
        config.join("machines/hobby-router.toml"),
        config.join("machines/hobby-router-2.toml"),
    )
    .unwrap();
    let mut server = idle(&dir, &config);
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let reply = raw.exchange(
        json!({"t": "Open", "machine": "hobby-router-2", "recording": "3axis-lines.events.txt.gz"}),
        &["Hello"],
    );
    let hello = reply.last().unwrap();
    assert_eq!(kind(hello), "Hello", "{reply:?}");
    assert!(
        hello["config"]["tools"].is_null(),
        "the renamed machine takes no library from the old name's file: {hello}"
    );
}

// ---- two memory files with one stem in different folders --------------------------------------------------------------

#[test]
fn edge_a_stem_in_the_root_and_in_db_are_two_machines_with_two_memories() {
    let (dir, config) = setup("bc-e-stem");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    remember(&config, "db/hobby-router.toml", &memory_of("probe-tools"));
    let mut server = idle(&dir, &config);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert_eq!(
        hello["available"]["machine_tools"],
        json!([
            {"machine": "db:hobby-router", "tools": "probe-tools"},
            {"machine": "hobby-router", "tools": "hobby-tools"},
        ]),
        "{hello}"
    );
    drop(server);
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert_eq!(hello["config"]["tools"], json!("hobby-tools"), "{hello}");
}

// ---- a remembered library deleted or broken ---------------------------------------------------------------------------

#[test]
fn edge_a_remembered_library_deleted_after_it_was_remembered_is_a_warning() {
    let (dir, config) = setup("bc-e-deleted");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    std::fs::remove_file(config.join("tools/hobby-tools.toml")).unwrap();
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert!(hello["library"].is_null(), "{hello}");
    assert!(
        hello["warnings"]
            .to_string()
            .contains("remembered_tools_missing"),
        "{hello}"
    );
    let rest = raw.quiet(Duration::from_millis(300));
    assert!(rest.iter().all(|m| kind(m) != "Error"), "{rest:?}");
}

#[test]
fn edge_a_remembered_library_that_is_broken_does_not_stop_the_machine() {
    let (dir, config) = setup("bc-e-broken");
    std::fs::write(
        config.join("tools/broken-lib.toml"),
        "format_version = 1\nname = \"x\n",
    )
    .unwrap();
    remember(&config, "hobby-router.toml", &memory_of("broken-lib"));
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let hello = raw.until("Hello");
    assert_eq!(kind(&hello), "Hello", "{hello}");
    assert!(
        hello["library"].is_null() || hello["config"]["tools"].is_null(),
        "a broken remembered library is not used: {hello}"
    );
    assert!(
        !hello["warnings"].to_string().is_empty() && hello["warnings"] != json!([]),
        "a warning names the broken library: {hello}"
    );
}

// ---- a laser: no tools and no file ----------------------------------------------------------------------------------

#[test]
fn edge_a_laser_has_no_machine_tools_and_use_tools_is_unsupported() {
    let (mut server, config) = laser_run("bc-e-laser", &["--machine", "diode-laser-10w"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert!(hello["machine_tools"].is_null(), "{hello}");
    let reply = raw.exchange(json!({"t": "UseTools"}), &["MachineTools"]);
    let error = reply.last().unwrap();
    assert_eq!(kind(error), "Error", "{reply:?}");
    assert_eq!(error["code"], json!("unsupported"), "{error}");
    assert!(
        error["text"]
            .as_str()
            .unwrap()
            .contains("a laser has no tools"),
        "{error}"
    );
    assert!(
        !config.join("machine-tools").exists(),
        "a laser writes no memory file"
    );
}

#[test]
fn edge_a_hand_placed_laser_memory_file_is_ignored_by_the_server() {
    let (server, config) = laser_run("bc-e-laser-file", &["--machine", "diode-laser-10w"]);
    remember(&config, "diode-laser-10w.toml", &memory_of("hobby-tools"));
    drop(server);
    let dir2 = crate::support::scratch("bc-e-laser-file-2");
    let config2 = config.clone();
    let mut server = crate::support::Server::start(
        &dir2,
        &[
            "--config",
            &config2.display().to_string(),
            "--events",
            &fixture("laser-line.events.txt.gz").display().to_string(),
            "--machine",
            "diode-laser-10w",
        ],
    );
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert!(hello["machine_tools"].is_null(), "{hello}");
    assert!(
        hello["config"]["tools"].is_null(),
        "a laser takes no library from a file: {hello}"
    );
}

// ---- the config folder read-only ----------------------------------------------------------------------------------------

#[test]
fn edge_forget_in_a_read_only_memory_folder_answers_error_save_and_keeps_the_file() {
    let (dir, config) = setup("bc-e-ro-forget");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    let before = snapshot(&config);
    let _guard = read_only(&config.join("machine-tools"));
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let reply = raw.exchange(json!({"t": "ForgetTools"}), &["MachineTools"]);
    let error = reply.last().unwrap();
    assert_eq!(error["code"], json!("save"), "{reply:?}");
    assert!(config.join("machine-tools/hobby-router.toml").is_file());
    drop(server);
    assert_eq!(
        snapshot(&config),
        before,
        "a refused ForgetTools writes nothing"
    );
}

#[test]
fn edge_save_tools_with_a_name_that_leaves_the_folder_writes_nothing() {
    let (dir, config) = setup("bc-e-name");
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let before = snapshot(&config);
    let reply = raw.exchange(
        json!({"t": "SaveTools", "name": "../escape", "replace": false, "use_for_machine": true}),
        &["MachineTools", "Library"],
    );
    let error = reply.last().unwrap();
    assert_eq!(error["code"], json!("save"), "{reply:?}");
    drop(server);
    assert_eq!(
        snapshot(&config),
        before,
        "nothing is written for a name outside the rule"
    );
    assert!(!dir.join("escape.toml").exists());
}

#[test]
fn edge_save_tools_onto_an_existing_file_without_replace_writes_no_memory() {
    let (dir, config) = setup("bc-e-exists");
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let reply = raw.exchange(
        json!({"t": "SaveTools", "name": "hobby-tools", "replace": false, "use_for_machine": true}),
        &["MachineTools", "Library"],
    );
    let error = reply.last().unwrap();
    assert_eq!(error["code"], json!("save"), "{reply:?}");
    assert!(
        error["text"].as_str().unwrap().contains("the file exists"),
        "{error}"
    );
    assert!(
        !config.join("machine-tools/hobby-router.toml").exists(),
        "no memory for a refused save"
    );
}

// ---- a manual machine in the slot editor and slot edge values ------------------------------------------------------------

#[test]
fn edge_set_slots_on_a_manual_machine_is_refused_as_tools() {
    let (dir, config) = setup("bc-e-manual");
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let reply = raw.exchange(set_slots(&[(1, 2)]), &["Hello"]);
    let error = reply.last().unwrap();
    assert_eq!(error["code"], json!("tools"), "{reply:?}");
}

#[test]
fn edge_set_slots_with_slot_zero_is_refused_naming_it() {
    let (_server, mut raw, _hello, _config) = atc_run("bc-e-zero", &[]);
    let reply = raw.exchange(set_slots(&[(0, 1)]), &["Hello"]);
    let error = reply.last().unwrap();
    assert_eq!(error["code"], json!("tools"), "{reply:?}");
    assert!(error["text"].as_str().unwrap().contains('0'), "{error}");
}

#[test]
fn edge_a_memory_tool_the_library_lacks_is_kept_and_warned() {
    let (dir, config) = setup("bc-e-lacks");
    remember(
        &config,
        "atc-router.toml",
        &format!(
            "{}\n[[slot]]\nslot = 2\ntool = 98\n",
            memory_of("atc-tools").trim_end()
        ),
    );
    let mut server = recorded(&dir, &config, &["--machine", "atc-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert!(
        hello["warnings"].to_string().contains("unknown_slot_tool"),
        "{hello}"
    );
    let mut expected = atc_machine_slots();
    expected[1] = (2, 98);
    assert_eq!(slots_of(&hello), expected, "{hello}");
}

#[test]
fn edge_a_slot_put_back_to_the_machine_files_tool_leaves_no_slot_entry() {
    let (dir, config) = setup("bc-e-back");
    remember(
        &config,
        "atc-router.toml",
        &format!(
            "{}\n[[slot]]\nslot = 3\ntool = 5\n",
            memory_of("atc-tools").trim_end()
        ),
    );
    let mut server = recorded(&dir, &config, &["--machine", "atc-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert_eq!(slots_of(&hello)[2], (3, 5), "{hello}");
    // The machine file has T3 in slot 3: the assignment that puts it back is an edit to the file's value.
    let _ = raw.exchange(set_slots(&atc_machine_slots()), &["Hello", "Error"]);
    let used = raw.exchange(json!({"t": "UseTools"}), &["MachineTools", "Error"]);
    let reply = used.last().unwrap();
    assert_eq!(kind(reply), "MachineTools", "{used:?}");
    let text = std::fs::read_to_string(config.join("machine-tools/atc-router.toml")).unwrap();
    let memory = parse_machine_tools("written", &text).unwrap();
    assert!(
        memory.slots.is_empty(),
        "the file's own tool needs no entry: {text}"
    );
    assert!(of(&used, "Error").is_empty(), "{used:?}");
}
