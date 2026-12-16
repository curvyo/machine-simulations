//! Criteria 2, 3 and 4: the event-file parser.

use machsim_core::{
    AxisMask, ClockRate, FirmwareEvent, Ns, ParseError, ParseErrorKind, SpindleS, ToolNumber,
    parse_events,
};

use crate::support::step;

fn parse(text: &str) -> Result<Vec<FirmwareEvent>, ParseError> {
    parse_events(text, ClockRate::GRBLHAL_SIM)
}

#[test]
fn c2_a_step_line_is_a_step_event() {
    assert_eq!(
        parse("291898128 S 1 0").unwrap(),
        vec![step(18_243_633_000, 0b001, 0)]
    );
}

#[test]
fn c2_the_direction_bit_set_means_negative_for_the_axes_that_stepped() {
    assert_eq!(parse("16 S 5 4").unwrap(), vec![step(1000, 0b101, 0b100)]);
    // Stale direction bits of axes that did not step are not part of the event.
    assert_eq!(parse("16 S 1 4").unwrap(), vec![step(1000, 0b001, 0)]);
}

#[test]
fn c2_spindle_coolant_and_tool_lines() {
    let events = parse("16 M 1 0 12000\n32 M 1 1 0\n48 C 1 0\n64 C 0 1\n80 T 2").unwrap();
    assert_eq!(
        events,
        vec![
            FirmwareEvent::Spindle {
                at: Ns(1000),
                on: true,
                ccw: false,
                s: SpindleS::whole(12000)
            },
            FirmwareEvent::Spindle {
                at: Ns(2000),
                on: true,
                ccw: true,
                s: SpindleS::whole(0)
            },
            FirmwareEvent::Coolant {
                at: Ns(3000),
                flood: true,
                mist: false
            },
            FirmwareEvent::Coolant {
                at: Ns(4000),
                flood: false,
                mist: true
            },
            FirmwareEvent::ToolChanged {
                at: Ns(5000),
                tool: ToolNumber(2)
            },
        ]
    );
}

#[test]
fn c2_axes_and_negative_are_masks() {
    let events = parse("1 S 5 4").unwrap();
    let FirmwareEvent::Step { axes, negative, .. } = events[0] else {
        panic!("not a step")
    };
    assert_eq!((axes, negative), (AxisMask(0b101), AxisMask(0b100)));
}

fn error_of(text: &str) -> ParseError {
    parse(text).expect_err(text)
}

#[test]
fn c3_bad_lines_are_errors_that_name_the_line() {
    let cases: [(&str, usize, ParseErrorKind); 8] = [
        ("100 X 1", 1, ParseErrorKind::UnknownTag("X".into())),
        ("100 S 1", 1, ParseErrorKind::MissingField("direction mask")),
        ("100", 1, ParseErrorKind::MissingField("tag")),
        (
            "abc S 1 0",
            1,
            ParseErrorKind::BadNumber {
                field: "tick",
                text: "abc".into(),
            },
        ),
        (
            "100 S 1 x",
            1,
            ParseErrorKind::BadNumber {
                field: "direction mask",
                text: "x".into(),
            },
        ),
        ("100 S 0 0", 1, ParseErrorKind::EmptyStepMask),
        (
            "100 M 2 0 0",
            1,
            ParseErrorKind::BadFlag {
                field: "on",
                text: "2".into(),
            },
        ),
        ("100 T 1 9", 1, ParseErrorKind::UnexpectedField("9".into())),
    ];
    for (text, line, kind) in cases {
        let error = error_of(text);
        assert_eq!((error.line, &error.kind), (line, &kind), "{text}");
        assert!(
            error.to_string().contains(&format!("line {line}")),
            "{error}"
        );
    }
}

#[test]
fn c3_the_line_number_counts_blank_lines() {
    let error = error_of("\n\n100 S 1 0\n\n90 S 1 0\n");
    assert_eq!(error.line, 5);
    assert_eq!(
        error.kind,
        ParseErrorKind::TickWentBack {
            tick: 90,
            previous: 100
        }
    );
}

#[test]
fn c3_blank_lines_are_ignored_and_crlf_is_accepted() {
    let events = parse("\n   \n16 C 1 0\r\n\r\n32 T 1\r\n").unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(parse("").unwrap(), vec![]);
}

#[test]
fn c4_equal_ticks_keep_the_order_of_the_file() {
    let events = parse("16 T 3\n16 C 1 0\n16 S 1 0\n16 T 4").unwrap();
    assert_eq!(
        events,
        vec![
            FirmwareEvent::ToolChanged {
                at: Ns(1000),
                tool: ToolNumber(3)
            },
            FirmwareEvent::Coolant {
                at: Ns(1000),
                flood: true,
                mist: false
            },
            step(1000, 1, 0),
            FirmwareEvent::ToolChanged {
                at: Ns(1000),
                tool: ToolNumber(4)
            },
        ]
    );
}
