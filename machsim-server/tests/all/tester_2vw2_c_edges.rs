//! Tester's edge tests of spec 2vw2 part C for `machsim-server`: a missing or unreadable file, an empty file, an unknown key,
//! a kthx scenario without the new keys, flag against file, `--scenario` with `--events`, a non-loopback address without the
//! key, `--print-scenario` with no file, saving into a folder that does not exist, and a catalog machine in the file.
//! Written from the specification and the acceptance tests of this part, black box.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use machsim_core::config::parse_scenario;
use serde_json::json;

use super::acceptance_2vw2_c::{config_dir, copy_config, flags, print, refs, run, start, write};
use super::support::{fixture, root, scratch};

/// `<file>:<line>:<column>: ` in `message`, the file given as a path that ends with `file`, for some numbers.
fn has_position(message: &str, file: &str) -> bool {
    let Some((_, rest)) = message.split_once(&format!("{file}:")) else {
        return false;
    };
    let mut parts = rest.splitn(3, ':');
    let line = parts.next().and_then(|p| p.parse::<usize>().ok());
    let column = parts.next().and_then(|p| p.parse::<usize>().ok());
    line.is_some()
        && column.is_some()
        && parts.next().is_some_and(|message| message.starts_with(' '))
}

/// The example file of the Scope, as text.
fn example_text() -> String {
    fs::read_to_string(fixture("scenarios/sender.toml")).unwrap()
}

#[test]
fn e01_a_missing_file_is_refused_by_name_and_binds_nothing() {
    let dir = scratch("c2c-e01");
    let missing = dir.join("nope.toml");
    let out = run(&dir, "m", &["--scenario", missing.to_str().unwrap()]);
    assert!(!out.status.success(), "a missing file was accepted");
    assert!(out.stderr.contains("nope.toml"), "stderr {:?}", out.stderr);
    assert!(!out.socket.exists(), "a socket was bound");
}

#[test]
fn e02_an_unreadable_file_is_refused_by_name() {
    let dir = scratch("c2c-e02");
    let file = write(&dir.join("locked.toml"), &example_text());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&file).is_ok() {
        // Running as root: permissions do not stop the read, so there is nothing to test here.
        eprintln!("skipped: the file is readable despite mode 000");
        return;
    }
    let out = run(&dir, "u", &["--scenario", file.to_str().unwrap()]);
    assert!(!out.status.success(), "an unreadable file was accepted");
    assert!(
        out.stderr.contains("locked.toml"),
        "stderr {:?}",
        out.stderr
    );
}

#[test]
fn e03_an_empty_file_is_an_empty_setup_or_an_error_at_a_position() {
    let dir = scratch("c2c-e03");
    let file = write(&dir.join("empty.toml"), "");
    let out = run(
        &dir,
        "e",
        &["--scenario", file.to_str().unwrap(), "--print-scenario"],
    );
    if out.status.success() {
        parse_scenario("printed.toml", &out.stdout).unwrap();
    } else {
        assert!(
            has_position(&out.stderr, "empty.toml"),
            "an error without a position: {:?}",
            out.stderr
        );
    }
}

#[test]
fn e04_an_unknown_key_is_named_at_its_line_and_column() {
    let dir = scratch("c2c-e04");
    let file = write(
        &dir.join("unknown.toml"),
        &format!(
            "format_version = 1\nvolume = 3\n{}",
            example_text().trim_start_matches("format_version = 1\n")
        ),
    );
    let out = run(
        &dir,
        "u",
        &["--scenario", file.to_str().unwrap(), "--print-scenario"],
    );
    assert!(!out.status.success(), "an unknown key was accepted");
    assert!(
        has_position(&out.stderr, "unknown.toml")
            && out
                .stderr
                .contains("unknown.toml:2:1: unknown key `volume`"),
        "stderr {:?}",
        out.stderr
    );
}

#[test]
fn e05_a_kthx_scenario_without_the_new_keys_prints_with_the_defaults() {
    let dir = scratch("c2c-e05");
    let file = fixture("scenarios/settings.toml");
    let config = config_dir();
    let config = config.to_str().unwrap();
    let out = print(
        &dir,
        "k",
        &["--scenario", file.to_str().unwrap(), "--config", config],
    );
    parse_scenario("printed.toml", &out).unwrap();
    assert!(out.contains("job = \"probe-demo\""), "{out}");
    assert!(
        out.contains("settings = [\"$110=5000\", \"$111=4000\", \"$112=3000\"]"),
        "{out}"
    );
    assert!(out.contains("controller = \"grblhal\""), "{out}");
    assert!(!out.contains("[sender]"), "{out}");
}

#[test]
fn e06_a_flag_replaces_the_files_value_it_names() {
    let dir = scratch("c2c-e06");
    let file = fixture("scenarios/sender.toml");
    let out = print(
        &dir,
        "f",
        &[
            "--scenario",
            file.to_str().unwrap(),
            "--controller",
            "fluidnc",
            "--speed",
            "0",
        ],
    );
    assert!(out.contains("controller = \"fluidnc\""), "{out}");
    assert!(!out.contains("controller = \"grblhal\""), "{out}");
}

#[test]
fn e07_a_scenario_with_events_takes_the_recording_and_drops_the_sender() {
    let dir = scratch("c2c-e07");
    let file = fixture("scenarios/sender.toml");
    let events = fs::canonicalize(fixture("3axis-lines.events.txt.gz")).unwrap();
    let out = print(
        &dir,
        "e",
        &[
            "--scenario",
            file.to_str().unwrap(),
            "--events",
            events.to_str().unwrap(),
        ],
    );
    assert!(out.contains(events.to_str().unwrap()), "{out}");
    assert!(out.contains("recording = "), "{out}");
    assert!(!out.contains("[sender]"), "{out}");
}

#[test]
fn e08_a_non_loopback_address_without_the_key_is_refused_and_with_it_printed() {
    let dir = scratch("c2c-e08");
    let config = config_dir();
    let body = |open: &str| {
        format!(
            "format_version = 1\nconfig = \"{}\"\nmachine = \"probe-router\"\n\n[sender]\ntcp = \"0.0.0.0:0\"\npty = false\nopen_to_network = {open}\n",
            config.display()
        )
    };
    let refused = write(&dir.join("refused.toml"), &body("false"));
    let out = run(&dir, "r", &["--scenario", refused.to_str().unwrap()]);
    assert!(!out.status.success(), "a non-loopback address was accepted");
    assert!(
        out.stderr.contains("is not a loopback address")
            && (out.stderr.contains("--open-to-network") || out.stderr.contains("open_to_network")),
        "stderr {:?}",
        out.stderr
    );
    let allowed = write(&dir.join("allowed.toml"), &body("true"));
    let text = print(&dir, "a", &["--scenario", allowed.to_str().unwrap()]);
    assert!(text.contains("open_to_network = true"), "{text}");
}

#[test]
fn e09_print_scenario_with_no_file_prints_the_flags_and_bare_prints_defaults() {
    let dir = scratch("c2c-e09");
    let config = config_dir();
    let config = config.to_str().unwrap();
    let text = print(
        &dir,
        "f",
        &[
            "--config",
            config,
            "--machine",
            "probe-router",
            "--tools",
            "probe-tools",
            "--material",
            "pine-probe",
        ],
    );
    parse_scenario("printed.toml", &text).unwrap();
    let bare = run(&dir, "b", &["--print-scenario"]);
    assert!(
        bare.status.success(),
        "bare --print-scenario: {}",
        bare.stderr
    );
    parse_scenario("bare.toml", &bare.stdout).unwrap();
}

#[test]
fn e10_saving_into_a_folder_that_does_not_exist_creates_it_and_answers_setup_saved() {
    let dir = scratch("c2c-e10");
    let config = copy_config(&dir);
    drop(fs::remove_dir_all(config.join("scenarios")));
    assert!(!config.join("scenarios").exists());
    let fl = flags(&config);
    let printed = print(&dir, "p", &refs(&fl));
    let srv = start(&dir, "s", &refs(&fl));
    srv.tcp();
    let mut stream = srv.stream();
    stream.hello();
    stream.send_raw(r#"{"t":"SaveSetup","name":"longmill-sender"}"#);
    let saved = stream
        .find(Duration::from_secs(20), |v| v["t"] == "SetupSaved")
        .unwrap_or_else(|| panic!("no SetupSaved; stderr {}", srv.stderr_text()));
    let path = PathBuf::from(saved["path"].as_str().unwrap());
    assert_eq!(fs::read_to_string(&path).unwrap(), printed);
}

#[test]
fn e11_a_catalog_machine_in_the_file_is_printed_and_starts_a_sender() {
    let dir = scratch("c2c-e11");
    let config = config_dir();
    let file = write(
        &dir.join("catalog.toml"),
        &format!(
            "format_version = 1\nconfig = \"{}\"\nmachine = \"db:sienci-longmill-mk2-30x30\"\n\n[sender]\ntcp = \"127.0.0.1:0\"\n",
            config.display()
        ),
    );
    let text = print(&dir, "p", &["--scenario", file.to_str().unwrap()]);
    assert!(
        text.contains("machine = \"db:sienci-longmill-mk2-30x30\""),
        "{text}"
    );
    let srv = start(&dir, "s", &["--scenario", file.to_str().unwrap()]);
    assert!(srv.tcp().starts_with("127.0.0.1:"));
    let mut stream = srv.stream();
    let hello = stream.hello();
    assert_eq!(hello["t"], json!("Hello"));
    assert!(
        hello["sender"]["tcp"]
            .as_str()
            .unwrap()
            .starts_with("127.0.0.1:")
    );
}

#[test]
fn e12_the_repository_fixture_with_its_own_config_folder_round_trips_through_print() {
    let dir = scratch("c2c-e12");
    let file = fixture("scenarios/sender.toml");
    let first = print(&dir, "a", &["--scenario", file.to_str().unwrap()]);
    let printed = write(&dir.join("printed.toml"), &first);
    let second = print(&dir, "b", &["--scenario", printed.to_str().unwrap()]);
    assert_eq!(second, first);
    assert!(Path::new(&root()).exists());
}
