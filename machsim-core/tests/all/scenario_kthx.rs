//! Spec kthx part A, criteria 1 and 2 in the core: the scenario file and its error fixtures, positions written by hand.

use machsim_core::config::{ConfigError, Scenario, parse_scenario};

use crate::support::fixture_dir;

fn read(name: &str) -> Result<Scenario, ConfigError> {
    let path = fixture_dir().join("scenarios").join(name);
    parse_scenario(name, &std::fs::read_to_string(path).unwrap())
}

/// The error of a fixture as the one line the command prints.
fn error_of(name: &str) -> String {
    read(name).unwrap_err().to_string()
}

#[test]
fn c01_the_settings_scenario_names_a_job_and_three_settings_in_order() {
    let scenario = read("settings.toml").unwrap();
    assert_eq!(
        scenario.job.as_ref().map(|j| j.0.as_str()),
        Some("probe-demo")
    );
    let lines: Vec<&str> = scenario.settings.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(lines, ["$110=5000", "$111=4000", "$112=3000"]);
}

#[test]
fn c02_an_unknown_key_is_named_at_its_line() {
    let line = error_of("bad-unknown-key.toml");
    assert!(
        line.starts_with("bad-unknown-key.toml:4:1: unknown key `volume`"),
        "{line}"
    );
}

#[test]
fn c02_another_format_version_is_named_at_its_value() {
    let line = error_of("bad-format-version.toml");
    assert!(
        line.starts_with("bad-format-version.toml:1:18: `format_version` 2 is not supported"),
        "{line}"
    );
}

#[test]
fn c02_a_setting_that_is_not_a_dollar_line_is_named_at_its_element() {
    let line = error_of("bad-setting-form.toml");
    assert_eq!(
        line,
        "bad-setting-form.toml:3:13: `settings[0]` \"G0 X1\" is not of the form $<n>=<value>"
    );
}

#[test]
fn c02_a_setting_without_equals_is_named_at_its_element() {
    let line = error_of("bad-setting-no-equals.toml");
    assert_eq!(
        line,
        "bad-setting-no-equals.toml:3:26: `settings[1]` \"$5\" is not of the form $<n>=<value>"
    );
}

#[test]
fn c02_a_number_used_twice_is_named_at_the_second_element() {
    let line = error_of("bad-setting-duplicate.toml");
    assert_eq!(
        line,
        "bad-setting-duplicate.toml:3:39: `settings[2]` sets `$110` twice; every number once"
    );
}

#[test]
fn c02_a_job_that_is_not_a_string_is_named_at_its_value() {
    let line = error_of("bad-job-type.toml");
    assert_eq!(
        line,
        "bad-job-type.toml:3:7: `job` must be a string, a job name"
    );
}

#[test]
fn c02_a_fault_table_is_read_since_part_b() {
    // Part A said "unknown key `fault`" (2026-12-25 dated note: part B reads the table).
    let scenario = read("fault-error-3.toml").unwrap();
    assert_eq!(scenario.faults.len(), 1);
    assert_eq!(scenario.faults[0].id, "fault-0");
}

#[test]
fn c02_a_number_above_65535_and_a_value_with_a_line_break_are_errors() {
    let big = parse_scenario("s.toml", "format_version = 1\nsettings = [\"$70000=1\"]\n");
    assert!(big.unwrap_err().to_string().contains("0 to 65535"));
    let broken = parse_scenario(
        "s.toml",
        "format_version = 1\nsettings = [\"$110=5\\n6\"]\n",
    );
    assert!(broken.unwrap_err().to_string().contains("one line"));
    let empty = parse_scenario("s.toml", "format_version = 1\nsettings = [\"$110=\"]\n");
    assert!(empty.unwrap_err().to_string().contains("non-empty"));
}

/// The error of a scenario text as the one line the command prints.
fn error_in(text: &str) -> String {
    parse_scenario("s.toml", text).unwrap_err().to_string()
}

#[test]
fn c02_an_element_of_another_type_is_named_at_its_own_first_character() {
    assert_eq!(
        error_in("format_version = 1\nsettings = [\"$110=5000\",\n  5,\n  \"$110=4000\"]\n"),
        "s.toml:3:3: `settings[1]` must be a string like \"$110=5000\""
    );
    assert_eq!(
        error_in("format_version = 1\nsettings = [\"$110=5000\", 5]\n"),
        "s.toml:2:26: `settings[1]` must be a string like \"$110=5000\""
    );
    assert_eq!(
        error_in("format_version = 1\nsettings = [5]\n"),
        "s.toml:2:13: `settings[0]` must be a string like \"$110=5000\""
    );
}

#[test]
fn c02_commas_in_strings_comments_and_nested_arrays_separate_nothing() {
    let text = "format_version = 1\nsettings = [ # one, two\n  \"\"\"$110=5,\n\"\"\", [1, 2], \"$5=1,\", \"x\"]\n";
    assert_eq!(
        error_in(text),
        "s.toml:3:3: `settings[0]` \"$110=5,\\n\" the value must be non-empty, printable, on one line"
            .replace("\"$110=5,\\n\" the", "\"$110=5,\\n\": the")
    );
    let text = "format_version = 1\nsettings = [\"$1=1\", [1, 2], \"$5=1,\", \"x\"]\n";
    assert_eq!(
        error_in(text),
        "s.toml:2:21: `settings[1]` must be a string like \"$110=5000\""
    );
    let text = "format_version = 1\nsettings = [\"$1=1\", \"$2=2,\", \"\"\"a\nb\"\"\", \"x\"]\n";
    assert_eq!(
        error_in(text),
        "s.toml:2:30: `settings[2]` \"a\\nb\" is not of the form $<n>=<value>"
    );
}

#[test]
fn c02_a_message_with_a_line_break_in_the_setting_stays_on_one_line() {
    let message = error_in("format_version = 1\nsettings = [\"$110=5\\n\"]\n");
    assert!(!message.contains('\n'), "{message:?}");
}
