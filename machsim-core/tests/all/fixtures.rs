//! Criteria 9 to 12 and 13 (determinism): the recorded runs of the spike.
//! Expected values come from the spike's `summary.txt` and the `?` replies in the transcripts
//! (`tests/fixtures/*.transcript.txt`), written by hand.

use machsim_core::{
    AxisMask, ClockRate, FirmwareEvent, Machine, Mm, Ns, Run, ToolNumber, parse_events,
};

use crate::support::fixture;

/// One step of the default machine (250 steps/mm) is 0.004 mm.
const ONE_STEP: f64 = 0.004;

fn run_of(name: &str) -> Run {
    let events = parse_events(&fixture(name), ClockRate::GRBLHAL_SIM).unwrap();
    Run::new(Machine::generic_3axis(), events).unwrap()
}

fn steps_of(run: &Run) -> Vec<(AxisMask, AxisMask)> {
    run.events()
        .iter()
        .filter_map(|e| match e {
            FirmwareEvent::Step { axes, negative, .. } => Some((*axes, *negative)),
            _ => None,
        })
        .collect()
}

fn tools_of(run: &Run) -> Vec<ToolNumber> {
    run.events()
        .iter()
        .filter_map(|e| match e {
            FirmwareEvent::ToolChanged { tool, .. } => Some(*tool),
            _ => None,
        })
        .collect()
}

fn assert_position(actual: &[Mm], expected: [f64; 3]) {
    for (axis, (a, e)) in actual.iter().zip(expected).enumerate() {
        assert!((a.0 - e).abs() <= ONE_STEP, "axis {axis}: {a:?} vs {e}");
    }
}

#[test]
fn c9_stdin_min_is_ten_mm_out_and_back() {
    let run = run_of("stdin-min.events.txt");
    let steps = steps_of(&run);
    assert_eq!(steps.len(), 5000);
    assert!(
        steps.iter().all(|(axes, _)| *axes == AxisMask(1)),
        "all mask X"
    );
    assert_eq!(
        steps.iter().filter(|(_, n)| *n == AxisMask(0)).count(),
        2500
    );
    assert_eq!(
        steps.iter().filter(|(_, n)| *n == AxisMask(1)).count(),
        2500
    );
    assert_eq!(
        run.events().len() - steps.len(),
        6,
        "coolant and spindle lines"
    );
    let state = run.final_state().unwrap();
    assert_eq!(
        state.steps().iter().map(|s| s.0).collect::<Vec<_>>(),
        vec![0, 0, 0]
    );
    assert_eq!(state.position()[0], Mm(0.0));
}

#[test]
fn c9_stdin_min_has_its_six_other_lines_in_file_order() {
    let run = run_of("stdin-min.events.txt");
    let others: Vec<&FirmwareEvent> = run
        .events()
        .iter()
        .filter(|e| !matches!(e, FirmwareEvent::Step { .. }))
        .collect();
    let kinds: Vec<char> = others
        .iter()
        .map(|e| match e {
            FirmwareEvent::Coolant { .. } => 'C',
            FirmwareEvent::Spindle { .. } => 'M',
            _ => '?',
        })
        .collect();
    assert_eq!(kinds, vec!['C', 'M', 'M', 'C', 'M', 'C']);
    // First line of the file: `288171881 C 0 0`.
    assert_eq!(
        others[0],
        &FirmwareEvent::Coolant {
            at: Ns(18_010_742_562),
            flood: false,
            mist: false
        }
    );
}

#[test]
fn c10_the_3axis_program_ends_where_the_firmware_said() {
    let run = run_of("3axis-fast-a.events.txt.gz");
    let steps = steps_of(&run);
    assert_eq!(steps.len(), 71_983);
    let state = run.final_state().unwrap();
    assert_eq!(state.step_totals(), &[33_000, 20_498, 19_250]);
    // Recorded `?`: <Idle|MPos:0.000,0.000,5.000|...>
    assert_position(&state.position(), [0.0, 0.0, 5.000]);
    assert_eq!(tools_of(&run), vec![ToolNumber(1), ToolNumber(2)]);
    let last = run.events().last().unwrap();
    assert_eq!(
        last,
        &FirmwareEvent::Coolant {
            at: Ns(54_905_409_125),
            flood: false,
            mist: false
        }
    );
}

#[test]
fn c10_z_above_the_machine_zero_is_reported_not_clamped() {
    // The program lifts Z to +5 mm, above the default Z travel (-100..0): reported, position kept.
    let reports = run_of("3axis-fast-a.events.txt.gz")
        .out_of_travel()
        .unwrap();
    assert_ne!(reports, vec![]);
    assert!(reports.iter().all(|r| r.axis.0 == 2));
}

#[test]
fn c11_the_three_runs_agree_except_for_idle_time() {
    // The old recordings (before issue 136) differ in the ticks of `M`, `C` and `T` after a motion, which is the variation this
    // compares over; the committed `3axis-fast-a`, `-fast-b` and `-realtime` are the same file today.
    let a = run_of("old-3axis-fast-a.txt.gz");
    let b = run_of("old-3axis-fast-b.txt.gz");
    let realtime = run_of("old-3axis-realtime.txt.gz");
    for other in [&b, &realtime] {
        assert_eq!(other.events().len(), a.events().len());
        assert_eq!(
            steps_of(other),
            steps_of(&a),
            "same masks and directions per step"
        );
        let (sa, so) = (a.final_state().unwrap(), other.final_state().unwrap());
        assert_eq!(so.step_totals(), sa.step_totals());
        assert_eq!(so.steps(), sa.steps());
        assert_eq!(tools_of(other), tools_of(&a));
    }
    assert_eq!(
        realtime.final_state().unwrap().step_totals(),
        &[33_000, 20_498, 19_250]
    );
}

#[test]
fn c12_probe_and_hold_ends_where_the_recorded_status_says() {
    let run = run_of("probe-and-hold.events.txt");
    let state = run.final_state().unwrap();
    // Recorded `?`: <Idle|MPos:0.000,0.000,-2.400|...>; X 5000 steps out and 5000 back, Z 600 down.
    assert_position(&state.position(), [0.0, 0.0, -2.400]);
    assert_eq!(state.step_totals(), &[10_000, 0, 600]);
    assert_eq!(steps_of(&run).len(), 10_600);
    assert_eq!(run.out_of_travel().unwrap(), vec![]);
}

#[test]
fn c13_the_same_text_gives_equal_states_and_positions_bit_for_bit() {
    let text = fixture("3axis-fast-a.events.txt.gz");
    let one = Run::new(
        Machine::generic_3axis(),
        parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap(),
    )
    .unwrap();
    let two = Run::new(
        Machine::generic_3axis(),
        parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap(),
    )
    .unwrap();
    assert_eq!(one.events(), two.events());
    assert_eq!(one.final_state().unwrap(), two.final_state().unwrap());
    for t in [
        0,
        18_243_633_000,
        300_000_000_000,
        900_000_000_000,
        54_905_409_125,
    ] {
        let bits = |run: &Run| {
            run.position_at(Ns(t))
                .unwrap()
                .iter()
                .map(|m| m.0.to_bits())
                .collect::<Vec<_>>()
        };
        assert_eq!(bits(&one), bits(&two), "t = {t}");
    }
}
