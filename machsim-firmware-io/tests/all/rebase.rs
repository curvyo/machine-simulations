//! Criteria 14 to 17 at the level of the text: what `rebase_idle` does to an event file.

use machsim_core::config::parse_machine;
use machsim_core::dose::{LaserRun, LaserWarningKind};
use machsim_core::{ClockRate, parse_events};
use machsim_firmware_io::{RebaseError, rebase_idle, rebase_idle_marked};

#[test]
fn c14_the_steps_around_an_idle_group_end_up_exactly_the_gap_apart() {
    let text = "100 S 1 0\n200 I 1\n5000 I 0\n5100 S 1 0\n5200 S 1 0\n";
    assert_eq!(
        rebase_idle(text, 1000).unwrap(),
        "100 S 1 0\n1100 S 1 0\n1200 S 1 0\n"
    );
}

#[test]
fn c15_groups_of_any_length_and_any_start_latency_give_the_same_text() {
    let short = "100 S 1 0\n200 I 1\n300 I 0\n360 S 1 0\n460 S 1 0\n";
    let long = "100 S 1 0\n9000 I 1\n999999999 I 0\n1000000059 S 1 0\n1000000159 S 1 0\n";
    assert_eq!(
        rebase_idle(short, 500).unwrap(),
        rebase_idle(long, 500).unwrap()
    );
}

#[test]
fn c14_the_start_of_the_file_is_anchored_at_tick_zero() {
    let text = "0 I 1\n50 C 0 0\n900 M 0 0 0\n7000 S 1 0\n";
    assert_eq!(
        rebase_idle(text, 1000).unwrap(),
        "0 C 0 0\n0 M 0 0 0\n1000 S 1 0\n"
    );
}

#[test]
fn c14_events_in_the_group_move_to_the_step_before_it_in_file_order() {
    let text = "100 S 1 0\n150 I 1\n160 M 1 0 12000\n170 C 1 0\n900 I 0\n950 S 1 0\n";
    assert_eq!(
        rebase_idle(text, 1000).unwrap(),
        "100 S 1 0\n100 M 1 0 12000\n100 C 1 0\n1100 S 1 0\n"
    );
}

#[test]
fn c16_a_dwell_keeps_its_length_however_long_the_sender_waits() {
    // I 0 .. I 1 is the firmware busy without a step: the 32 000 000 ticks of G4 P2.
    let quick = "100 S 1 0\n200 I 1\n300 I 0\n32000300 I 1\n32001000 I 0\n32001500 S 1 0\n";
    let slow = "100 S 1 0\n200 I 1\n300 I 0\n32000300 I 1\n9000000000 I 0\n9000000500 S 1 0\n";
    let expected = "100 S 1 0\n32001100 S 1 0\n";
    assert_eq!(rebase_idle(quick, 1000).unwrap(), expected);
    assert_eq!(rebase_idle(slow, 1000).unwrap(), expected);
}

#[test]
fn c17_a_tool_change_wait_is_part_of_the_idle_group() {
    let a = "10 S 1 0\n20 I 1\n25 T 1\n30 S 1 0\n";
    let b = "10 S 1 0\n20 I 1\n48000025 T 1\n48000030 S 1 0\n";
    assert_eq!(rebase_idle(a, 100).unwrap(), rebase_idle(b, 100).unwrap());
}

#[test]
fn files_without_markers_and_blank_lines_pass_through() {
    assert_eq!(
        rebase_idle("1 C 1 0\n\n2 S 1 0\n", 5).unwrap(),
        "1 C 1 0\n2 S 1 0\n"
    );
}

#[test]
fn a_group_still_open_at_the_end_keeps_its_events_at_the_last_step() {
    assert_eq!(
        rebase_idle("1 S 1 0\n9 I 1\n12 C 0 0\n", 5).unwrap(),
        "1 S 1 0\n1 C 0 0\n"
    );
}

#[test]
fn bad_lines_are_errors_with_their_number() {
    assert_eq!(
        rebase_idle("1 S 1 0\nx S 1 0\n", 5).unwrap_err(),
        RebaseError {
            line: 2,
            reason: "tick is not a number"
        }
    );
    assert_eq!(rebase_idle("1 I 2\n", 5).unwrap_err().line, 1);
}

#[test]
fn issue37_events_in_the_group_never_go_back_before_an_event_after_the_last_step() {
    // An event between the last step and the idle marker keeps its (shifted) tick; the events of the group follow it.
    let text = "100 S 1 0\n130 C 0 0\n150 I 1\n160 M 0 0 0\n900 I 0\n950 S 1 0\n";
    assert_eq!(
        rebase_idle(text, 1000).unwrap(),
        "100 S 1 0\n130 C 0 0\n130 M 0 0 0\n1100 S 1 0\n"
    );
}

#[test]
fn n030_p_events_move_with_their_step_and_with_a_tool_change_like_m_and_c() {
    // A P right after its step keeps the step's tick; one after a tool change in an idle group goes to the tick of
    // the event before it.
    let text = "100 S 4 4\n100 P 1\n150 I 1\n160 T 2\n160 P 0\n900 I 0\n950 S 4 0\n950 P 1\n";
    assert_eq!(
        rebase_idle(text, 1000).unwrap(),
        "100 S 4 4\n100 P 1\n100 T 2\n100 P 0\n1100 S 4 0\n1100 P 1\n"
    );
}

#[test]
fn spec_8s5x_a_line_marker_inside_a_group_moves_with_the_step_after_it() {
    let text =
        "0 G 1 G0 X1\n0 I 1\n100 S 1 0\n150 I 1\n900 I 0\n900 L 7\n950 S 1 0\n960 L 8\n960 S 1 0\n";
    assert_eq!(
        rebase_idle(text, 1000).unwrap(),
        "0 G 1 G0 X1\n1000 S 1 0\n2000 L 7\n2000 S 1 0\n2010 L 8\n2010 S 1 0\n"
    );
    // A marker with no step after it stays where the event before it is.
    assert_eq!(
        rebase_idle("100 S 1 0\n150 I 1\n160 L 9\n", 1000).unwrap(),
        "100 S 1 0\n100 L 9\n"
    );
}

/// Spec kthx, criterion 14: an alarm and a fault point move like a spindle or coolant event.
#[test]
fn kthx_c14_alarm_and_fault_point_events_move_like_spindle_and_coolant_events() {
    let text = "100 S 1 0\n150 I 1\n160 A 3\n170 F 0\n900 I 0\n950 S 1 0\n";
    assert_eq!(
        rebase_idle(text, 1000).unwrap(),
        "100 S 1 0\n100 A 3\n100 F 0\n1100 S 1 0\n"
    );
}

/// Spec qrdr part C: "idle gaps never count". The rebased file replaces an idle group by a gap between two steps; with
/// the beam still lit (grblHAL keeps `M3` power at standstill) the gap must not become beam time, whatever `--idle-gap`.
#[test]
fn qrdr_a_lit_idle_group_is_not_beam_time_in_the_rebased_file_and_warns_like_the_live_stream() {
    let raw = "0 M 1 0 500.000\n0 Q 500.000 100 200\n1000 S 1 0\n2000 S 1 0\n3000 S 1 0\n\
               4000 I 1\n900000000 I 0\n900001000 S 1 0\n900002000 S 1 0\n";
    let file = "config/machines/diode-laser-10w.toml";
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(file),
    )
    .unwrap();
    let machine = parse_machine(file, &text).unwrap().machine;
    let run_of = |text: &str| {
        let mut run = LaserRun::new(&machine, None).unwrap();
        for event in &parse_events(text, ClockRate::GRBLHAL_SIM).unwrap() {
            run.apply(event);
        }
        run
    };
    let live = run_of(raw);
    let mut seen = Vec::new();
    for gap in [16_000_000_u64, 32_000_000] {
        let rebased = run_of(&rebase_idle_marked(raw, gap).unwrap());
        // Two intervals of 1000 ticks before the group, one after it: 3000 ticks, not the gap.
        assert_eq!(rebased.meter().beam_ns, live.meter().beam_ns, "gap {gap}");
        assert!(rebased.meter().beam_ns.0 < 1_000_000, "gap {gap}");
        seen.push(
            rebased
                .warnings()
                .iter()
                .map(|w| w.kind)
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(seen[0], seen[1]);
    // The `M` before the first step (power while nothing moves); the idle marker after the lit motion warns of nothing.
    assert_eq!(seen[0], vec![LaserWarningKind::BeamOnStill]);
    assert_eq!(
        live.warnings().iter().map(|w| w.kind).collect::<Vec<_>>(),
        seen[0]
    );
}

#[test]
fn qrdr_the_marked_rebase_keeps_one_marker_per_group_on_the_tick_of_the_event_before_it() {
    let text = "100 S 1 0\n200 I 1\n300 I 0\n360 I 1\n500 I 0\n560 S 1 0\n";
    assert_eq!(
        rebase_idle_marked(text, 1000).unwrap(),
        "100 S 1 0\n100 I 1\n1160 S 1 0\n"
    );
    assert_eq!(rebase_idle(text, 1000).unwrap(), "100 S 1 0\n1160 S 1 0\n");
}

/// Spec qrdr criterion 31: a lit motion, a dwell (an idle group) and then `M5` warns, in the rebased file as in the live
/// stream; the same motion with no `M` after the idle group (criterion 19's program) adds no warning.
#[test]
fn qrdr_a_lit_motion_warns_at_the_m_after_its_idle_group_and_not_at_the_group() {
    let file = "config/machines/diode-laser-10w.toml";
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(file),
    )
    .unwrap();
    let machine = parse_machine(file, &text).unwrap().machine;
    let warnings = |raw: &str| {
        let mut run = LaserRun::new(&machine, None).unwrap();
        for event in &parse_events(raw, ClockRate::GRBLHAL_SIM).unwrap() {
            run.apply(event);
        }
        run.warnings().len()
    };
    // The first warning is the `M` that sets the power while nothing moves.
    let lit =
        "0 M 1 0 500.000\n0 Q 500.000 100 200\n1000 S 1 0\n2000 S 1 0\n3000 I 1\n900000 I 0\n";
    let with_m5 = format!("{lit}900100 M 0 0 0.000\n");
    for (raw, expected) in [(lit, 1), (with_m5.as_str(), 2)] {
        assert_eq!(warnings(raw), expected, "live: {raw}");
        for gap in [16_u64, 16_000_000] {
            let rebased = rebase_idle_marked(raw, gap).unwrap();
            assert_eq!(warnings(&rebased), expected, "gap {gap}: {rebased}");
        }
    }
}
