//! Spec hzak part B (criteria 22, 23, 25, 29): what a live run is sent before its program, and what `Hello` says about
//! a live run in Setup. Expected values are written by hand from the spec.

use machsim_core::job::{Anchor, JobValues, OriginPoint, StockValues, origin_point, setup_lines};
use machsim_core::playback::Playback;
use machsim_core::stream::{Control, LiveState, ServerMessage};
use machsim_core::{Machine, Mm};

fn pine_sign(anchor: Anchor, start_tool: Option<u32>) -> JobValues {
    JobValues {
        stock: Some(StockValues {
            x: Mm(50.0),
            y: Mm(40.0),
            length: Mm(160.0),
            width: Mm(90.0),
            thickness: Mm(18.0),
            top_z: Mm(-2.0),
        }),
        anchor,
        start_tool,
        ..JobValues::default()
    }
}

fn origin(values: &JobValues) -> Option<OriginPoint> {
    origin_point(values.anchor, &values.stock.unwrap().to_box())
}

#[test]
fn c23_the_setup_lines_come_in_the_order_of_the_spec() {
    let values = pine_sign(Anchor::FrontLeft, Some(2));
    assert_eq!(
        setup_lines(&values, origin(&values)),
        ["$341=0", "M61 Q2", "G10 L2 P1 X50.000 Y40.000 Z-2.000"]
    );
}

#[test]
fn c23_anchor_machine_without_a_start_tool_sends_only_the_setting() {
    let values = pine_sign(Anchor::Machine, None);
    assert_eq!(setup_lines(&values, origin(&values)), ["$341=0"]);
}

#[test]
fn c23_a_start_tool_alone_and_an_anchor_alone() {
    let values = pine_sign(Anchor::Machine, Some(1));
    assert_eq!(setup_lines(&values, None), ["$341=0", "M61 Q1"]);
    let values = pine_sign(Anchor::Centre, None);
    assert_eq!(
        setup_lines(&values, origin(&values)),
        ["$341=0", "G10 L2 P1 X130.000 Y85.000 Z-2.000"]
    );
}

#[test]
fn c25_every_anchor_gives_its_corner_in_the_work_zero_and_the_g10_line() {
    let cases = [
        (Anchor::FrontLeft, "X50.000 Y40.000"),
        (Anchor::FrontRight, "X210.000 Y40.000"),
        (Anchor::BackLeft, "X50.000 Y130.000"),
        (Anchor::BackRight, "X210.000 Y130.000"),
        (Anchor::Centre, "X130.000 Y85.000"),
    ];
    for (anchor, xy) in cases {
        let values = pine_sign(anchor, None);
        let lines = setup_lines(&values, origin(&values));
        assert_eq!(lines[1], format!("G10 L2 P1 {xy} Z-2.000"), "{anchor:?}");
    }
}

#[test]
fn c25_a_zero_is_written_without_a_sign() {
    let values = JobValues {
        stock: Some(StockValues {
            x: Mm(0.0),
            y: Mm(0.0),
            length: Mm(10.0),
            width: Mm(10.0),
            thickness: Mm(5.0),
            top_z: Mm(0.0),
        }),
        anchor: Anchor::FrontLeft,
        ..JobValues::default()
    };
    assert_eq!(
        setup_lines(&values, origin(&values))[1],
        "G10 L2 P1 X0.000 Y0.000 Z0.000"
    );
}

#[test]
fn c22_a_live_playback_in_setup_says_so_and_lists_start_and_stop() {
    let playback = Playback::live(Machine::generic_3axis()).with_live_state(LiveState::Setup);
    let ServerMessage::Hello { live, controls, .. } = playback.hello() else {
        panic!("not a Hello");
    };
    assert_eq!(live, Some(LiveState::Setup));
    assert_eq!(controls, [Control::Start, Control::Stop]);
}

#[test]
fn c22_the_state_follows_set_live_state() {
    let mut playback = Playback::live(Machine::generic_3axis());
    for state in [LiveState::Running, LiveState::Ended, LiveState::Setup] {
        playback.set_live_state(state);
        let ServerMessage::Hello { live, .. } = playback.hello() else {
            panic!("not a Hello");
        };
        assert_eq!(live, Some(state));
    }
}
