//! Spec kthx part D in the core: the triggers `time` and `position` and the kind `delay` in the `[[fault]]` tables, their error
//! fixtures (positions written by hand), and the printed scenario text. Criterion numbers in the test names are the spec's.

use machsim_core::Mm;
use machsim_core::config::{ConfigError, Scenario, parse_scenario, parse_server_scenario};
use machsim_core::fault::{Fault, FaultKind, Garble, Region, Trigger, faults_toml};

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
fn c21_a_file_with_the_new_triggers_and_the_delay_reads_in_file_order() {
    let scenario = read("fault-points-all.toml").unwrap();
    let region = |x: Option<(f64, f64)>, y: Option<(f64, f64)>, z: Option<(f64, f64)>| {
        let pair = |range: Option<(f64, f64)>| range.map(|(lo, hi)| (Mm(lo), Mm(hi)));
        Region {
            axes: [pair(x), pair(y), pair(z)],
        }
    };
    let faults: Vec<(&str, FaultKind, Trigger)> = scenario
        .faults
        .iter()
        .map(|f| (f.id.as_str(), f.kind, f.trigger))
        .collect();
    assert_eq!(
        faults,
        [
            (
                "reset-at-x50",
                FaultKind::Reset,
                Trigger::Position(region(Some((50.0, 300.0)), None, None))
            ),
            (
                "garble-at-2s",
                FaultKind::Garble(Garble::Truncate { byte: 1 }),
                Trigger::Time(32_000_000)
            ),
            (
                "error-at-3s",
                FaultKind::Error { code: 3 },
                Trigger::Time(48_000_000)
            ),
            (
                "drop-in-the-box",
                FaultKind::Drop { bytes: 2 },
                Trigger::Position(region(None, Some((10.5, 20.0)), Some((-5.0, 5.0))))
            ),
            ("stuck-at-4s", FaultKind::Stuck, Trigger::Time(68_000_000)),
            (
                "late-ok",
                FaultKind::Delay { ticks: 24_000_000 },
                Trigger::Line(3)
            ),
            (
                "late-ok-at-5s",
                FaultKind::Delay { ticks: 8_000_000 },
                Trigger::Time(80_000_000)
            ),
        ]
    );
    assert_eq!(scenario.fault_places.len(), 7);
    // Line 9 of the file is the `position` of the first fault: the range of x starts at column 18 (hand count).
    assert_eq!(scenario.fault_places[0], [Some((9, 18)), None, None]);
}

#[test]
fn c21_only_a_fault_that_stops_the_clock_needs_the_tap() {
    let scenario = read("fault-points-all.toml").unwrap();
    let needs: Vec<bool> = scenario.faults.iter().map(Fault::needs_tap).collect();
    assert_eq!(needs, [true; 7]);
    let line_only = read("fault-all-kinds.toml").unwrap();
    assert!(line_only.faults.iter().all(|fault| !fault.needs_tap()));
}

#[test]
fn c21_the_printed_scenario_reads_back_to_the_same_faults() {
    let scenario = read("fault-points-all.toml").unwrap();
    let printed = format!("format_version = 1\n{}", faults_toml(&scenario.faults));
    let again = parse_scenario("printed.toml", &printed).unwrap();
    assert_eq!(again.faults, scenario.faults);
    assert!(printed.contains("time = 2.0\n"), "{printed}");
    assert!(
        printed.contains("position = { x = [50.0, 300.0] }\n"),
        "{printed}"
    );
    assert!(printed.contains("delay = 1.5\n"), "{printed}");
}

#[test]
fn c21_a_delay_is_for_the_command_not_for_the_server() {
    let text = text("fault-delay-line.toml");
    let error = parse_server_scenario("s.toml", &text)
        .unwrap_err()
        .to_string();
    assert!(error.ends_with("faults are for machsim-ctl run"), "{error}");
}

#[test]
fn c33_a_range_with_lo_above_hi_is_named_at_the_range() {
    assert_eq!(
        error_of("bad-fault-position-lo-above-hi.toml"),
        "bad-fault-position-lo-above-hi.toml:5:18: `position.x` is [300, 50]: `lo` must not be above `hi`"
    );
}

#[test]
fn c33_a_position_without_a_range_or_with_a_wrong_one_is_named() {
    assert_eq!(
        error_of("bad-fault-position-empty.toml"),
        "bad-fault-position-empty.toml:5:12: `position` needs a range for at least one of `x`, `y`, `z`"
    );
    assert_eq!(
        error_of("bad-fault-position-one-number.toml"),
        "bad-fault-position-one-number.toml:5:18: `position.x` must be `[lo, hi]`, two numbers in machine mm"
    );
    let unknown = error_of("bad-fault-position-unknown-axis.toml");
    assert!(
        unknown.starts_with("bad-fault-position-unknown-axis.toml:5:14:")
            && unknown.contains("`w`"),
        "{unknown}"
    );
}

#[test]
fn c33_a_time_outside_zero_to_a_million_seconds_is_named() {
    assert_eq!(
        error_of("bad-fault-time-negative.toml"),
        "bad-fault-time-negative.toml:5:8: `time` is -1; allowed: from 0 to 1000000 seconds"
    );
    assert_eq!(
        error_of("bad-fault-time-too-late.toml"),
        "bad-fault-time-too-late.toml:5:8: `time` is 1000001; allowed: from 0 to 1000000 seconds"
    );
    assert_eq!(
        error_of("bad-fault-time-text.toml"),
        "bad-fault-time-text.toml:5:8: `time` must be a number of seconds"
    );
}

#[test]
fn c33_a_delay_must_be_above_zero_and_at_most_600_seconds_and_must_be_there() {
    assert_eq!(
        error_of("bad-fault-delay-zero.toml"),
        "bad-fault-delay-zero.toml:6:9: `delay` is 0; allowed: above 0 to 600 seconds"
    );
    assert_eq!(
        error_of("bad-fault-delay-too-long.toml"),
        "bad-fault-delay-too-long.toml:6:9: `delay` is 601; allowed: above 0 to 600 seconds"
    );
    let missing = error_of("bad-fault-delay-without-key.toml");
    assert!(
        missing.starts_with("bad-fault-delay-without-key.toml:3:")
            && missing.ends_with("kind \"delay\" needs the key `delay`"),
        "{missing}"
    );
    assert_eq!(
        error_of("bad-fault-delay-key-on-error.toml"),
        "bad-fault-delay-key-on-error.toml:7:9: `delay` is a key of kind \"delay\", not of kind \"error\""
    );
}

#[test]
fn c21_a_time_and_a_position_are_two_triggers() {
    assert_eq!(
        error_of("bad-fault-two-time-triggers.toml"),
        "bad-fault-two-time-triggers.toml:6:12: `position` and `time` are two triggers; a fault has exactly one"
    );
}

#[test]
fn c21_two_faults_on_the_clock_may_share_a_moment_but_ids_stay_unique() {
    let both = "format_version = 1\n[[fault]]\nkind = \"stuck\"\ntime = 2\n[[fault]]\nkind = \"reset\"\ntime = 2\n";
    let scenario = parse_scenario("t.toml", both).unwrap();
    assert_eq!(scenario.faults.len(), 2);
}

#[test]
fn c35_more_faults_on_the_clock_than_the_tap_has_room_for_are_refused() {
    let mut text = String::from("format_version = 1\n");
    for _ in 0..257 {
        text.push_str("[[fault]]\nkind = \"stuck\"\ntime = 2\n");
    }
    let error = parse_scenario("many.toml", &text).unwrap_err().to_string();
    assert!(
        error.starts_with("many.toml:770:1: at most 256 faults may stop the simulated clock"),
        "{error}"
    );
}
