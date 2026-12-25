//! Spec kthx part D in the core: where a fault point was reached (the dump's `time_ns` and `position` of a fault), read from
//! the rebased events by hand-written numbers.

use machsim_core::fault::{Fault, FaultKind, Schedule, Trigger};
use machsim_core::points::{placed, reached};
use machsim_core::{ClockRate, Machine, Ns, parse_events};
use serde_json::json;

fn events(text: &str) -> Vec<machsim_core::FirmwareEvent> {
    parse_events(text, ClockRate::GRBLHAL_SIM).unwrap()
}

#[test]
fn c29_the_first_f_event_of_a_fault_gives_its_time_and_the_position_after_the_step_before_it() {
    // 250 steps per mm: three X steps are 0.012 mm. 16 ticks are 1000 ns at 16 MHz.
    let text = "16 S 1 0\n32 S 1 0\n48 S 1 0\n48 F 1\n64 S 1 0\n80 F 1\n80 F 0\n";
    let found = reached(&Machine::generic_3axis(), &events(text));
    assert_eq!(found.len(), 2);
    assert_eq!(
        found[1],
        Some((Ns(3000), [0.012, 0.0, 0.0])),
        "the first F 1, not the second"
    );
    assert_eq!(found[0], Some((Ns(5000), [0.016, 0.0, 0.0])));
}

#[test]
fn c29_a_fault_that_has_not_fired_has_no_time_even_when_the_file_has_its_number() {
    let faults = vec![
        Fault {
            id: "a".to_owned(),
            kind: FaultKind::Stuck,
            trigger: Trigger::Time(16),
        },
        Fault {
            id: "b".to_owned(),
            kind: FaultKind::Stuck,
            trigger: Trigger::Time(32),
        },
    ];
    let mut schedule = Schedule::new(faults);
    schedule.fire(0, 2, json!({}));
    let reports = placed(
        schedule.report(),
        &Machine::generic_3axis(),
        &events("16 S 1 0\n16 F 0\n"),
    );
    let reports = serde_json::to_value(reports).unwrap();
    assert_eq!(reports[0]["time_ns"], 1000);
    assert_eq!(
        reports[0]["position"],
        json!({"x": 0.004, "y": 0.0, "z": 0.0})
    );
    assert_eq!(reports[0]["trigger"], json!({"time": 0.000_001}));
    assert!(reports[1].get("time_ns").is_none(), "{reports}");
}
