//! Review findings of spec a9j7 parts B and C, each first as the failing scenario the review named: a new library on a machine
//! with a memory, a broken remembered library on `Open` and `Configure`, an assignment dropped by a job of another machine, the
//! warning of a machine change that falls back, and the machines the memory listing and the setup agree on.

#![allow(clippy::unwrap_used, clippy::too_many_lines)]

use serde_json::json;

use super::acceptance_a9j7_bc::{
    atc_machine_slots, connect, hello_of, idle, kind, memory_of, recorded, remember, set_slots,
    setup, slots_of,
};

fn open(machine: &str) -> serde_json::Value {
    json!({"t": "Open", "machine": machine, "recording": "3axis-lines.events.txt.gz"})
}

#[test]
fn new_tools_on_a_machine_with_a_memory_names_no_library() {
    let (dir, config) = setup("bc-r-new");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert_eq!(hello["library"]["name"], json!("hobby-tools"), "{hello}");
    let reply = raw.exchange(json!({"t": "NewTools"}), &["Hello", "Error"]);
    let hello = reply.last().unwrap();
    assert_eq!(kind(hello), "Hello", "{reply:?}");
    // Criterion 7: the new library has no name, so Save is Save as and the remembered file is not overwritten.
    assert!(hello["library"]["name"].is_null(), "{hello}");
    assert_eq!(hello["library"]["dirty"], json!(true), "{hello}");
    assert!(hello["config"]["tools"].is_null(), "{hello}");
}

#[test]
fn new_tools_after_a_tools_flag_on_a_machine_with_a_memory_names_no_library() {
    let (dir, config) = setup("bc-r-new-flag");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "probe-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let reply = raw.exchange(json!({"t": "NewTools"}), &["Hello", "Error"]);
    let hello = reply.last().unwrap();
    assert!(hello["library"]["name"].is_null(), "{hello}");
    assert!(hello["config"]["tools"].is_null(), "{hello}");
}

fn broken_library(config: &std::path::Path) {
    std::fs::write(
        config.join("tools/broken-lib.toml"),
        "format_version = 1\nname = \"x\n",
    )
    .unwrap();
    remember(config, "hobby-router.toml", &memory_of("broken-lib"));
}

#[test]
fn a_broken_remembered_library_does_not_stop_open_or_configure() {
    let (dir, config) = setup("bc-r-broken-open");
    broken_library(&config);
    let mut server = idle(&dir, &config);
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let reply = raw.exchange(open("hobby-router"), &["Hello", "Error"]);
    let hello = reply.last().unwrap();
    assert_eq!(kind(hello), "Hello", "{reply:?}");
    assert!(hello["config"]["tools"].is_null(), "{hello}");
    assert!(
        hello["warnings"]
            .to_string()
            .contains("remembered_tools_missing"),
        "{hello}"
    );
    let reply = raw.exchange(
        json!({"t": "Configure", "machine": "hobby-router"}),
        &["Hello", "Error"],
    );
    assert_eq!(kind(reply.last().unwrap()), "Hello", "{reply:?}");
}

#[test]
fn a_flag_wins_over_a_broken_remembered_library() {
    let (dir, config) = setup("bc-r-broken-flag");
    broken_library(&config);
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    // The flag wins over the broken memory, which still warns.
    assert_eq!(hello["config"]["tools"], json!("hobby-tools"), "{hello}");
}

#[test]
fn a_job_of_another_machine_drops_the_unsaved_assignment() {
    let (dir, config) = setup("bc-r-slots-job");
    std::fs::copy(
        config.join("machines/atc-router.toml"),
        config.join("machines/atc-router-2.toml"),
    )
    .unwrap();
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "atc-router", "--tools", "atc-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let mut pairs = atc_machine_slots();
    pairs[2] = (3, 5);
    let reply = raw.exchange(set_slots(&pairs), &["Hello", "Error"]);
    let hello = reply.last().unwrap();
    assert_eq!(
        hello["machine_tools"]["slots_dirty"],
        json!(true),
        "{hello}"
    );
    let mut values = hello["job"]["values"].clone();
    values["machine"] = json!("atc-router-2");
    let reply = raw.exchange(json!({"t": "SetJob", "job": values}), &["Hello", "Error"]);
    let hello = reply.last().unwrap();
    assert_eq!(kind(hello), "Hello", "{reply:?}");
    assert_eq!(hello["config"]["machine"], json!("atc-router-2"), "{hello}");
    // Criterion 38: another machine's magazine is the machine file's, not the old machine's unsaved assignment.
    assert_eq!(
        hello["machine_tools"]["slots_dirty"],
        json!(false),
        "{hello}"
    );
    assert_eq!(slots_of(hello), atc_machine_slots(), "{hello}");
}

#[test]
fn a_machine_change_that_falls_back_warns_that_the_memory_is_not_used() {
    let (dir, config) = setup("bc-r-fallback");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    remember(&config, "atc-router.toml", &memory_of("gone"));
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert_eq!(hello["config"]["tools"], json!("hobby-tools"), "{hello}");
    let reply = raw.exchange(open("atc-router"), &["Hello", "Error"]);
    let hello = reply.last().unwrap();
    assert_eq!(kind(hello), "Hello", "{reply:?}");
    assert_eq!(hello["config"]["tools"], json!("hobby-tools"), "{hello}");
    assert!(
        hello["warnings"]
            .to_string()
            .contains("remembered_tools_missing"),
        "{hello}"
    );
}

#[test]
fn the_listing_leaves_out_a_laser_and_a_name_that_is_no_plain_file_name() {
    let (dir, config) = setup("bc-r-listing");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    remember(&config, "diode-laser-10w.toml", &memory_of("hobby-tools"));
    std::fs::copy(
        config.join("machines/hobby-router.toml"),
        config.join("machines/fräse.toml"),
    )
    .unwrap();
    remember(&config, "fräse.toml", &memory_of("hobby-tools"));
    let mut server = idle(&dir, &config);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert_eq!(
        hello["available"]["machine_tools"],
        json!([{"machine": "hobby-router", "tools": "hobby-tools"}]),
        "{hello}"
    );
}

#[test]
fn use_tools_on_a_mill_with_an_unusable_file_name_says_so_and_not_laser() {
    let (dir, config) = setup("bc-r-name");
    std::fs::copy(
        config.join("machines/hobby-router.toml"),
        config.join("machines/fräse.toml"),
    )
    .unwrap();
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "fräse", "--tools", "hobby-tools"],
    );
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert!(hello["machine_tools"].is_null(), "{hello}");
    let reply = raw.exchange(json!({"t": "UseTools"}), &["MachineTools", "Error"]);
    let error = reply.last().unwrap();
    assert_eq!(kind(error), "Error", "{reply:?}");
    assert!(
        !error["text"].as_str().unwrap().contains("laser"),
        "{error}"
    );
    assert!(
        error["text"].as_str().unwrap().contains("file name"),
        "{error}"
    );
}

#[test]
fn the_machine_tools_info_says_where_the_library_comes_from() {
    let (dir, config) = setup("bc-r-from");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert_eq!(
        hello["machine_tools"]["tools_from"],
        json!("memory"),
        "{hello}"
    );
    drop(server);
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "probe-tools"],
    );
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert_eq!(
        hello["machine_tools"]["tools_from"],
        json!("flag"),
        "{hello}"
    );
}
