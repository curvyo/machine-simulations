//! Spec kthx part A, criterion 14: the tap's alarm event `<tick> A <code>` and fault point `<tick> F <n>`.

use machsim_core::{ClockRate, FirmwareEvent, Machine, Mm, Ns, ParseErrorKind, Run, parse_events};

fn parse(text: &str) -> Result<Vec<FirmwareEvent>, machsim_core::ParseError> {
    parse_events(text, ClockRate::GRBLHAL_SIM)
}

#[test]
fn c14_an_alarm_line_and_a_fault_point_line_are_events() {
    assert_eq!(
        parse("16 A 3\n32 F 0").unwrap(),
        vec![
            FirmwareEvent::Alarm {
                at: Ns(1000),
                code: 3
            },
            FirmwareEvent::FaultPoint { at: Ns(2000), n: 0 }
        ]
    );
}

#[test]
fn c14_bad_lines_name_the_line_and_the_field() {
    assert_eq!(
        parse("16 S 1 0\n32 A x").unwrap_err().kind,
        ParseErrorKind::BadNumber {
            field: "alarm code",
            text: "x".into()
        }
    );
    assert_eq!(
        parse("32 F").unwrap_err().kind,
        ParseErrorKind::MissingField("fault point")
    );
    assert_eq!(
        parse("32 A 3 4").unwrap_err().kind,
        ParseErrorKind::UnexpectedField("4".into())
    );
}

#[test]
fn c14_applying_them_changes_no_position() {
    let events = parse("16 S 1 0\n32 A 3\n48 F 1").unwrap();
    let run = Run::new(Machine::generic_3axis(), events).unwrap();
    let state = run.final_state().unwrap();
    assert_eq!(state.position(), vec![Mm(0.004), Mm(0.0), Mm(0.0)]);
    assert_eq!(state.steps().len(), 3);
}

#[test]
fn c14_files_without_them_parse_as_before() {
    assert_eq!(parse("16 S 1 0").unwrap().len(), 1);
}
