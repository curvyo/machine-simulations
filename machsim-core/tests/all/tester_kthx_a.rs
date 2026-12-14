//! Black-box checks of spec kthx Part A, criterion 14: the event file's `A` (alarm) and `F` (fault point) lines parse as
//! events of their own, and a file without them parses as before. The variant names are checked through their `Debug`
//! output, the one interface this test may use without the implementation. Written from the specification.
//! Not covered here: "applying them changes no position" and "rebasing moves them like M and C" need the state and
//! rebasing interfaces, which this test does not read; the machsim-ctl tests cover the dump's alarms.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use machsim_core::{ClockRate, parse_events};

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn c14_alarm_and_fault_point_lines_parse_as_events_of_their_own() {
    let text = "0 S 1 0\n100 A 5\n200 F 0\n300 S 1 0\n";
    let events = parse_events(text, ClockRate::GRBLHAL_SIM).unwrap();
    assert_eq!(events.len(), 4, "{events:?}");
    let names: Vec<String> = events.iter().map(|e| format!("{e:?}")).collect();
    assert!(names[1].starts_with("Alarm"), "{}", names[1]);
    assert!(
        names[1].contains('5'),
        "the alarm code 5 is kept: {}",
        names[1]
    );
    assert!(names[2].starts_with("FaultPoint"), "{}", names[2]);
    assert!(!names[0].contains("Alarm") && !names[0].contains("FaultPoint"));
}

#[test]
fn c14_a_file_without_a_or_f_lines_parses_as_before_and_has_no_alarm_events() {
    let text = fixture("stdin-min.events.txt");
    let events = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap();
    assert!(!events.is_empty());
    for event in &events {
        let name = format!("{event:?}");
        assert!(
            !name.starts_with("Alarm") && !name.starts_with("FaultPoint"),
            "{name}"
        );
    }
    let probe = fixture("probe-and-hold.events.txt");
    assert!(parse_events(&probe, ClockRate::GRBLHAL_SIM).is_ok());
}
