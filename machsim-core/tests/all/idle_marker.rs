//! Spec yq50 part B, Frage k8mr A: the tap's idle marker `<tick> I <0|1>`.

use machsim_core::{ClockRate, FirmwareEvent, Machine, Mm, Ns, ParseErrorKind, Run, parse_events};

use crate::support::step;

fn parse(text: &str) -> Result<Vec<FirmwareEvent>, machsim_core::ParseError> {
    parse_events(text, ClockRate::GRBLHAL_SIM)
}

#[test]
fn an_idle_line_is_an_idle_event() {
    assert_eq!(
        parse("16 I 1\n32 I 0").unwrap(),
        vec![
            FirmwareEvent::Idle {
                at: Ns(1000),
                idle: true
            },
            FirmwareEvent::Idle {
                at: Ns(2000),
                idle: false
            }
        ]
    );
}

#[test]
fn bad_idle_lines_are_errors_that_name_the_line() {
    assert_eq!(
        parse("16 S 1 0\n32 I 2").unwrap_err().kind,
        ParseErrorKind::BadFlag {
            field: "idle",
            text: "2".into()
        }
    );
    assert_eq!(
        parse("32 I").unwrap_err().kind,
        ParseErrorKind::MissingField("idle")
    );
}

#[test]
fn files_without_the_marker_parse_as_before() {
    assert_eq!(parse("16 S 1 0").unwrap(), vec![step(1000, 1, 0)]);
}

#[test]
fn idle_events_do_not_change_the_machine() {
    let events = parse("16 I 1\n32 I 0\n48 S 1 0").unwrap();
    let run = Run::new(Machine::generic_3axis(), events).unwrap();
    assert_eq!(run.final_state().unwrap().position()[0], Mm(0.004));
}

#[test]
fn the_clock_rate_is_readable() {
    assert_eq!(ClockRate::GRBLHAL_SIM.hz(), 16_000_000);
}
