//! White-box edges of spec anjs part B in the core (tester, 2026-12-25): the bounds of `duration`, the words of `pin` and
//! `level`, the triggers of an `input` fault, the letters of `Pn:` as a set, and the round trip of `faults_toml`.

use machsim_core::config::parse_scenario;
use machsim_core::fault::{FaultKind, Level, Trigger, faults_toml, ticks_of};
use machsim_core::pin::{Pin, PinMask};

/// A scenario with one fault table of the given keys and no trigger unless `trigger` is given.
fn one(keys: &str, trigger: &str) -> String {
    format!("format_version = 1\n\n[[fault]]\nid = \"in\"\nkind = \"input\"\n{keys}\n{trigger}\n")
}

fn input_error(keys: &str, trigger: &str) -> String {
    parse_scenario("edge.toml", &one(keys, trigger))
        .unwrap_err()
        .to_string()
}

fn input_kind(keys: &str, trigger: &str) -> FaultKind {
    parse_scenario("edge.toml", &one(keys, trigger))
        .unwrap()
        .faults[0]
        .kind
}

#[test]
fn duration_at_the_bounds_of_the_spec() {
    // Above 0, at most 600 seconds (the spec's `duration`).
    assert_eq!(
        input_kind(
            "pin = \"door\"\nlevel = \"on\"\nduration = 600.0",
            "line = 1"
        ),
        FaultKind::Input {
            pin: Pin::Door,
            level: Level::On,
            duration: Some(ticks_of(600.0)),
        }
    );
    assert!(
        input_error(
            "pin = \"door\"\nlevel = \"on\"\nduration = 600.5",
            "line = 1"
        )
        .contains("duration")
    );
    assert!(
        input_error("pin = \"door\"\nlevel = \"on\"\nduration = 0.0", "line = 1")
            .contains("duration")
    );
    assert!(
        input_error("pin = \"door\"\nlevel = \"on\"\nduration = -1", "line = 1")
            .contains("duration")
    );
    assert!(
        input_error(
            "pin = \"door\"\nlevel = \"on\"\nduration = \"2\"",
            "line = 1"
        )
        .contains("duration")
    );
}

#[test]
fn a_tiny_duration_is_at_least_one_tick() {
    let kind = input_kind(
        "pin = \"reset\"\nlevel = \"on\"\nduration = 0.000000001",
        "line = 1",
    );
    let FaultKind::Input { duration, .. } = kind else {
        panic!("an input fault: {kind:?}");
    };
    assert_eq!(
        duration,
        Some(1),
        "a positive duration never becomes zero ticks"
    );
}

#[test]
fn pin_and_level_words_are_exact_and_lower_case() {
    assert!(input_error("pin = \"Door\"\nlevel = \"on\"", "line = 1").contains("pin"));
    assert!(input_error("pin = \"\"\nlevel = \"on\"", "line = 1").contains("pin"));
    assert!(input_error("pin = 5\nlevel = \"on\"", "line = 1").contains("pin"));
    assert!(input_error("pin = \"door\"\nlevel = \"ON\"", "line = 1").contains("level"));
    assert!(input_error("pin = \"door\"\nlevel = true", "line = 1").contains("level"));
}

#[test]
fn an_input_fault_needs_exactly_one_trigger() {
    // No trigger at all, and two of them.
    let none = parse_scenario("edge.toml", &one("pin = \"door\"\nlevel = \"on\"", ""));
    assert!(none.is_err(), "an input with no trigger loaded: {none:?}");
    let two = parse_scenario(
        "edge.toml",
        &one("pin = \"door\"\nlevel = \"on\"", "line = 1\ntime = 2.0"),
    );
    assert!(two.is_err(), "an input with two triggers loaded");
}

#[test]
fn keys_of_other_kinds_are_refused_on_an_input_and_its_keys_elsewhere() {
    let body = "format_version = 1\n\n[[fault]]\nid = \"x\"\nkind = \"error\"\ncode = 3\npin = \"door\"\nline = 1\n";
    assert!(
        parse_scenario("edge.toml", body).is_err(),
        "a pin on an error fault loaded"
    );
    let body = "format_version = 1\n\n[[fault]]\nid = \"x\"\nkind = \"input\"\npin = \"door\"\nlevel = \"on\"\ncode = 3\nline = 1\n";
    assert!(
        parse_scenario("edge.toml", body).is_err(),
        "a code on an input fault loaded"
    );
}

#[test]
fn the_letters_of_pn_are_a_set_in_the_order_r_h_s_d_e() {
    assert_eq!(PinMask::from_letters(""), Some(PinMask(0)));
    assert_eq!(PinMask::from_letters("DE"), Some(PinMask(0b11000)));
    assert_eq!(PinMask::from_letters("RHSDE"), Some(PinMask(0b11111)));
    assert_eq!(PinMask::from_letters("ED"), None, "out of order");
    assert_eq!(PinMask::from_letters("DD"), None, "a letter twice");
    assert_eq!(PinMask::from_letters("D-"), None, "a dash is not a letter");
    assert_eq!(
        PinMask::from_letters("X"),
        None,
        "an axis letter is not an input"
    );
    let pins: Vec<Pin> = PinMask::from_letters("RDE").unwrap().pins().collect();
    assert_eq!(
        pins,
        [Pin::Reset, Pin::Door, Pin::Estop],
        // Lead's correction (finding of the review): the dump's `inputs[].active` is written from `pins()`, and the spec and
        // `docs/config-formats.md` list the control inputs in the order `Pn:` prints them (R H S D E), not in Pin::ALL order.
        "pins() lists them in the order of Pn:"
    );
}

#[test]
fn every_pin_has_its_word_back_and_one_letter() {
    let mut letters = Vec::new();
    for pin in Pin::ALL {
        assert_eq!(Pin::parse(pin.name()), Some(pin));
        letters.push(pin.letter());
    }
    letters.sort_unstable();
    letters.dedup();
    assert_eq!(letters.len(), 5, "two pins share a letter");
}

#[test]
fn an_input_fault_survives_the_round_trip_through_faults_toml() {
    let faults = parse_scenario(
        "edge.toml",
        &one(
            "pin = \"hold\"\nlevel = \"off\"\nduration = 0.5",
            "line = 4",
        ),
    )
    .unwrap()
    .faults;
    let text = faults_toml(&faults);
    let again = parse_scenario("edge.toml", &format!("format_version = 1\n{text}")).unwrap();
    assert_eq!(again.faults[0].kind, faults[0].kind);
    assert_eq!(again.faults[0].trigger, Trigger::Line(4));
}

#[test]
fn r2_the_pins_of_a_mask_follow_pn_order_for_all_five_letters_and_for_hold_with_door() {
    // Round 2 (tester): the dump's `inputs[].active` is written from `pins()`; a feed hold and the door together must list
    // hold first, as the `N` event and `Pn:` do.
    let all: Vec<Pin> = PinMask::from_letters("RHSDE").unwrap().pins().collect();
    assert_eq!(
        all,
        [Pin::Reset, Pin::Hold, Pin::Start, Pin::Door, Pin::Estop]
    );
    let hold_door: Vec<Pin> = PinMask::from_letters("HD").unwrap().pins().collect();
    assert_eq!(hold_door, [Pin::Hold, Pin::Door]);
}
