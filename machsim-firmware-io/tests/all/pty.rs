//! Criteria 12 and 13 (pty and one sender at a time) and 14 to 17 end to end with the stand-in.

use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc;
use std::time::Duration;

use machsim_firmware_io::rebase_idle;

use crate::support::{Sender, start_stand_in};

/// Reads a line from `reader` on a thread so that a hang fails the test instead of blocking it.
fn line_of(mut reader: impl BufRead + Send + 'static) -> (String, impl BufRead + Send) {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        sender.send((line, reader)).unwrap();
    });
    receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("no line from the pty")
}

#[test]
fn c12_a_program_on_the_pty_gets_the_same_reply_as_over_tcp() {
    let (simulator, _) = start_stand_in("c12");
    let slave = simulator.listen_pty().unwrap();
    assert!(slave.starts_with("/dev/"), "{}", slave.display());
    let mut port = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&slave)
        .unwrap();
    port.write_all(b"$I\n").unwrap();
    let reader = BufReader::new(port.try_clone().unwrap());
    let (first, reader) = line_of(reader);
    assert!(first.starts_with("[VER:"), "{first:?}");
    let (second, reader) = line_of(reader);
    assert!(second.starts_with("[OPT:"), "{second:?}");
    let (third, _) = line_of(reader);
    assert_eq!(third, "ok\r\n");
}

#[test]
fn c13_the_second_sender_is_refused_and_the_first_is_not_disturbed() {
    let (simulator, _) = start_stand_in("c13");
    let address = simulator.listen_tcp(0).unwrap();
    let slave = simulator.listen_pty().unwrap();
    let mut first = Sender::connect(address);
    assert_eq!(first.line("G0 X1").len(), 1);

    let mut port = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&slave)
        .unwrap();
    port.write_all(b"G0 X5\n").unwrap();
    let (refusal, _) = line_of(BufReader::new(port.try_clone().unwrap()));
    assert!(refusal.starts_with("[MSG:busy"), "{refusal:?}");
    assert!(!refusal.starts_with("ok"));

    assert!(
        first.status().starts_with("<Idle|MPos:1.000,"),
        "the first sender never moved to X5"
    );
    assert_eq!(first.line("G0 X2").len(), 1);
}

#[test]
fn c13_the_pty_is_free_again_after_its_sender_leaves() {
    let (simulator, _) = start_stand_in("c13b");
    let slave = simulator.listen_pty().unwrap();
    {
        let mut port = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&slave)
            .unwrap();
        port.write_all(b"G0 X1\n").unwrap();
        let (reply, _) = line_of(BufReader::new(port.try_clone().unwrap()));
        assert_eq!(reply, "ok\r\n");
    }
    std::thread::sleep(Duration::from_millis(500));
    let mut tcp = Sender::connect(simulator.listen_tcp(0).unwrap());
    assert_eq!(tcp.line("G0 X2").len(), 1);
}

/// The processed stream of a run of three lines with `pause` between the second and the third.
fn processed(name: &str, pause: Duration, program: [&str; 3]) -> String {
    let (mut simulator, events) = start_stand_in(name);
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    sender.line(program[0]);
    sender.line(program[1]);
    std::thread::sleep(pause);
    sender.line(program[2]);
    drop(sender);
    simulator.stop(Duration::from_secs(5)).unwrap();
    rebase_idle(&std::fs::read_to_string(events).unwrap(), 16_000_000).unwrap()
}

#[test]
fn c14_c15_a_pause_of_the_sender_does_not_change_the_processed_stream() {
    let program = ["G0 X1", "G0 X0", "G0 Y1"];
    let quick = processed("c14a", Duration::ZERO, program);
    let slow = processed("c14b", Duration::from_millis(1500), program);
    assert_eq!(quick, slow);
    assert!(!quick.contains(" I "));
    // 1 s gap before each of the three lines (the first after the one-second start-up): ticks of the steps differ by it.
    let first_step: u64 = quick
        .lines()
        .next()
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(first_step >= 16_000_000, "{first_step}");
}

#[test]
fn c16_a_dwell_keeps_its_two_seconds() {
    let a = processed("c16a", Duration::ZERO, ["G0 X1", "G4 P2", "G0 X0"]);
    let b = processed(
        "c16b",
        Duration::from_millis(800),
        ["G0 X1", "G4 P2", "G0 X0"],
    );
    assert_eq!(a, b);
    let ticks: Vec<u64> = a
        .lines()
        .map(|l| l.split(' ').next().unwrap().parse().unwrap())
        .collect();
    let gap = ticks.windows(2).map(|w| w[1] - w[0]).max().unwrap();
    // The dwell (32 000 000 ticks) plus the one-second gap before the line after it, never less than the dwell.
    assert!(gap >= 32_000_000, "{gap}");
}

#[test]
fn c17_a_tool_change_wait_is_an_idle_gap() {
    let run = |name: &str, wait: Duration| {
        let (mut simulator, events) = start_stand_in(name);
        let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
        sender.line("T1 M6");
        while !sender.status().starts_with("<Tool") {}
        std::thread::sleep(wait);
        sender.raw(b"~");
        sender.line("M3 S12000");
        drop(sender);
        simulator.stop(Duration::from_secs(5)).unwrap();
        rebase_idle(&std::fs::read_to_string(events).unwrap(), 16_000_000).unwrap()
    };
    assert_eq!(
        run("c17a", Duration::ZERO),
        run("c17b", Duration::from_secs(3))
    );
}
