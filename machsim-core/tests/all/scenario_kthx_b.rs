//! Spec kthx part B, criterion 21 in the core: the `[[fault]]` tables and their error fixtures, positions written by
//! hand. Criterion numbers in the test names are the spec's.

use machsim_core::config::{ConfigError, Scenario, parse_scenario, parse_server_scenario};
use machsim_core::fault::{FaultKind, Garble, Trigger};

use crate::support::fixture_dir;

fn text(name: &str) -> String {
    std::fs::read_to_string(fixture_dir().join("scenarios").join(name)).unwrap()
}

fn read(name: &str) -> Result<Scenario, ConfigError> {
    parse_scenario(name, &text(name))
}

fn error_of(name: &str) -> String {
    read(name).unwrap_err().to_string()
}

#[test]
fn c21_a_file_with_one_fault_of_each_kind_reads_in_file_order() {
    let scenario = read("fault-all-kinds.toml").unwrap();
    let kinds: Vec<(&str, FaultKind, Trigger)> = scenario
        .faults
        .iter()
        .map(|f| (f.id.as_str(), f.kind, f.trigger))
        .collect();
    assert_eq!(
        kinds,
        [
            (
                "third-line-fails",
                FaultKind::Error { code: 3 },
                Trigger::Line(3)
            ),
            (
                "cable-drops",
                FaultKind::Drop { bytes: 4 },
                Trigger::Line(5)
            ),
            (
                "reply-flipped",
                FaultKind::Garble(Garble::Flip { byte: 0, bit: 0 }),
                Trigger::Line(2)
            ),
            (
                "fault-3",
                FaultKind::Garble(Garble::Truncate { byte: 1 }),
                Trigger::Line(7)
            ),
            ("fault-4", FaultKind::Stuck, Trigger::Line(9)),
            ("fault-5", FaultKind::Reset, Trigger::Line(11)),
        ]
    );
}

#[test]
fn c21_two_faults_on_one_line_are_named_at_the_later_line_key() {
    assert_eq!(
        error_of("bad-fault-two-on-one-line.toml"),
        "bad-fault-two-on-one-line.toml:10:8: `line` 3 is the line of fault \"fault-0\" already; one fault per line"
    );
}

#[test]
fn c21_line_zero_is_out_of_range() {
    assert_eq!(
        error_of("bad-fault-line-zero.toml"),
        "bad-fault-line-zero.toml:5:8: `line` is 0; allowed: 1 to 1000000"
    );
}

#[test]
fn c21_two_triggers_are_named_at_the_later_one() {
    assert_eq!(
        error_of("bad-fault-two-triggers.toml"),
        "bad-fault-two-triggers.toml:6:8: `time` and `line` are two triggers; a fault has exactly one"
    );
}

#[test]
fn c21_no_trigger_is_named_at_the_table() {
    let line = error_of("bad-fault-no-trigger.toml");
    assert!(
        line.starts_with("bad-fault-no-trigger.toml:3:")
            && line.ends_with("a `[[fault]]` needs one trigger: `line` (1 to 1000000)"),
        "{line}"
    );
}

#[test]
fn c21_an_unknown_kind_lists_the_known_ones() {
    assert_eq!(
        error_of("bad-fault-unknown-kind.toml"),
        "bad-fault-unknown-kind.toml:4:8: `kind` \"explode\" is not one of error, drop, garble, stuck, reset"
    );
}

#[test]
fn c21_a_garble_without_mode_is_named() {
    let line = error_of("bad-fault-garble-no-mode.toml");
    assert!(
        line.starts_with("bad-fault-garble-no-mode.toml:3:")
            && line.ends_with("kind \"garble\" needs the key `mode`, \"flip\" or \"truncate\""),
        "{line}"
    );
}

#[test]
fn c21_the_clock_triggers_and_delay_wait_for_part_d() {
    let delay = error_of("bad-fault-delay-is-part-d.toml");
    assert!(
        delay.starts_with("bad-fault-delay-is-part-d.toml:4:8: `kind` \"delay\" needs"),
        "{delay}"
    );
    let time = error_of("bad-fault-time-is-part-d.toml");
    assert!(
        time.starts_with("bad-fault-time-is-part-d.toml:5:8: the trigger `time` needs"),
        "{time}"
    );
}

#[test]
fn c21_a_key_of_another_kind_and_a_missing_key_are_named() {
    assert_eq!(
        error_of("bad-fault-foreign-key.toml"),
        "bad-fault-foreign-key.toml:6:8: `code` is a key of kind \"error\", not of kind \"drop\""
    );
    let missing = error_of("bad-fault-error-without-code.toml");
    assert!(
        missing.ends_with("kind \"error\" needs the key `code`"),
        "{missing}"
    );
}

#[test]
fn c21_an_unknown_key_in_a_fault_and_a_repeated_id_are_named() {
    let unknown = error_of("bad-fault-unknown-key.toml");
    assert!(
        unknown.starts_with("bad-fault-unknown-key.toml:6:1: unknown key `colour`"),
        "{unknown}"
    );
    assert_eq!(
        error_of("bad-fault-id-twice.toml"),
        "bad-fault-id-twice.toml:9:6: `id` \"a\" is used twice; every fault has its own"
    );
}

#[test]
fn c35_the_server_still_refuses_the_table_with_the_fault_message() {
    let line = parse_server_scenario("s.toml", &text("fault-error-3.toml"))
        .unwrap_err()
        .to_string();
    assert!(line.ends_with("faults are for machsim-ctl run"), "{line}");
}
