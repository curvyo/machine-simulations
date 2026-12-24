//! Issue 112: an event file whose last line is cut short (the firmware was killed) is read up to that line and says so;
//! a bad line anywhere else is still an error.

use machsim_core::{
    ClockRate, FirmwareEvent, ParseErrorKind, parse_event_file, parse_event_file_cut_short,
};

const CLOCK: ClockRate = ClockRate::GRBLHAL_SIM;

const WHOLE: &str = "0 I 1\n16000 S 1 0\n32000 S 1 0\n48000 S 1 0\n";

#[test]
fn a_whole_file_has_no_cut() {
    let file = parse_event_file_cut_short(WHOLE, CLOCK).unwrap();
    assert_eq!(file.cut, None);
    assert_eq!(file.events.len(), 4);
}

#[test]
fn a_last_line_without_its_end_that_stops_short_is_left_out_and_named() {
    for tail in [
        "64000 S",
        "64000",
        "6400",
        "64000 S 1",
        "64000 R id",
        "64000 O x ma",
        "64000 M 1",
    ] {
        let text = format!("{WHOLE}{tail}");
        let file = parse_event_file_cut_short(&text, CLOCK).unwrap();
        assert_eq!(file.cut, Some(5), "{tail}");
        assert_eq!(file.events.len(), 4, "everything before it is kept: {tail}");
    }
}

#[test]
fn the_events_before_the_cut_are_the_events_of_the_whole_part() {
    let cut = parse_event_file_cut_short(&format!("{WHOLE}64000 S"), CLOCK).unwrap();
    let whole = parse_event_file_cut_short(WHOLE, CLOCK).unwrap();
    assert_eq!(cut.events, whole.events);
    assert!(matches!(
        cut.events.last(),
        Some(FirmwareEvent::Step { .. })
    ));
}

#[test]
fn a_cut_program_block_keeps_the_lines_before_it() {
    let text = "0 G 1 G1 X1\n0 G 2 G1 Z";
    let file = parse_event_file_cut_short(text, CLOCK).unwrap();
    // The last line is complete as text (a program line has no fixed length), so it is kept; a cut inside the number is not.
    assert_eq!(file.cut, None);
    let file = parse_event_file_cut_short("0 G 1 G1 X1\n0 G", CLOCK).unwrap();
    assert_eq!(file.cut, Some(2));
    assert_eq!(file.program.unwrap().lines().len(), 1);
}

#[test]
fn a_last_line_without_its_end_that_is_wrong_is_still_an_error() {
    for tail in ["64000 Z 1 0", "64000 S x 0", "64000 S 0 0", "64000 S 1 0 9"] {
        let text = format!("{WHOLE}{tail}");
        let result = parse_event_file_cut_short(&text, CLOCK);
        assert_eq!(result.map(|f| f.cut).unwrap_err().line, 5, "{tail}");
    }
}

#[test]
fn a_last_line_without_its_end_that_reads_is_kept() {
    let file = parse_event_file_cut_short(&format!("{WHOLE}64000 S 1 0"), CLOCK).unwrap();
    assert_eq!(file.cut, None);
    assert_eq!(file.events.len(), 5);
}

#[test]
fn a_bad_line_in_the_middle_is_still_an_error() {
    let text = "0 I 1\n16000 S\n32000 S 1 0\n48000 S 1 0\n";
    let error = parse_event_file_cut_short(text, CLOCK).unwrap_err();
    assert_eq!(error.line, 2);
    assert!(matches!(error.kind, ParseErrorKind::MissingField(_)));
}

#[test]
fn a_bad_line_in_the_middle_is_an_error_even_when_the_file_is_also_cut() {
    let text = "0 I 1\n16000 S\n32000 S 1 0\n48000 S";
    assert_eq!(parse_event_file_cut_short(text, CLOCK).unwrap_err().line, 2);
}

#[test]
fn a_bad_last_line_with_its_end_is_an_error() {
    let text = format!("{WHOLE}64000 S\n");
    assert_eq!(
        parse_event_file_cut_short(&text, CLOCK).unwrap_err().line,
        5
    );
}

#[test]
fn the_dump_of_a_cut_run_has_the_warning_with_the_line() {
    use machsim_core::dump::{self, Input, LineCounts, Reads, Reason, Transport};
    let machine = machsim_core::Machine::generic_3axis();
    let file = parse_event_file_cut_short(&format!("{WHOLE}64000 S"), CLOCK).unwrap();
    let dump = dump::build(&Input {
        reason: Reason::End,
        scenario: None,
        job: None,
        machine: &machine,
        events: &file.events,
        reads: &Reads::default(),
        lines: LineCounts::default(),
        tools: &machsim_core::cut::ToolTable::new(),
        transport: Transport::default(),
        sheet: None,
    });
    let whole = dump.to_line();
    assert!(!whole.contains("event_file_cut"), "{whole}");
    let line = dump.cut_short(file.cut.unwrap()).to_line();
    let json: serde_json::Value = serde_json::from_str(&line).unwrap();
    let warning = json["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["kind"] == "event_file_cut")
        .expect("the warning");
    assert_eq!(warning["line"], 5);
    assert_eq!(json["steps"]["x"], 3, "the steps before the cut are all in");
}

#[test]
fn whole_lines_cuts_at_the_last_end_of_line_and_names_the_rest() {
    use machsim_core::whole_lines;
    assert_eq!(whole_lines(""), ("", None));
    assert_eq!(whole_lines("a\nb\n"), ("a\nb\n", None));
    assert_eq!(whole_lines("a\nb\n  "), ("a\nb\n", None));
    assert_eq!(whole_lines("a\nb\nc"), ("a\nb\n", Some(3)));
    assert_eq!(whole_lines("a"), ("", Some(1)));
}

#[test]
fn the_plain_parser_stays_strict_about_a_last_line_without_its_end() {
    let text = format!("{WHOLE}64000 S");
    assert_eq!(parse_event_file(&text, CLOCK).unwrap_err().line, 5);
}
