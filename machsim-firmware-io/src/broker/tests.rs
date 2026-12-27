use super::state::SOFT_RESET;
use super::*;
use crate::query::{Capture, Expect};
use std::net::TcpListener;
use std::time::Instant;

#[test]
fn idle_with_a_block_still_queued_is_not_at_rest_and_idle_with_an_empty_planner_is() {
    let mut state = State::default();
    let mut out = Vec::new();
    assert!(!state.at_rest(), "no report yet");
    state.line_done(
        b"<Idle|MPos:0.000,0.000,0.000|Bf:100,1023|FS:0,0>",
        0,
        &mut out,
    );
    assert!(state.at_rest());
    // The move was accepted but the stepper has not started: the report says Idle with a block queued.
    state.line_done(
        b"<Idle|MPos:0.000,0.000,0.000|Bf:99,1023|FS:0,0>",
        0,
        &mut out,
    );
    assert!(!state.at_rest());
    state.line_done(
        b"<Run|MPos:0.000,1.000,0.000|Bf:99,1023|FS:78,0>",
        0,
        &mut out,
    );
    assert!(!state.at_rest());
    assert_eq!(state.position.as_deref(), Some("MPos:0.000,1.000,0.000"));
    state.line_done(
        b"<Idle|MPos:0.000,500.000,0.000|Bf:100,1023|FS:0,0>",
        0,
        &mut out,
    );
    assert!(state.at_rest());
    state.line_done(b"<Alarm|MPos:0.000,5.000,0.000|Bf:99,1023>", 0, &mut out);
    assert!(state.at_rest());
}

#[test]
fn a_carriage_return_and_line_feed_pair_ends_one_line() {
    let mut state = State::default();
    state.count(b"G0 X1\r\nG0 X2\n");
    assert_eq!((state.outstanding, state.counts.started), (2, 2));
}

#[test]
fn a_blank_line_is_answered_but_not_a_started_line() {
    let mut state = State::default();
    state.count(b"G0 X1\n\n   \n");
    assert_eq!((state.outstanding, state.counts.started), (3, 1));
}

#[test]
fn realtime_bytes_do_not_start_a_line_and_a_split_line_counts_once() {
    let mut state = State::default();
    state.count(b"?G0 ");
    state.count(b"~X1");
    assert_eq!((state.partial, state.outstanding), (4, 0));
    state.count(b"\n");
    assert_eq!(
        (state.partial, state.outstanding, state.counts.started),
        (0, 1, 1)
    );
}

#[test]
fn while_lines_are_held_only_realtime_bytes_pass_and_the_rest_is_counted_on_release() {
    let mut state = State {
        hold: Hold::Held,
        ..State::default()
    };
    assert_eq!(state.owner_bytes(b"G1 X1\n?G1 X2\n").send, b"?");
    assert_eq!((state.outstanding, state.counts.started), (0, 0));
    assert_eq!(state.held, b"G1 X1\nG1 X2\n");
    state.hold = Hold::Off;
    let held = std::mem::take(&mut state.held);
    state.count(&held);
    assert_eq!((state.outstanding, state.counts.started), (2, 2));
}

#[test]
fn a_state_is_quiet_without_an_owner_or_when_the_owner_has_nothing_on_its_way() {
    let mut state = State::default();
    assert!(state.is_quiet());
    state.owner = Some(1);
    assert!(state.is_quiet());
    state.count(b"G0 X1");
    assert!(!state.is_quiet(), "a line half written");
    state.count(b"\n");
    assert!(!state.is_quiet(), "a line unanswered");
    state.outstanding = 0;
    assert!(state.is_quiet());
    state.swallow = 1;
    assert!(!state.is_quiet(), "an answer still to be dropped");
}

/// A broker over a loopback pair; the second stream is the firmware's end.
fn pair() -> (Arc<Shared>, TcpStream) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let upstream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (firmware, _) = listener.accept().unwrap();
    let broker = Broker::start(upstream).unwrap();
    // The broker handle is dropped with the test; the threads end when the connection does.
    let shared = broker.shared();
    std::mem::forget(broker);
    (shared, firmware)
}

/// A sender the test can read: what the broker wrote to it.
#[derive(Clone, Default)]
struct Received(Arc<Mutex<Vec<u8>>>);

impl Write for Received {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn who() -> Connected {
    Connected {
        via: Via::Tcp,
        peer: "test".to_owned(),
    }
}

fn read_exactly(stream: &mut TcpStream, length: usize) -> Vec<u8> {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes).unwrap();
    bytes
}

#[test]
fn a_soft_reset_of_the_sender_forgets_the_lines_the_firmware_drops() {
    let mut state = State {
        owner: Some(1),
        ..State::default()
    };
    state.count(b"G4 P5\nG1 X1\nG1 X");
    assert!(!state.is_quiet());
    state.count(&[SOFT_RESET]);
    assert_eq!((state.outstanding, state.partial), (0, 0));
    assert!(state.is_quiet());
    state.count(b"$$\n");
    assert_eq!(state.outstanding, 1, "lines after the reset count again");
}

#[test]
fn a_soft_reset_during_a_hold_drops_the_held_lines_and_passes_through() {
    let mut state = State {
        hold: Hold::Held,
        outstanding: 2,
        ..State::default()
    };
    assert_eq!(state.owner_bytes(b"G1 X1\n\x18G1 X2\n").send, [SOFT_RESET]);
    assert_eq!(state.outstanding, 0);
    assert_eq!(state.held, b"G1 X2\n");
}

#[test]
fn the_part_of_a_firmware_line_held_back_while_a_capture_ended_is_not_lost() {
    let (shared, _firmware) = pair();
    let received = Received::default();
    let id = shared.register(Box::new(received.clone()), who());
    shared.client_wrote(id, b"?");
    shared.lock().capture = Some(Capture::finished_for_test());
    let (mut line, mut sent) = (Vec::new(), 0);
    shared.firmware_wrote(b"o", &mut line, &mut sent);
    assert!(
        received.0.lock().unwrap().is_empty(),
        "held while the capture is set"
    );
    shared.lock().capture = None;
    shared.firmware_wrote(b"k\r\n", &mut line, &mut sent);
    assert_eq!(*received.0.lock().unwrap(), b"ok\r\n");
}

#[test]
fn lines_written_during_a_hold_by_a_sender_that_leaves_still_reach_the_firmware() {
    let (shared, mut firmware) = pair();
    let id = shared.register(Box::new(Received::default()), who());
    shared.client_wrote(id, b"?");
    let _ = read_exactly(&mut firmware, 1);
    shared.lock().hold = Hold::Held;
    shared.client_wrote(id, b"G0 X10\nM3");
    shared.client_left(id);
    assert_eq!(
        shared.lock().counts.started,
        1,
        "the unfinished line is not a started line"
    );
    shared.release_hold();
    assert_eq!(read_exactly(&mut firmware, 11), b"G0 X10\nM3#\n");
    let state = shared.lock();
    // The held line G0 X10 is unanswered until the firmware's ok; `#` is the one answer to drop.
    assert_eq!((state.outstanding, state.partial, state.swallow), (1, 0, 1));
}

#[test]
fn answers_to_the_lines_of_a_sender_that_left_reach_neither_the_next_sender_nor_its_log() {
    let (shared, _firmware) = pair();
    let first = shared.register(Box::new(Received::default()), who());
    shared.client_wrote(first, b"G0 X1\nG0 X2\nG0 X3\nG0 X");
    shared.client_left(first);
    let received = Received::default();
    let second = shared.register(Box::new(received.clone()), who());
    shared.client_wrote(second, b"G1 X5\n");
    let (mut line, mut sent) = (Vec::new(), 0);
    // Three answers to the first sender's lines, one for the `#` that ended its half line, then the second sender's.
    shared.firmware_wrote(
        b"ok\r\nok\r\nok\r\nerror:3\r\nerror:22\r\n",
        &mut line,
        &mut sent,
    );
    assert_eq!(*received.0.lock().unwrap(), b"error:22\r\n");
    let state = shared.lock();
    let answers: Vec<_> = state
        .activity
        .since(0)
        .0
        .into_iter()
        .filter_map(|item| match item {
            crate::activity::Item::Answer { n, answer } => Some((n, answer)),
            _ => None,
        })
        .collect();
    assert_eq!(answers, [(4, "error:22".to_owned())]);
    assert_eq!((state.swallow, state.outstanding), (0, 0));
}

/// A sender that never reads: its writes block until `release` is set.
struct Stuck {
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl Write for Stuck {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let (flag, signal) = &*self.release;
        let mut released = flag.lock().unwrap();
        while !*released {
            released = signal.wait(released).unwrap();
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_sender_that_never_reads_does_not_hold_the_state_of_the_broker() {
    let (shared, _firmware) = pair();
    let owner = shared.register(Box::new(Received::default()), who());
    shared.client_wrote(owner, b"?");
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let stuck = shared.register(
        Box::new(Stuck {
            release: Arc::clone(&release),
        }),
        who(),
    );
    // The busy answer to the second sender blocks on its sink, as a full socket buffer does.
    let writer = Arc::clone(&shared);
    let blocked = thread::spawn(move || writer.client_wrote(stuck, b"x"));
    thread::sleep(Duration::from_millis(200));
    let (sender, done) = std::sync::mpsc::channel();
    let prober = Arc::clone(&shared);
    thread::spawn(move || {
        drop(prober.lock());
        sender.send(()).ok();
    });
    let free = done.recv_timeout(Duration::from_secs(2)).is_ok();
    // Let the blocked write go whatever the result, so that no thread is left behind.
    *release.0.lock().unwrap() = true;
    release.1.notify_all();
    blocked.join().unwrap();
    assert!(
        free,
        "the state lock was held during a write to a sender that does not read"
    );
}

#[test]
fn peers_that_write_without_owning_the_port_are_refused_and_closed_so_a_new_sender_gets_it_after_the_owner_leaves()
 {
    let (shared, _firmware) = pair();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let connect = |shared: &Arc<Shared>| {
        let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let (stream, address) = listener.accept().unwrap();
        shared.attach_tcp(stream, address.to_string());
        peer
    };
    let mut owner = connect(&shared);
    owner.write_all(b"?").unwrap();
    let wait = |condition: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(5);
        while !condition() && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(condition(), "not reached in 5 s");
    };
    wait(&|| shared.lock().owner.is_some());
    // Far more peers than the limit each write once: every one is told it is busy, then disconnected.
    for _ in 0..3 * MAX_TCP_SENDERS {
        let mut peer = connect(&shared);
        peer.write_all(b"G0 X1\n").unwrap();
        let mut text = Vec::new();
        peer.read_to_end(&mut text).unwrap();
        assert_eq!(text, BUSY, "told it is busy and closed");
    }
    wait(&|| shared.lock().closers.len() == 1);
    // Only the owner has written: a refused peer's entry goes when its reader ends, after its closer.
    wait(&|| shared.lock().written.len() == 1);
    // The owner leaves; the next sender that writes owns the port.
    drop(owner);
    wait(&|| shared.lock().owner.is_none());
    let mut next = connect(&shared);
    next.write_all(b"?").unwrap();
    wait(&|| shared.lock().owner.is_some());
    let mut byte = [0_u8; 1];
    next.set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    assert!(
        next.read(&mut byte).is_err(),
        "the new owner is not told it is busy"
    );
}

#[test]
fn more_idle_connections_than_the_limit_make_room_for_the_newest_and_never_for_the_owner() {
    let (shared, _firmware) = pair();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut peers = Vec::new();
    for index in 0..=MAX_TCP_SENDERS {
        let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, address) = listener.accept().unwrap();
        shared.attach_tcp(stream, address.to_string());
        if index == 0 {
            // The first connection writes and owns the machine: it is not the one that makes room.
            let mut peer_writer = peer.try_clone().unwrap();
            peer_writer.write_all(b"?").unwrap();
            let end = Instant::now() + Duration::from_secs(5);
            while !shared.lock().written.contains(&1) && Instant::now() < end {
                thread::sleep(Duration::from_millis(5));
            }
        }
        peers.push(peer);
    }
    assert_eq!(shared.lock().closers.len(), MAX_TCP_SENDERS);
    // The second connection (the oldest idle one) was disconnected; the owner and the newest are there.
    let mut byte = [0_u8; 1];
    peers[1]
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    assert_eq!(
        peers[1].read(&mut byte).unwrap(),
        0,
        "the idle one was kept"
    );
    assert!(shared.lock().closers.contains_key(&1));
    assert!(
        shared
            .lock()
            .closers
            .contains_key(&(MAX_TCP_SENDERS as u64 + 1))
    );
}

/// Review finding (spec anjs, c27 under load): during a homing cycle the firmware answers no status request and, when the
/// cycle ends, one report for every request that came meanwhile, so the broker's own full report and the sender's `?`
/// share one line, which the broker's query took for itself and the sender waited for in vain.
#[test]
fn one_report_for_the_brokers_request_and_the_senders_question_reaches_both() {
    let (shared, _firmware) = pair();
    let received = Received::default();
    let id = shared.register(Box::new(received.clone()), who());
    shared.lock().capture = Some(Capture::new(Expect::Status));
    shared.client_wrote(id, b"?");
    let (mut line, mut sent) = (Vec::new(), 0);
    shared.firmware_wrote(
        b"<Idle|MPos:0.000,0.000,0.000|FS:0,0|FW:grblHAL>\r\n",
        &mut line,
        &mut sent,
    );
    assert_eq!(
        *received.0.lock().unwrap(),
        b"<Idle|MPos:0.000,0.000,0.000|FS:0,0|FW:grblHAL>\r\n",
        "the sender's `?` is answered"
    );
    assert_eq!(shared.lock().capture.as_ref().unwrap().done(), Some(true));
}

#[test]
fn a_report_the_sender_has_had_is_not_given_to_it_twice() {
    let (shared, _firmware) = pair();
    let received = Received::default();
    let id = shared.register(Box::new(received.clone()), who());
    shared.client_wrote(id, b"?");
    let (mut line, mut sent) = (Vec::new(), 0);
    shared.firmware_wrote(b"<Idle|MPos:0.000>\r\n", &mut line, &mut sent);
    shared.lock().capture = Some(Capture::new(Expect::Status));
    shared.firmware_wrote(b"<Idle|MPos:0.000|FW:grblHAL>\r\n", &mut line, &mut sent);
    assert_eq!(*received.0.lock().unwrap(), b"<Idle|MPos:0.000>\r\n");
    assert_eq!(shared.lock().capture.as_ref().unwrap().done(), Some(true));
}

#[test]
fn a_soft_reset_of_the_new_owner_forgets_an_answer_that_will_never_come() {
    let (shared, _firmware) = pair();
    shared.lock().swallow = 1;
    let id = shared.register(Box::new(Received::default()), who());
    shared.client_wrote(id, &[SOFT_RESET]);
    let state = shared.lock();
    assert_eq!(state.swallow, 0);
    assert!(state.is_quiet());
}

#[test]
fn an_ok_for_the_new_owner_in_the_read_of_a_swallowed_error_reaches_it() {
    let (shared, _firmware) = pair();
    let received = Received::default();
    let id = shared.register(Box::new(received.clone()), who());
    shared.client_wrote(id, b"G4 P0\n");
    shared.lock().swallow = 1;
    let (mut line, mut sent) = (Vec::new(), 0);
    shared.firmware_wrote(b"error:3\r\nok\r\n", &mut line, &mut sent);
    assert_eq!(*received.0.lock().unwrap(), b"ok\r\n");
    let state = shared.lock();
    assert_eq!((state.swallow, state.outstanding), (0, 0));
}

#[test]
fn a_status_line_while_an_answer_is_dropped_still_reaches_the_owner() {
    let (shared, _firmware) = pair();
    let received = Received::default();
    let id = shared.register(Box::new(received.clone()), who());
    shared.client_wrote(id, b"?");
    shared.lock().swallow = 1;
    let (mut line, mut sent) = (Vec::new(), 0);
    shared.firmware_wrote(b"<Idle|MPos:0.000>\r\nerr", &mut line, &mut sent);
    shared.firmware_wrote(b"or:3\r\n", &mut line, &mut sent);
    assert_eq!(*received.0.lock().unwrap(), b"<Idle|MPos:0.000>\r\n");
    assert_eq!(shared.lock().swallow, 0);
}

#[test]
fn what_the_sender_wrote_during_a_hold_goes_to_the_firmware_before_what_it_writes_after_it() {
    let (shared, mut firmware) = pair();
    let id = shared.register(Box::new(Received::default()), who());
    shared.lock().hold = Hold::Held;
    shared.client_wrote(id, b"G1 X1\n");
    shared.release_hold();
    shared.client_wrote(id, b"G1 X2\n");
    assert_eq!(read_exactly(&mut firmware, 12), b"G1 X1\nG1 X2\n");
}

fn faults_at(kind: machsim_core::fault::FaultKind, line: u64) -> machsim_core::fault::Schedule {
    use machsim_core::fault::{Fault, Schedule, Trigger};
    Schedule::new(vec![Fault {
        id: "fault-0".to_owned(),
        kind,
        trigger: Trigger::Line(line),
    }])
}

/// Review finding: bytes of a sender that were already queued on its socket when a `drop` fault closed it are read after
/// the close, and must not reach the firmware or be counted.
#[test]
fn what_a_sender_writes_after_a_drop_fault_closed_it_is_ignored() {
    use machsim_core::fault::FaultKind;
    let (shared, mut firmware) = pair();
    shared.lock().faults = faults_at(FaultKind::Drop { bytes: 0 }, 2);
    let id = shared.register(Box::new(Received::default()), who());
    assert!(shared.client_wrote(id, b"G0 X1\nG0 X2\n"));
    assert!(!shared.client_wrote(id, b"G0 X3\n"));
    assert_eq!(
        shared.lock().counts.started,
        2,
        "the late line is not counted"
    );
    // The marker comes after anything the late line would have sent.
    shared.send_upstream(b"#");
    assert_eq!(read_exactly(&mut firmware, 7), b"G0 X1\n#");
}

/// Review finding: a `drop` fault met while lines are released (a dump's hold, the wait for a welcome line) closes the
/// sender as well, and the pty bridge, which cannot see the return value, must be told.
#[test]
fn a_drop_fault_met_on_release_marks_the_sender_closed_for_its_bridge() {
    use machsim_core::fault::FaultKind;
    let (shared, _firmware) = pair();
    shared.lock().faults = faults_at(FaultKind::Drop { bytes: 0 }, 1);
    let id = shared.register(Box::new(Received::default()), who());
    shared.lock().hold = Hold::Held;
    shared.client_wrote(id, b"G0 X1\n");
    assert!(!shared.fault_closed(id));
    shared.release_hold();
    assert!(shared.fault_closed(id));
    shared.client_left(id);
    assert!(!shared.fault_closed(id), "a sender that left is forgotten");
}

/// Review finding: the replies of the broker's own `?` (the wait for the end of a run or a reset) are the sender's to
/// see only when it asked for a report itself.
#[test]
fn the_report_for_the_brokers_own_question_does_not_reach_the_sender() {
    let (shared, _firmware) = pair();
    let received = Received::default();
    let id = shared.register(Box::new(received.clone()), who());
    shared.client_wrote(id, b"$$\n");
    shared.ask_status_silently();
    let (mut line, mut sent) = (Vec::new(), 0);
    shared.firmware_wrote(b"<Idle|MPos:0.0", &mut line, &mut sent);
    shared.firmware_wrote(b"00>\r\n", &mut line, &mut sent);
    assert!(received.0.lock().unwrap().is_empty());
    assert!(shared.lock().at_rest(), "the state word is remembered");
    // A report the sender asked for goes to it.
    shared.client_wrote(id, b"?");
    shared.firmware_wrote(b"<Idle|MPos:0.000>\r\n", &mut line, &mut sent);
    assert_eq!(*received.0.lock().unwrap(), b"<Idle|MPos:0.000>\r\n");
}

/// Review finding: a restart is under way until `rearm` has finished, so `start_over` must keep the guard.
#[test]
fn a_new_run_keeps_the_restart_guard_until_the_restart_ends() {
    let mut state = State::default();
    state.wire.restarting = true;
    state.start_over(machsim_core::fault::Schedule::default());
    assert!(state.wire.restarting);
}

#[test]
fn a_delay_at_a_fault_point_counts_the_ack_of_its_arm_so_that_later_waits_are_real() {
    use machsim_core::fault::{Fault, FaultKind, Schedule, Trigger};
    let (shared, _firmware) = pair();
    shared.lock().faults = Schedule::new(vec![Fault {
        id: "d".to_owned(),
        kind: FaultKind::Delay { ticks: 100 },
        trigger: Trigger::Time(1),
    }]);
    shared.act_on(vec![points::Marker::Fault(0)]);
    let state = shared.lock();
    assert_eq!(
        state.points.acks_wanted, 1,
        "the tap answers the arm with an ack"
    );
    assert_eq!(state.points.acks, 0);
}

#[test]
fn the_reader_thread_does_not_wait_for_an_ack_when_bytes_behind_a_reset_carry_a_delay() {
    use machsim_core::fault::{Fault, FaultKind, Schedule, Trigger};
    let (shared, _firmware) = pair();
    let received = Received::default();
    let id = shared.register(Box::new(received), who());
    shared.client_wrote(id, b"?");
    {
        let mut state = shared.lock();
        state.faults = Schedule::new(vec![Fault {
            id: "d".to_owned(),
            kind: FaultKind::Delay { ticks: 100 },
            trigger: Trigger::Line(1),
        }]);
        state.wire.welcome_wait = Some(wire::Wait {
            welcomed: true,
            ..wire::Wait::for_welcome()
        });
        state.wire.behind_reset = b"G1 X1\n".to_vec();
    }
    // The `ack` of the `arm` can only be read by the thread that calls this: it must not wait for it (5 s).
    let began = Instant::now();
    shared.release_welcome();
    assert!(
        began.elapsed() < Duration::from_secs(2),
        "the reader thread waited for an ack: {:?}",
        began.elapsed()
    );
}
