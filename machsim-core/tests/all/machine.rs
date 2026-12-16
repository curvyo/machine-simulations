//! Criteria 5 to 8: machine model, position, out of travel and `position_at`.

use machsim_core::{
    ApplyError, Axis, FirmwareEvent, Machine, MachineState, Mm, Ns, OutOfTravel, Run, RunError,
};

use crate::support::step;

const TOLERANCE: f64 = 0.001;

fn state() -> MachineState {
    MachineState::new(&Machine::generic_3axis())
}

fn close(actual: Mm, expected: f64) -> bool {
    (actual.0 - expected).abs() <= TOLERANCE
}

#[test]
fn the_default_machine_is_generic_3axis() {
    let machine = Machine::generic_3axis();
    assert_eq!(machine.name(), "generic-3axis");
    assert_eq!(machine.axis_count(), 3);
    let z = machine.axis(Axis(2)).unwrap();
    assert_eq!((z.travel_min, z.travel_max), (Mm(-100.0), Mm(0.0)));
    assert!(machine.axis(Axis(3)).is_none());
}

#[test]
fn c5_2500_steps_are_ten_mm_and_back() {
    let mut state = state();
    for i in 0..2500 {
        state.apply(&step(i, 0b001, 0)).unwrap();
    }
    let position = state.position();
    assert!(close(position[0], 10.0), "{position:?}");
    assert_eq!((position[1], position[2]), (Mm(0.0), Mm(0.0)));
    for i in 0..2500 {
        state.apply(&step(3000 + i, 0b001, 0b001)).unwrap();
    }
    assert!(close(state.position()[0], 0.0));
    assert_eq!(state.step_totals(), &[5000, 0, 0]);
}

#[test]
fn c5_one_event_steps_every_axis_in_its_mask() {
    let mut state = state();
    state.apply(&step(1, 0b011, 0b010)).unwrap();
    assert_eq!(
        state.steps().iter().map(|s| s.0).collect::<Vec<_>>(),
        vec![1, -1, 0]
    );
}

#[test]
fn c6_a_step_on_a_missing_axis_is_an_error_and_changes_nothing() {
    let mut state = state();
    let before = state.clone();
    let error = state.apply(&step(5, 0b1000, 0)).unwrap_err();
    assert_eq!(
        error,
        ApplyError::UnknownAxis {
            at: Ns(5),
            axis: Axis(3)
        }
    );
    // X is a real axis, bit 3 is not: nothing of the event is applied.
    assert!(state.apply(&step(6, 0b1001, 0)).is_err());
    assert_eq!(state, before);
}

#[test]
fn c7_a_step_beyond_the_travel_is_reported_and_still_counted() {
    let mut state = state();
    // Z travel is -100..0 mm: one step up leaves it.
    let reports = state.apply(&step(10, 0b100, 0)).unwrap();
    assert_eq!(reports.len(), 1);
    let OutOfTravel { at, axis, position } = reports[0];
    assert_eq!((at, axis), (Ns(10), Axis(2)));
    assert!(close(position, 0.004), "{position:?}");
    assert!(close(state.position()[2], 0.004), "nothing is clamped");
}

#[test]
fn c7_a_step_back_inside_the_travel_is_not_reported() {
    let mut state = state();
    state.apply(&step(10, 0b100, 0)).unwrap();
    let reports = state.apply(&step(20, 0b100, 0b100)).unwrap();
    assert_eq!(reports, vec![]);
    // Moving down inside the travel is silent too.
    assert_eq!(state.apply(&step(30, 0b100, 0b100)).unwrap(), vec![]);
}

#[test]
fn c7_the_travel_limits_themselves_are_inside() {
    let mut state = state();
    for i in 0..75_000 {
        assert!(
            state.apply(&step(i, 0b001, 0)).unwrap().is_empty(),
            "step {i}"
        );
    }
    assert!(close(state.position()[0], 300.0));
    assert_eq!(state.apply(&step(80_000, 0b001, 0)).unwrap().len(), 1);
}

#[test]
fn non_step_events_set_spindle_coolant_and_tool() {
    use machsim_core::{SpindleS, ToolNumber};
    let mut state = state();
    state
        .apply(&FirmwareEvent::Spindle {
            at: Ns(1),
            on: true,
            ccw: true,
            s: SpindleS::whole(9000),
        })
        .unwrap();
    state
        .apply(&FirmwareEvent::Coolant {
            at: Ns(2),
            flood: true,
            mist: false,
        })
        .unwrap();
    state
        .apply(&FirmwareEvent::ToolChanged {
            at: Ns(3),
            tool: ToolNumber(7),
        })
        .unwrap();
    assert_eq!(
        (state.spindle().on, state.spindle().ccw, state.spindle().s),
        (true, true, SpindleS::whole(9000))
    );
    assert_eq!((state.coolant().flood, state.coolant().mist), (true, false));
    assert_eq!(state.tool(), Some(ToolNumber(7)));
    assert_eq!(MachineState::new(&Machine::generic_3axis()).tool(), None);
}

fn run_of(events: Vec<FirmwareEvent>) -> Run {
    Run::new(Machine::generic_3axis(), events).unwrap()
}

#[test]
fn c8_position_at_is_the_position_after_the_last_step_not_after_t() {
    let run = run_of(vec![
        step(100, 1, 0),
        step(200, 1, 0),
        step(200, 1, 0),
        step(300, 1, 1),
    ]);
    let x = |t: u64| run.position_at(Ns(t)).unwrap()[0];
    assert_eq!(x(0), Mm(0.0), "before the first step: start position");
    assert_eq!(x(99), Mm(0.0));
    assert_eq!(x(100), Mm(0.004));
    assert_eq!(x(199), Mm(0.004));
    assert_eq!(x(200), Mm(0.012));
    assert_eq!(x(299), Mm(0.012));
    assert_eq!(x(300), Mm(0.008));
    assert_eq!(x(u64::MAX), Mm(0.008));
}

#[test]
fn c8_a_run_must_be_ordered_in_time() {
    let error = Run::new(
        Machine::generic_3axis(),
        vec![step(200, 1, 0), step(100, 1, 0)],
    )
    .unwrap_err();
    assert_eq!(error, RunError::OutOfOrder { index: 1 });
}

#[test]
fn c8_a_run_reports_its_out_of_travel_steps() {
    let run = run_of(vec![
        step(1, 0b100, 0),
        step(2, 0b100, 0b100),
        step(3, 0b100, 0),
    ]);
    let reports = run.out_of_travel().unwrap();
    assert_eq!(
        reports.iter().map(|r| r.at).collect::<Vec<_>>(),
        vec![Ns(1), Ns(3)]
    );
}
