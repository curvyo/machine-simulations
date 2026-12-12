//! Spec 8s5x criteria 3, 14 and 15 at the library level: the sender numbers the program, the event file starts with the
//! program block, and the idle rebasing keeps a `L` marker on the tick of its step. Run against the stand-in.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use machsim_firmware_io::{Config, Error, Simulator, number_lines, rebase_idle, send_program};

use crate::support::{Sender, config, root, scratch, stand_in};

fn spike() -> String {
    std::fs::read_to_string(root().join("tests/fixtures/grblhal-3axis.nc")).unwrap()
}

/// Starts the stand-in with `program` as the event file's block, sends it, returns what the firmware received and the
/// event file.
fn run(name: &str, program: &str) -> (Vec<String>, String) {
    let events = scratch(name).join("events.txt");
    let mut simulator = Simulator::start(&Config {
        program: Some(program.to_owned()),
        ..config(stand_in(), &events)
    })
    .unwrap();
    send_program(
        simulator.listen_tcp(0).unwrap(),
        program,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(simulator.wait_idle(Duration::from_secs(10)));
    simulator.stop(Duration::from_secs(5)).unwrap();
    let received = std::fs::read_to_string(format!("{}.received", events.display())).unwrap();
    (
        // The first line is the empty one that synchronises the firmware before the setup.
        received
            .lines()
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect(),
        std::fs::read_to_string(&events).unwrap(),
    )
}

#[test]
fn c3_the_firmware_receives_every_line_numbered_and_the_setup_line_without_n() {
    let program = spike();
    let (received, _) = run("c3-spike", &program);
    assert_eq!(received[0], "$341=0");
    let sent = &received[1..];
    assert_eq!(sent.len(), 37, "none of the 37 lines is blank");
    for (index, original) in program.lines().enumerate() {
        assert_eq!(sent[index], format!("N{} {original}", index + 1));
    }
    assert_eq!(
        sent[0],
        "N1 (grblHAL 3-axis spike program: tool change, spindle, coolant, pocket, drill cycle, arc)"
    );
    assert_eq!(sent[6], "N7 G0 Z5");
    assert_eq!(sent[36], "N37 M30");
}

#[test]
fn c3_blank_lines_count_but_are_not_sent_and_an_own_n_word_is_replaced() {
    let (received, _) = run("c3-blank", "G1 X10\n\nN500 G1 X0\n");
    assert_eq!(received, ["$341=0", "N1 G1 X10", "N3 G1 X0"]);
}

#[test]
fn c3_a_line_over_240_bytes_or_a_program_over_100_000_lines_sends_nothing() {
    let address = "127.0.0.1:9".parse().unwrap();
    let long = format!("G0 X1\n{}\n", "x".repeat(241));
    let error = send_program(address, &long, &AtomicBool::new(false)).unwrap_err();
    assert!(
        matches!(
            error,
            Error::LineTooLong {
                line: 2,
                bytes: 241
            }
        ),
        "{error}"
    );
    assert!(error.to_string().contains("line 2"), "{error}");
    let many = "G0\n".repeat(100_001);
    let error = send_program(address, &many, &AtomicBool::new(false)).unwrap_err();
    assert!(
        matches!(error, Error::ProgramTooLong { lines: 100_001 }),
        "{error}"
    );
    assert!(error.to_string().contains("100001"), "{error}");
    assert!(number_lines(&"G0\n".repeat(100_000)).is_ok());
}

#[test]
fn c14_the_event_file_starts_with_the_program_block_then_the_firmware_lines() {
    let program = spike();
    let (_, events) = run("c14-block", &program);
    let rows: Vec<&str> = events.lines().collect();
    for (index, original) in program.lines().enumerate() {
        assert_eq!(rows[index], format!("0 G {} {original}", index + 1));
    }
    assert!(
        rows[37].ends_with(" I 1"),
        "the firmware's own first line follows the block: {}",
        rows[37]
    );
}

#[test]
fn c14_the_stand_in_writes_l_before_the_first_step_of_each_moving_line() {
    let (_, events) = run("c14-l", "G0 X1\nM3 S100\nG0 X0\nG0 X0\nG0 Y1\n");
    let marks: Vec<String> = events
        .lines()
        .filter(|row| row.split_whitespace().nth(1) == Some("L"))
        .map(|row| row.split_whitespace().last().unwrap().to_owned())
        .collect();
    assert_eq!(marks, ["1", "3", "5"], "line 4 makes no step");
}

/// Three numbered lines with `pause` between the second and the third, rebased with a one-second gap.
fn processed(name: &str, pause: Duration) -> String {
    let events = scratch(name).join("events.txt");
    let mut simulator = Simulator::start(&config(stand_in(), &events)).unwrap();
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    sender.line("N1 G0 X1");
    sender.line("N2 G0 X0");
    std::thread::sleep(pause);
    sender.line("N3 G0 Y1");
    drop(sender);
    simulator.stop(Duration::from_secs(5)).unwrap();
    rebase_idle(&std::fs::read_to_string(events).unwrap(), 16_000_000).unwrap()
}

#[test]
fn c15_a_pause_of_the_sender_does_not_change_the_l_lines_or_their_ticks() {
    let quick = processed("c15a", Duration::ZERO);
    let slow = processed("c15b", Duration::from_millis(1500));
    assert_eq!(quick, slow);
    let marks: Vec<&str> = quick.lines().filter(|r| r.contains(" L ")).collect();
    assert_eq!(marks.len(), 3, "{marks:?}");
    let rows: Vec<&str> = quick.lines().collect();
    for (index, row) in rows.iter().enumerate() {
        if row.contains(" L ") {
            let (mark, step) = (row.split(' ').next(), rows[index + 1].split(' ').next());
            assert_eq!(mark, step, "{row} is on the tick of the step after it");
            assert!(rows[index + 1].contains(" S "));
        }
    }
}

/// A firmware built before the append patch empties the event file on start: the run is refused and says so, instead
/// of the live tail starting in the middle of a line.
#[test]
fn a_firmware_that_truncates_the_event_file_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("stale-firmware");
    let wrapper = dir.join("stale.sh");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nprev=\nfor a in \"$@\"; do [ \"$prev\" = -E ] && : > \"$a\"; prev=$a; done\nexec {} \"$@\"\n",
            stand_in().display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let events = dir.join("events.txt");
    let config = Config {
        program: Some("G1 X1\n".to_owned()),
        ..config(wrapper, &events)
    };
    assert!(matches!(
        Simulator::start(&config),
        Err(Error::StaleFirmware(_))
    ));
}

/// A firmware that never answers does not hold the sender for the 300 s reply wait: it stops soon after `cancel`.
#[test]
fn a_cancelled_sender_stops_while_it_waits_for_the_firmware() {
    use std::sync::Arc;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    let setter = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let started = std::time::Instant::now();
    let error = send_program(address, "G1 X1\n", &cancel).unwrap_err();
    assert!(matches!(error, Error::Cancelled), "{error}");
    assert!(started.elapsed() < Duration::from_secs(5));
    setter.join().unwrap();
    drop(listener);
}
