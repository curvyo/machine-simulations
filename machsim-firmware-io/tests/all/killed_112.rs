//! Issue 112: a firmware that is stopped by a signal in the middle of a move leaves an event file that ends on a line
//! boundary and reads without error, with the steps up to the stop. Against the built simulator, so ignored in the gate.

use std::os::unix::process::ExitStatusExt;
use std::time::{Duration, Instant};

use machsim_core::{ClockRate, FirmwareEvent, parse_event_file};
use machsim_firmware_io::{Config, Simulator, locate};
use rustix::process::{Pid, Signal, kill_process};

use crate::support::{Sender, scratch};

/// Runs a 3 m move as fast as the host simulates it (the tap's buffer fills and is flushed over and over), stops the firmware with `signal` once the file holds some steps, and returns the
/// file's text and the status the firmware ended with.
fn killed(name: &str, signal: Signal) -> (String, std::process::ExitStatus) {
    let events = scratch(name).join("events.txt");
    let mut simulator = Simulator::start(&Config {
        executable: locate(None).unwrap(),
        events: events.clone(),
        speed: 0.0,
        setup: Vec::new(),
        probe_rules: None,
        macros: None,
        program: None,
    })
    .unwrap();
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    for line in ["G21 G90", "G1 X3000 F6000"] {
        let reply = sender.line(line);
        assert!(reply.last().unwrap().starts_with("ok"), "{line}: {reply:?}");
    }
    let start = Instant::now();
    while std::fs::metadata(&events).map_or(0, |m| m.len()) < 300_000 {
        assert!(start.elapsed() < Duration::from_secs(10), "no steps");
        std::thread::sleep(Duration::from_millis(5));
    }
    let pid = Pid::from_raw(i32::try_from(simulator.pid()).unwrap()).unwrap();
    kill_process(pid, signal).unwrap();
    let status = loop {
        if let Some(status) = simulator.exited().unwrap() {
            break status;
        }
        assert!(start.elapsed() < Duration::from_secs(15), "still running");
        std::thread::sleep(Duration::from_millis(5));
    };
    drop(sender);
    (std::fs::read_to_string(events).unwrap(), status)
}

fn assert_whole(text: &str) -> usize {
    assert!(text.ends_with('\n'), "the file ends on a line boundary");
    let file = parse_event_file(text, ClockRate::GRBLHAL_SIM).unwrap();
    assert_eq!(file.cut, None);
    let steps = file
        .events
        .iter()
        .filter(|event| matches!(event, FirmwareEvent::Step { .. }))
        .count();
    assert_eq!(
        steps,
        text.lines().filter(|line| line.contains(" S ")).count(),
        "every step line of the file is a step of the run"
    );
    assert!(steps > 1000, "the steps up to the stop are there: {steps}");
    steps
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_firmware_stopped_by_sigterm_mid_move_leaves_whole_lines() {
    let (text, status) = killed("killed-term", Signal::TERM);
    assert_eq!(status.code(), Some(128 + 15), "the handler ran: {status:?}");
    assert_whole(&text);
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_firmware_stopped_by_sigint_mid_move_leaves_whole_lines() {
    let (text, status) = killed("killed-int", Signal::INT);
    assert_eq!(status.code(), Some(128 + 2), "the handler ran: {status:?}");
    assert_whole(&text);
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_firmware_killed_by_sigkill_mid_move_leaves_whole_lines() {
    let (text, status) = killed("killed-kill", Signal::KILL);
    assert_eq!(status.signal(), Some(9), "{status:?}");
    assert_whole(&text);
}

/// The firmware is stopped (SIGSTOP, which lets a write that has begun end) at several moments of a move: each time the
/// file ends on a line boundary, so a flush never writes the half of a line.
#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn the_file_of_a_firmware_stopped_at_any_moment_ends_on_a_line_boundary() {
    let events = scratch("killed-stopped").join("events.txt");
    let mut simulator = Simulator::start(&Config {
        executable: locate(None).unwrap(),
        events: events.clone(),
        speed: 0.0,
        setup: Vec::new(),
        probe_rules: None,
        macros: None,
        program: None,
    })
    .unwrap();
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    for line in ["G21 G90", "G1 X6000 F6000"] {
        let reply = sender.line(line);
        assert!(reply.last().unwrap().starts_with("ok"), "{line}: {reply:?}");
    }
    let pid = Pid::from_raw(i32::try_from(simulator.pid()).unwrap()).unwrap();
    let size = || std::fs::metadata(&events).map_or(0, |m| m.len());
    let mut seen = Vec::new();
    for round in 1..=8_u64 {
        let start = Instant::now();
        while size() < round * 200_000 {
            assert!(start.elapsed() < Duration::from_secs(10), "no steps");
            std::thread::sleep(Duration::from_millis(1));
        }
        kill_process(pid, Signal::STOP).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let text = std::fs::read(&events).unwrap();
        kill_process(pid, Signal::CONT).unwrap();
        seen.push(text.len());
        assert_eq!(text.last(), Some(&b'\n'), "stopped at {} bytes", text.len());
    }
    drop(sender);
    simulator.stop(Duration::from_secs(5)).unwrap();
    assert!(seen.windows(2).all(|pair| pair[0] < pair[1]), "{seen:?}");
}
