//! The fault stage on its own, without sockets: bytes in, what goes to the firmware and back to the sender out.

use machsim_core::fault::{Fault, FaultKind, Garble, Schedule, Trigger};

use super::state::{SOFT_RESET, State};

fn state_with(faults: Vec<(FaultKind, u64)>) -> State {
    let faults = faults
        .into_iter()
        .enumerate()
        .map(|(index, (kind, line))| Fault {
            id: format!("fault-{index}"),
            kind,
            trigger: Trigger::Line(line),
        })
        .collect();
    State {
        owner: Some(1),
        faults: Schedule::new(faults),
        ..State::default()
    }
}

fn ok_line(state: &mut State, line: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    state.line_done(line, 0, &mut out);
    out
}

#[test]
fn without_faults_every_byte_goes_to_the_firmware_as_before() {
    let mut state = state_with(Vec::new());
    let fed = state.count(b"G0 X1\n?G0 X2\r\n");
    assert_eq!(fed.send, b"G0 X1\n?G0 X2\r\n");
    assert!(fed.reply.is_empty() && !fed.close);
    assert_eq!((state.outstanding, state.counts.started), (2, 2));
}

#[test]
fn an_error_fault_withholds_its_line_and_answers_at_once_when_nothing_is_owed() {
    let mut state = state_with(vec![(FaultKind::Error { code: 3 }, 2)]);
    assert_eq!(state.count(b"G0 X1\n").send, b"G0 X1\n");
    assert_eq!(ok_line(&mut state, b"ok\r\n"), b"ok\r\n");
    let fed = state.count(b"G0 X2\n");
    assert!(fed.send.is_empty(), "the firmware never sees the line");
    assert_eq!(fed.reply, b"error:3\r\n");
    assert_eq!(state.outstanding, 0);
    assert_eq!(
        (
            state.counts.started,
            state.counts.forwarded,
            state.counts.answered
        ),
        (2, 1, 2)
    );
}

#[test]
fn an_error_fault_answers_behind_the_replies_the_firmware_still_owes() {
    let mut state = state_with(vec![(FaultKind::Error { code: 3 }, 3)]);
    let fed = state.count(b"G0 X1\nG0 X2\nG0 X3\n");
    assert_eq!(fed.send, b"G0 X1\nG0 X2\n");
    assert!(fed.reply.is_empty(), "two replies come first");
    assert_eq!(ok_line(&mut state, b"ok\r\n"), b"ok\r\n");
    assert_eq!(
        ok_line(&mut state, b"ok\r\n"),
        b"ok\r\nerror:3\r\n",
        "the injected reply follows the second of the firmware's"
    );
    assert_eq!(state.counts.answered, 3);
}

#[test]
fn the_line_feed_behind_a_withheld_carriage_return_is_withheld_too() {
    let mut state = state_with(vec![(FaultKind::Error { code: 3 }, 1)]);
    let fed = state.count(b"G0 X1\r\nG0 X2\r\n");
    assert_eq!(
        fed.send, b"G0 X2\r\n",
        "a lone line feed would be a blank line the firmware answers"
    );
    assert_eq!(fed.reply, b"error:3\r\n");
    assert_eq!(state.outstanding, 1);
}

#[test]
fn a_drop_forwards_the_first_bytes_and_closes() {
    let mut state = state_with(vec![(FaultKind::Drop { bytes: 4 }, 1)]);
    let fed = state.count(b"$111=4001\nG0 X1\n");
    assert_eq!(fed.send, b"$111");
    assert!(fed.close);
    assert_eq!((state.counts.started, state.counts.forwarded), (1, 1));
    assert_eq!(
        state.partial, 4,
        "the unfinished line is the one the end-of-line rule ends"
    );
    assert!(state.wire.line_reached_firmware());
}

#[test]
fn a_drop_of_no_bytes_closes_before_the_line() {
    let mut state = state_with(vec![(FaultKind::Drop { bytes: 0 }, 1)]);
    let fed = state.count(b"G0 X1\n");
    assert!(fed.send.is_empty() && fed.close);
    assert_eq!((state.counts.started, state.counts.forwarded), (1, 0));
}

#[test]
fn a_drop_longer_than_its_line_forwards_the_line_and_closes() {
    let mut state = state_with(vec![(FaultKind::Drop { bytes: 99 }, 1)]);
    let fed = state.count(b"G0 X1\nG0 X2\n");
    assert_eq!(fed.send, b"G0 X1\n");
    assert!(fed.close);
    assert_eq!(state.outstanding, 1);
}

#[test]
fn a_stuck_run_swallows_every_line_blank_ones_too_but_not_realtime_bytes() {
    let mut state = state_with(vec![
        (FaultKind::Stuck, 2),
        (FaultKind::Error { code: 9 }, 3),
    ]);
    assert_eq!(state.count(b"G0 X1\n").send, b"G0 X1\n");
    let fed = state.count(b"G0 X2\n\nG0 X3\n?!~");
    assert_eq!(fed.send, b"?!~");
    assert_eq!(fed.reply, b"");
    assert_eq!(state.outstanding, 1, "only line 1 is owed");
    let report = serde_json::to_value(state.faults.report()).unwrap();
    assert_eq!(report[0]["detail"]["swallowed"], 2);
    assert_eq!(
        report[1]["fired"], false,
        "a fault behind a stuck line does not fire"
    );
    // The sender's reset ends it, and the next line goes on.
    let fed = state.count(&[SOFT_RESET]);
    assert_eq!(fed.send, [SOFT_RESET]);
    assert_eq!(state.count(b"G0 X4\n").send, b"G0 X4\n");
}

#[test]
fn a_garble_holds_back_the_reply_of_its_line_and_changes_it() {
    let mut state = state_with(vec![(
        FaultKind::Garble(Garble::Flip { byte: 0, bit: 0 }),
        2,
    )]);
    state.count(b"G0 X1\n");
    assert!(!state.wire.holds_for_garble());
    assert_eq!(ok_line(&mut state, b"ok\r\n"), b"ok\r\n");
    state.count(b"G0 X2\n");
    assert!(state.wire.holds_for_garble(), "the next reply is the one");
    assert_eq!(ok_line(&mut state, b"ok\r\n"), b"nk\r\n");
    assert!(!state.wire.holds_for_garble());
    state.count(b"G0 X3\n");
    assert_eq!(ok_line(&mut state, b"ok\r\n"), b"ok\r\n", "it fires once");
}

#[test]
fn a_garble_waits_for_the_reply_of_its_own_line_when_earlier_ones_are_owed() {
    let mut state = state_with(vec![(FaultKind::Garble(Garble::Truncate { byte: 1 }), 2)]);
    state.count(b"G0 X1\nG0 X2\n");
    assert!(!state.wire.holds_for_garble());
    assert_eq!(ok_line(&mut state, b"ok\r\n"), b"ok\r\n");
    assert!(state.wire.holds_for_garble());
    assert_eq!(ok_line(&mut state, b"ok\r\n"), b"o");
}

#[test]
fn a_reset_fault_sends_the_soft_reset_and_keeps_the_line_back_until_the_welcome_line() {
    let mut state = state_with(vec![(FaultKind::Reset, 2)]);
    let fed = state.count(b"G0 X1\nG0 X2\n?");
    assert_eq!(fed.send, [b"G0 X1\n".as_slice(), &[SOFT_RESET]].concat());
    assert_eq!(state.wire.behind_reset, b"G0 X2\n?");
    assert_eq!(
        state.counts.started, 1,
        "the line is counted when it is read again"
    );
    // While the bytes wait, only realtime bytes pass.
    let during = state.owner_bytes(b"G0 X3\n?");
    assert_eq!(during.send, b"?");
    assert_eq!(state.wire.behind_reset, b"G0 X2\n?G0 X3\n");
    // The welcome line releases them, through the stage again: the fault is fired already.
    ok_line(&mut state, b"GrblHAL 1.1f ['$' or '$HELP' for help]\r\n");
    assert!(
        state
            .wire
            .welcome_wait
            .as_ref()
            .is_some_and(|wait| wait.welcomed)
    );
    state.wire.welcome_wait = None;
    let behind = std::mem::take(&mut state.wire.behind_reset);
    let fed = state.owner_bytes(&behind);
    assert_eq!(fed.send, b"G0 X2\n?G0 X3\n");
    assert_eq!((state.counts.started, state.wire.seq), (3, 3));
}

#[test]
fn the_senders_own_reset_cancels_ours_and_forgets_what_is_owed() {
    let mut state = state_with(vec![
        (FaultKind::Reset, 1),
        (FaultKind::Error { code: 3 }, 2),
    ]);
    state.count(b"G0 X1\n");
    assert!(state.wire.welcome_wait.is_some());
    let fed = state.owner_bytes(&[SOFT_RESET]);
    assert_eq!(fed.send, [SOFT_RESET]);
    assert!(state.wire.welcome_wait.is_none() && state.wire.behind_reset.is_empty());
}

#[test]
fn the_content_lines_of_a_reply_nobody_waits_for_go_with_its_ok() {
    // `$121` of a sender that dropped is a read, not an error: the firmware prints the setting, then `ok`.
    let mut state = state_with(Vec::new());
    state.swallow = 1;
    assert_eq!(ok_line(&mut state, b"$121=10.000\r\n"), b"");
    assert_eq!(ok_line(&mut state, b"[VER:1.1f:]\r\n"), b"");
    assert_eq!(
        ok_line(&mut state, b"[MSG:Caution: Unlocked]\r\n"),
        b"[MSG:Caution: Unlocked]\r\n"
    );
    assert_eq!(ok_line(&mut state, b"ok\r\n"), b"");
    assert_eq!(state.swallow, 0);
    assert_eq!(
        ok_line(&mut state, b"$110=5000.000\r\n"),
        b"$110=5000.000\r\n"
    );
}

// ---- spec kthx part D: delays at a line, the lines of the tap, the faults of a fault point ----

use super::fed::Arm;
use super::points::Marker;
use machsim_core::fault::Schedule as FaultSchedule;

fn delay_state(line: u64) -> State {
    state_with(vec![(FaultKind::Delay { ticks: 24_000_000 }, line)])
}

#[test]
fn a_delay_arms_the_tap_before_the_line_end_with_the_number_its_reply_will_have() {
    let mut state = delay_state(3);
    state.count(b"G0 X1\nG0 X2\n");
    let fed = state.count(b"G0 X3\n");
    // The first two replies are owed: the reply to line 3 is the third the firmware writes.
    assert_eq!(
        fed.arms,
        [Arm {
            offset: 5,
            index: 0,
            seq: 3
        }]
    );
    assert_eq!(
        fed.send, b"G0 X3\n",
        "the line itself is sent whole, the arming comes before its end"
    );
    assert!(
        !state.points.holds_next_reply(),
        "two replies are still ahead of it"
    );
}

#[test]
fn replies_that_were_read_move_the_number_of_a_later_delay_and_the_delayed_reply_is_held() {
    let mut state = delay_state(2);
    state.count(b"G0 X1\n");
    let mut out = Vec::new();
    state.line_done(b"ok\r\n", 0, &mut out);
    assert_eq!(out, b"ok\r\n");
    let fed = state.count(b"G0 X2\n");
    assert_eq!(fed.arms[0].seq, 2, "one reply was read, none is owed");
    assert!(state.points.holds_next_reply());
    let mut out = Vec::new();
    state.line_done(b"ok\r\n", 0, &mut out);
    assert!(out.is_empty(), "the reply is held: {out:?}");
    assert!(state.points.holding());
    assert_eq!((state.outstanding, state.counts.answered), (0, 2));
}

#[test]
fn a_line_of_the_tap_is_never_forwarded_and_is_remembered_for_the_broker() {
    let mut state = state_with(Vec::new());
    let mut out = Vec::new();
    state.line_done(b"\x01machsim-tap fault 2\r\n", 0, &mut out);
    state.line_done(b"\x01machsim-tap ack\r\n", 0, &mut out);
    assert_eq!(out, b"");
    assert_eq!(state.points.markers, [Marker::Fault(2)]);
    assert_eq!(state.points.acks, 1);
}

#[test]
fn a_fault_of_a_fault_point_that_waits_for_the_next_line_applies_to_it_and_keeps_its_line() {
    let mut state = state_with(vec![(FaultKind::Error { code: 3 }, 9)]);
    // The point fired at the third line; the error is for the line that starts after it, not for line 9.
    state.wire.seq = 3;
    state.faults.fire(0, 3, serde_json::json!({}));
    state.points.next_line.push_back(0);
    let fed = state.count(b"G0 X1\n");
    assert!(fed.send.is_empty(), "the line is not forwarded");
    assert_eq!(fed.reply, b"error:3\r\n");
    let report = serde_json::to_value(state.faults.report()).unwrap();
    assert_eq!(report[0]["line"], 3, "the line the fault fired at stays");
    assert_eq!(report[0]["detail"]["replied"], "error:3");
}

#[test]
fn a_garble_of_a_fault_point_applies_to_the_next_reply_whatever_is_owed() {
    let mut state = state_with(Vec::new());
    state.faults = FaultSchedule::new(vec![Fault {
        id: "g".to_owned(),
        kind: FaultKind::Garble(Garble::Flip { byte: 0, bit: 0 }),
        trigger: Trigger::Time(32_000_000),
    }]);
    state.faults.fire(0, 2, serde_json::json!({}));
    state
        .wire
        .arm_garble_at_next_reply(0, Garble::Flip { byte: 0, bit: 0 });
    assert!(state.wire.holds_for_garble());
    let out = ok_line(&mut state, b"ok\r\n");
    assert_eq!(out, b"nk\r\n");
}

#[test]
fn a_garble_of_a_fault_point_is_for_the_next_reply_even_when_a_line_garble_waits_behind_other_replies()
 {
    // Line 3 is garbled; its reply is the third. A garble of a fault point arms now and is for the very next reply.
    let mut state = state_with(vec![
        (FaultKind::Garble(Garble::Flip { byte: 0, bit: 0 }), 3),
        (FaultKind::Garble(Garble::Truncate { byte: 1 }), 99),
    ]);
    state.count(b"G0 X1\nG0 X2\nG0 X3\n");
    state.faults.fire(1, 1, serde_json::json!({}));
    state
        .wire
        .arm_garble_at_next_reply(1, Garble::Truncate { byte: 1 });
    assert!(state.wire.holds_for_garble());
    assert_eq!(
        ok_line(&mut state, b"ok\r\n"),
        b"o",
        "the point's garble: the first reply"
    );
    assert_eq!(
        ok_line(&mut state, b"ok\r\n"),
        b"ok\r\n",
        "nothing for the second"
    );
    assert!(state.wire.holds_for_garble());
    assert_eq!(
        ok_line(&mut state, b"ok\r\n"),
        b"nk\r\n",
        "the line's garble: the third"
    );
}

#[test]
fn the_text_of_a_line_that_waits_for_an_input_is_logged_once() {
    use machsim_core::pin::Pin;
    let mut state = state_with(vec![(
        FaultKind::Input {
            pin: Pin::Door,
            level: machsim_core::fault::Level::On,
            duration: None,
        },
        1,
    )]);
    let fed = state.count(b"G1 X30\n");
    assert!(fed.send.is_empty(), "the line waits for the tap");
    // The tap pressed the input: the held bytes are read again, through the stage.
    state.wire.welcome_wait = None;
    let behind = std::mem::take(&mut state.wire.behind_reset);
    state.owner_bytes(&behind);
    let (items, _) = state.activity.since(0);
    assert!(
        items.iter().any(
            |item| matches!(item, crate::activity::Item::Line { text, .. } if text == "G1 X30")
        ),
        "{items:?}"
    );
}

/// A status request that the sender wrote in the same stretch as the line that waits for the tap is realtime: it goes to
/// the firmware at once, as it does when it comes in a stretch of its own (a sender that polls with `?` must be answered
/// while its line waits for the machine to come to rest).
#[test]
fn a_realtime_byte_behind_the_line_that_waits_for_an_input_goes_on_at_once() {
    use machsim_core::pin::Pin;
    let mut state = state_with(vec![(
        FaultKind::Input {
            pin: Pin::Door,
            level: machsim_core::fault::Level::On,
            duration: None,
        },
        1,
    )]);
    let fed = state.owner_bytes(b"G1 X30\n?G1 X40\n?");
    assert_eq!(fed.send, b"??", "both status requests go on");
    assert_eq!(
        state.wire.behind_reset, b"G1 X30\nG1 X40\n",
        "the text waits"
    );
    assert_eq!(state.status_wanted, 2);
}

#[test]
fn a_realtime_byte_behind_the_line_that_waits_for_our_reset_goes_on_at_once() {
    let mut state = state_with(vec![(FaultKind::Reset, 1)]);
    let fed = state.owner_bytes(b"G1 X30\n?");
    assert_eq!(fed.send, [SOFT_RESET, b'?']);
    assert_eq!(state.wire.behind_reset, b"G1 X30\n");
}
