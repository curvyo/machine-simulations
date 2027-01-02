//! Criteria 3, 5, 6, 10, 12, 14 and 15 against the built simulator (`scripts/build_grblhal.sh`). Ignored in the gate.
//! Run once with `cargo nextest run --workspace --run-ignored only`.

use std::time::{Duration, Instant};

use machsim_firmware_io::{Config, Simulator, locate, rebase_idle};

use crate::support::{Sender, final_position, near, root, scratch, steps};

const REASON: &str = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh";

fn start(name: &str, speed: f64) -> (Simulator, std::path::PathBuf) {
    let events = scratch(name).join("events.txt");
    let simulator = Simulator::start(&Config {
        executable: locate(None).unwrap(),
        events: events.clone(),
        speed,
        setup: vec!["$341=0".to_owned()],
        probe_rules: None,
        macros: None,
        program: None,
    })
    .unwrap();
    (simulator, events)
}

fn spike_program() -> String {
    std::fs::read_to_string(root().join("tests/fixtures/grblhal-3axis.nc")).unwrap()
}

/// Runs the spike program, waits for idle, stops, and returns the raw event text.
fn run_spike(name: &str, pause: Duration) -> String {
    let (mut simulator, events) = start(name, 0.0);
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    let program = spike_program();
    let lines: Vec<&str> = program.lines().collect();
    sender.program(&lines[..10].join("\n"));
    // The sender waits for the machine to stop, then for `pause`: the same stop in both runs, a longer wait in one.
    while !sender.status().starts_with("<Idle") {}
    std::thread::sleep(pause);
    sender.program(&lines[10..].join("\n"));
    while !sender.status().starts_with("<Idle") {}
    drop(sender);
    assert!(simulator.wait_idle(Duration::from_secs(10)));
    simulator.stop(Duration::from_secs(5)).unwrap();
    std::fs::read_to_string(events).unwrap()
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c03_c04_live_spike_program_ends_at_the_recorded_position() {
    let _ = REASON;
    let text = run_spike("live-c03", Duration::ZERO);
    assert!(text.ends_with('\n'));
    near(&final_position(&text), [0.0, 0.0, 5.0]);
    assert_eq!(steps(&text), 71_983, "the recorded step count");
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c10_c14_c15_live_runs_with_different_pauses_have_equal_processed_streams() {
    let gap = 16_000_000;
    let a = rebase_idle(&run_spike("live-c10a", Duration::ZERO), gap).unwrap();
    let b = rebase_idle(&run_spike("live-c10b", Duration::from_secs(5)), gap).unwrap();
    let tick_and_rest = |text: &str| -> Vec<(u64, String)> {
        text.lines()
            .map(|l| {
                let (tick, rest) = l.split_once(' ').unwrap();
                (tick.parse().unwrap(), rest.to_owned())
            })
            .collect()
    };
    let (ea, eb) = (tick_and_rest(&a), tick_and_rest(&b));
    assert_eq!(ea.len(), eb.len(), "same number of events");
    for ((_, ra), (_, rb)) in ea.iter().zip(&eb) {
        assert_eq!(ra, rb, "same events in the same order");
    }
    let steps = |events: &[(u64, String)]| -> Vec<u64> {
        events
            .iter()
            .filter(|(_, r)| r.starts_with("S "))
            .map(|(t, _)| *t)
            .collect()
    };
    let (sa, sb) = (steps(&ea), steps(&eb));
    let intervals = |s: &[u64]| -> Vec<u64> { s.windows(2).map(|w| w[1] - w[0]).collect() };
    let (ia, ib) = (intervals(&sa), intervals(&sb));
    let differing: Vec<u64> = ia
        .iter()
        .zip(&ib)
        .map(|(x, y)| x.abs_diff(*y))
        .filter(|d| *d > 0)
        .collect();
    let drift = sa
        .iter()
        .zip(&sb)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap();
    eprintln!(
        "{} step intervals, {} differ (worst {} ticks), accumulated drift {drift} ticks",
        ia.len(),
        differing.len(),
        differing.iter().max().unwrap_or(&0)
    );
    // Criterion 10: at most 0.1 percent of the intervals differ (15 to 61 of 71 982 measured, the limit here is 0.2 percent so
    // that a loaded host does not fail the nightly run), by at most 2 ticks; the gaps between steps that the
    // pause touched are the fixed gap in both runs, so they are among the equal ones.
    assert!(differing.iter().all(|d| *d <= 2), "{differing:?}");
    assert!(
        differing.len() * 1000 <= ia.len(),
        "{} of {}",
        differing.len(),
        ia.len()
    );
    // Spindle and coolant events that the core runs right after a motion carry the host's latency (adrs.md); the
    // steps drift apart by the few ticks that those 1-tick differences add up to.
    assert!(drift <= 100, "{drift}");
}

/// CPU time (user plus system) of the children of this test process that have been waited for: the simulator.
/// Read from `/proc/self/stat` (`cutime`, `cstime`, in clock ticks of 10 ms on Linux).
fn child_cpu() -> Duration {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    // The command name may contain spaces: the fields after the last `)` start with the state (field 3).
    let fields: Vec<u64> = stat[stat.rfind(')').unwrap() + 2..]
        .split(' ')
        .skip(1)
        .take(16)
        .filter_map(|f| f.parse().ok())
        .collect();
    // fields[0] is field 4 (ppid); cutime is field 16, cstime field 17.
    Duration::from_millis((fields[12] + fields[13]) * 10)
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c05_live_500_seconds_of_motion_take_under_30_seconds() {
    let (mut simulator, events) = start("live-c05", 0.0);
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    sender.line("G21 G90 G94");
    sender.line("G1 X100 F12");
    while !sender.status().starts_with("<Idle") {
        std::thread::sleep(Duration::from_millis(50));
    }
    simulator.stop(Duration::from_secs(5)).unwrap();
    // CPU time of the simulator process (CLAUDE.md: never wall time); spike: 3.5 s.
    let cpu = child_cpu();
    assert!(cpu < Duration::from_secs(30), "{cpu:?}");
    near(
        &final_position(&std::fs::read_to_string(events).unwrap()),
        [100.0, 0.0, 0.0],
    );
}

#[test]
#[ignore = "real time: needs the built simulator and takes about 12 s"]
fn c05_live_speed_one_is_real_time() {
    // A wall-clock bound on purpose: the speed factor is a claim about wall time, CPU time cannot show it.
    let (mut simulator, _) = start("live-c05b", 1.0);
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    sender.line("G21 G90 G94");
    let begin = Instant::now();
    sender.line("G1 X2 F12"); // 2 mm at 12 mm/min: 10 s
    while !sender.status().starts_with("<Idle") {
        std::thread::sleep(Duration::from_millis(100));
    }
    let wall = begin.elapsed().as_secs_f64();
    assert!((9.0..=11.5).contains(&wall), "{wall}");
    simulator.stop(Duration::from_secs(10)).unwrap();
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c06_live_event_lines_appear_while_the_job_runs() {
    let (simulator, events) = start("live-c06", 1.0);
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    sender.line("G21 G90 G94");
    sender.line("G1 X5 F600");
    std::thread::sleep(Duration::from_secs(2));
    let text = std::fs::read_to_string(&events).unwrap();
    assert!(steps(&text) > 100, "{} steps after 2 s", steps(&text));
    assert!(text.ends_with('\n'));
}

/// Setup line, tool change (the sender waits `tool_wait` at `Tool`), a move, a dwell, a pause, a move back.
fn run_dwell(name: &str, tool_wait: Duration, pause: Duration) -> String {
    let (mut simulator, events) = start(name, 0.0);
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    let until_idle = |sender: &mut Sender| {
        while !sender.status().starts_with("<Idle") {}
        std::thread::sleep(Duration::from_millis(50));
        while !sender.status().starts_with("<Idle") {}
    };
    sender.line("G21 G90 G94");
    sender.line("T1 M6");
    while !sender.status().starts_with("<Tool") {}
    std::thread::sleep(tool_wait);
    sender.raw(b"~");
    sender.line("G0 X5");
    until_idle(&mut sender);
    sender.line("G4 P2");
    until_idle(&mut sender);
    std::thread::sleep(pause);
    sender.line("G0 X0");
    until_idle(&mut sender);
    drop(sender);
    simulator.stop(Duration::from_secs(5)).unwrap();
    rebase_idle(&std::fs::read_to_string(events).unwrap(), 16_000_000).unwrap()
}

fn step_ticks(text: &str) -> Vec<u64> {
    text.lines()
        .filter_map(|l| l.split_once(' ').filter(|(_, r)| r.starts_with("S ")))
        .map(|(t, _)| t.parse().unwrap())
        .collect()
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_c17_live_a_dwell_keeps_two_seconds_and_a_tool_wait_is_an_idle_gap() {
    let a = step_ticks(&run_dwell("live-c16a", Duration::ZERO, Duration::ZERO));
    let b = step_ticks(&run_dwell(
        "live-c16b",
        Duration::from_secs(3),
        Duration::from_secs(3),
    ));
    assert_eq!(a.len(), b.len());
    assert_eq!(a.len(), 2500, "1250 steps out and 1250 back");
    let worst = a.iter().zip(&b).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
    // Between the last step out and the first step back: the idle gap (1 s) and the dwell (2 s).
    let between = a[1250] - a[1249];
    eprintln!("worst difference {worst} ticks, dwell and gap {between} ticks");
    // Lead note on criterion 16: within 1 ms of the firmware clock (16 000 ticks).
    assert!(worst <= 16_000, "{worst}");
    assert!((47_900_000..=48_100_000).contains(&between), "{between}");
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c12_live_a_program_on_the_pty_gets_the_firmware_reply() {
    use std::io::{BufRead, BufReader, Write};
    let (simulator, _) = start("live-c12", 0.0);
    let slave = simulator.listen_pty().unwrap();
    let mut port = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&slave)
        .unwrap();
    port.write_all(b"$I\n").unwrap();
    let mut reader = BufReader::new(port.try_clone().unwrap());
    let mut text = String::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        text.push_str(&line);
        if line.starts_with("ok") {
            break;
        }
    }
    assert!(text.contains("[VER:"), "{text}");
}

/// Whether the simulator starts with this rule file.
fn starts_with_rules(name: &str, rules: &str) -> bool {
    let events = scratch(name).join("events.txt");
    let started = Simulator::start(&Config {
        executable: locate(None).unwrap(),
        events,
        speed: 0.0,
        setup: vec!["$341=0".to_owned()],
        probe_rules: Some(rules.to_owned()),
        macros: None,
        program: None,
    });
    match started {
        Ok(mut simulator) => {
            simulator.stop(Duration::from_secs(5)).unwrap();
            true
        }
        Err(_) => false,
    }
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn the_patch_checks_the_rule_header_and_bounds() {
    assert!(starts_with_rules(
        "rules-ok",
        "machsim-probe 1\ndisc 0 70000 40000 1250 1250 -17500\nbox 0 1 1 5 5 0\n"
    ));
    for (name, rules) in [
        ("header-suffix", "machsim-probe 1x\ndisc 0 0 0 5 5 0\n"),
        ("header-version", "machsim-probe 10\ndisc 0 0 0 5 5 0\n"),
        ("rx-zero", "machsim-probe 1\ndisc 0 0 0 0 5 0\n"),
        ("ry-zero", "machsim-probe 1\ndisc 0 0 0 5 0 0\n"),
        ("rx-too-big", "machsim-probe 1\ndisc 0 0 0 65536 5 0\n"),
        (
            "centre-too-big",
            "machsim-probe 1\ndisc 0 1099511627777 0 5 5 0\n",
        ),
    ] {
        assert!(!starts_with_rules(name, rules), "{name} was accepted");
    }
}
