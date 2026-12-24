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
