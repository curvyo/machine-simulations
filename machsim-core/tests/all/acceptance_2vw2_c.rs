//! Acceptance tests of spec 2vw2 part C in the core (criterion 33): the scenario keys of the sender setup parse, and every
//! error names the file, line and column. Written from the specification before the implementation was read.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use machsim_core::config::parse_scenario;

use crate::support::fixture_dir;

/// The message of a scenario text that must not parse, as the one line the command prints.
fn error_of(text: &str) -> String {
    parse_scenario("s.toml", text).unwrap_err().to_string()
}

/// The message starts with `s.toml:<line>:<column>: `.
fn at(message: &str, line: usize, column: usize) -> bool {
    message.starts_with(&format!("s.toml:{line}:{column}: "))
}

/// The message starts with `<file>:<line>:<column>: ` for some numbers.
fn has_position(message: &str, file: &str) -> bool {
    let Some(rest) = message.strip_prefix(file).and_then(|r| r.strip_prefix(':')) else {
        return false;
    };
    let mut parts = rest.splitn(3, ':');
    let line = parts.next().and_then(|p| p.parse::<usize>().ok());
    let column = parts.next().and_then(|p| p.parse::<usize>().ok());
    line.is_some()
        && column.is_some()
        && parts.next().is_some_and(|message| message.starts_with(' '))
}

#[test]
fn c33_the_example_file_of_the_scope_parses() {
    let text =
        std::fs::read_to_string(fixture_dir().join("scenarios").join("sender.toml")).unwrap();
    parse_scenario("sender.toml", &text).unwrap();
}

#[test]
fn c33_the_example_of_the_specification_parses_with_a_catalog_machine() {
    let text = "format_version = 1\nconfig = \"..\"\nmachine = \"db:sienci-longmill-mk2-30x30\"\ntools = \"probe-tools\"\nmaterial = \"pine\"\njob = \"probe-demo\"\ncontroller = \"grblhal\"\nspeed = 1.0\nsettings = [\"$110=5000\"]\n\n[sender]\ntcp = \"127.0.0.1:5000\"\npty = true\nopen_to_network = false\n";
    parse_scenario("s.toml", text).unwrap();
}

#[test]
fn c33_a_sender_table_alone_parses() {
    parse_scenario("s.toml", "format_version = 1\n[sender]\npty = true\n").unwrap();
}

#[test]
fn c33_an_unknown_key_is_an_error_at_its_line_and_column() {
    let message = error_of("format_version = 1\nmachine = \"probe-router\"\nvolume = 3\n");
    assert!(
        at(&message, 3, 1) && message.contains("volume"),
        "{message}"
    );
}

#[test]
fn c33_a_wrong_type_is_an_error_at_its_value() {
    let message = error_of("format_version = 1\nspeed = \"fast\"\n");
    assert!(at(&message, 2, 9), "{message}");
}

#[test]
fn c33_a_negative_speed_is_an_error_at_its_value() {
    let message = error_of("format_version = 1\nspeed = -1.0\n");
    assert!(at(&message, 2, 9), "{message}");
}

#[test]
fn c33_an_unknown_controller_is_an_error_at_its_value() {
    let message = error_of("format_version = 1\ncontroller = \"mach4\"\n");
    assert!(at(&message, 2, 14), "{message}");
}

#[test]
fn c33_a_program_and_a_sender_table_together_are_an_error() {
    let message =
        error_of("format_version = 1\nprogram = \"plate-at-job.nc\"\n\n[sender]\npty = true\n");
    assert!(has_position(&message, "s.toml"), "{message}");
}

#[test]
fn c33_tcp_outside_the_sender_table_is_an_error() {
    let message = error_of("format_version = 1\ntcp = \"127.0.0.1:0\"\n");
    assert!(
        has_position(&message, "s.toml") && message.contains("tcp"),
        "{message}"
    );
}

#[test]
fn c33_kthx_settings_scenario_still_parses() {
    let text =
        std::fs::read_to_string(fixture_dir().join("scenarios").join("settings.toml")).unwrap();
    parse_scenario("settings.toml", &text).unwrap();
}
