//! Issue 81: the event tap buffers step lines, and a viewer that follows a paced run must still see them within a pace
//! interval, at any feed. Against the built simulator, so ignored in the gate.

use std::time::{Duration, Instant};

use machsim_firmware_io::{Config, Simulator, locate};

use crate::support::{Sender, scratch};

/// A move of 1 mm/s at 250 steps/mm is 250 steps/s: about 15 bytes of event text a step, so 64 KB of buffer would take
/// 16 s to fill. At a speed of 1 the file must grow in many small reads instead, and no read may wait for long.
#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_slow_move_at_speed_1_reaches_the_reader_in_small_reads() {
    let events = scratch("tap-latency").join("events.txt");
    let mut simulator = Simulator::start(&Config {
        executable: locate(None).unwrap(),
        events: events.clone(),
        speed: 1.0,
        setup: Vec::new(),
        probe_rules: None,
        macros: None,
        program: None,
    })
    .unwrap();
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    for line in ["G21 G90", "G1 X20 F60"] {
        let reply = sender.line(line);
        assert!(reply.last().unwrap().starts_with("ok"), "{line}: {reply:?}");
    }
    // Poll the file for 4 s: when does it grow, and by how many step lines.
    let start = Instant::now();
    let mut seen = std::fs::metadata(&events).map_or(0, |m| m.len());
    let mut arrivals: Vec<Instant> = Vec::new();
    while start.elapsed() < Duration::from_secs(4) {
        let now = std::fs::metadata(&events).map_or(0, |m| m.len());
        if now > seen {
            seen = now;
            arrivals.push(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    drop(sender);
    simulator.stop(Duration::from_secs(5)).unwrap();
    // 4 s at 250 steps/s: about 20 ms of machine time per read means about 200 reads; the buffered tap gave 7 in 6 s.
    assert!(
        arrivals.len() >= 50,
        "the steps came in {} reads in 4 s",
        arrivals.len()
    );
    // Once the move runs, no gap between two reads is long (a gap of 20 ms of machine time at speed 1; the margin is for a
    // loaded host).
    let longest = arrivals
        .windows(2)
        .map(|pair| pair[1].duration_since(pair[0]))
        .max()
        .unwrap();
    assert!(
        longest < Duration::from_millis(300),
        "the longest wait between two reads was {longest:?}"
    );
}
