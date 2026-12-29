//! Issue 132 (the length of a G4 dwell): a delay of the firmware (a dwell slice, a spindle or coolant on-delay) is recorded as exactly
//! 50 `SysTick`s of 15 999 ticks between an `I 0` and an `I 1` per 50 ms slice, however the host runs the simulator thread and the
//! grbl thread. Two races cut a span: the grbl thread's next command wrote the closing `I 1` itself before the poll of the next
//! `SysTick` did (the last span was short), and `delay.ms` was set between the poll and the count of one `SysTick` (the first span was
//! one `SysTick` short). `MACHSIM_TAP_DELAY_PAUSE_US` makes the simulator thread sleep inside a `SysTick`, after its poll while no
//! delay runs and after the count that ends one, which makes both rare orders regular. Needs `firmware/grblhal-sim/build/grblHAL_sim`
//! from `scripts/build_grblhal.sh`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod kbc_support;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kbc_support::*;

const SYSTICK: u64 = 15_999;
const SLICE: u64 = 50 * SYSTICK;

/// The ticks between each `I 0` and the `I 1` that follows it in the raw event file, without the start-up's own pair.
fn spans(events: &Path) -> Vec<u64> {
    let marks: Vec<(u64, bool)> = read_lines(events)
        .iter()
        .filter_map(|line| {
            let (tick, rest) = line.split_once(' ')?;
            let busy = match rest {
                "I 0" => true,
                "I 1" => false,
                _ => return None,
            };
            Some((tick.parse().ok()?, busy))
        })
        .collect();
    let mut spans = Vec::new();
    let mut open = None;
    for (tick, busy) in marks {
        match (busy, open) {
            (true, None) => open = Some(tick),
            (false, Some(from)) => {
                spans.push(tick - from);
                open = None;
            }
            _ => {}
        }
    }
    spans.remove(0);
    spans
}

/// Runs `program` on the built simulator with the hook at `pause_us`, waits until the firmware is idle, and returns the raw spans.
/// Each line is sent after the `ok` of the one before; `batch` (if any) follows as one write, so that its lines wait in the
/// receive buffer and the firmware takes the next one the moment the one before it is done, not when the simulator thread has
/// written an `ok` (which the hook has put to sleep).
fn run(name: &str, speed: &str, pause_us: &str, program: &[&str], batch: &[&str]) -> Vec<u64> {
    let dir = scratch_in("tap-132", name);
    let scenario: PathBuf = root().join("tests/fixtures/scenarios/tool-change-mode3.toml");
    let mut ctl = Ctl::start_with_env(
        &dir,
        &scenario,
        true,
        &["--tcp", "0", "--speed", speed],
        &[("MACHSIM_TAP_DELAY_PAUSE_US", pause_us)],
    );
    let mut sender = Sender::connect(ctl.tcp());
    for line in program {
        assert_eq!(sender.reply(line), "ok", "{line}");
    }
    if !batch.is_empty() {
        sender.send(&format!("{}\n", batch.join("\n")));
        for line in batch {
            assert_eq!(sender.until_reply().pop().unwrap(), "ok", "{line}");
        }
    }
    let start = Instant::now();
    let mut quiet = 0;
    while quiet < 5 {
        assert!(start.elapsed() < Duration::from_secs(50), "never idle");
        std::thread::sleep(Duration::from_millis(100));
        if sender.status().starts_with("<Idle") {
            quiet += 1;
        } else {
            quiet = 0;
        }
    }
    ctl.stop();
    spans(&ctl.events)
}

/// The first `n` spans after the start-up's are whole slices.
fn assert_slices(name: &str, spans: &[u64], n: usize) {
    assert!(spans.len() >= n, "{name}: only {spans:?}");
    assert_eq!(spans[..n], vec![SLICE; n], "{name}: {spans:?}");
}

/// The dwell of 150 ms is three slices of 50 `SysTick`s, whatever follows it (the last span is cut when the next command writes
/// its own idle mark; the first one is cut when the dwell starts between a poll and a count).
#[test]
#[ignore = "issue 132: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_dwell_followed_by_a_coolant_command_is_three_whole_slices() {
    for (round, speed) in ["0", "1"].into_iter().enumerate() {
        let name = format!("g4-m8-{round}");
        let spans = run(&name, speed, "400", &["G4 P0.15", "M8"], &[]);
        assert_slices(&name, &spans, 3);
    }
}

#[test]
#[ignore = "issue 132: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_dwell_followed_by_a_move_is_three_whole_slices() {
    for (round, speed) in ["0", "1"].into_iter().enumerate() {
        let name = format!("g4-g1-{round}");
        let spans = run(
            &name,
            speed,
            "400",
            &["G21 G91 F600", "G4 P0.15", "G1 X0.5"],
            &[],
        );
        assert_slices(&name, &spans, 3);
    }
}

#[test]
#[ignore = "issue 132: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn two_dwells_in_a_row_are_six_whole_slices() {
    for (round, speed) in ["0", "1"].into_iter().enumerate() {
        let name = format!("g4-g4-{round}");
        let spans = run(&name, speed, "400", &["G4 P0.15", "G4 P0.15"], &[]);
        assert_slices(&name, &spans, 6);
    }
}

/// A dwell after a move, with no poll between the last step and the dwell, is still inside an idle group.
#[test]
#[ignore = "issue 132: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_dwell_after_a_move_is_three_whole_slices() {
    let name = "g1-g4-m8";
    let spans = run(
        name,
        "0",
        "400",
        &["G21 G91 F600", "G1 X0.5", "G4 P0.15", "M8"],
        &[],
    );
    let slices = spans.iter().filter(|s| **s == SLICE).count();
    assert_eq!(slices, 3, "{name}: {spans:?}");
}

/// Spec yq50 criterion 16: a dwell of 2 s is within 1 ms per dwell; 40 slices of 50 `SysTick`s is 31 998 000 ticks, 2 000 below 2 s.
#[test]
#[ignore = "issue 132: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_dwell_of_two_seconds_is_forty_whole_slices() {
    let name = "g4-p2";
    let spans = run(name, "0", "400", &["G4 P2", "M8"], &[]);
    assert_slices(name, &spans, 40);
    assert_eq!(spans[..40].iter().sum::<u64>(), 40 * SLICE, "{name}");
}

/// A dwell of length zero is no delay: a move after it starts inside an idle group all the same, so the move's start does not
/// depend on whether a poll fell into the short gap between the two moves (the second opinion of issue 132: `G1 / G4 P0 / G1` gave
/// different rebased files). The lines go out in one write, so the second move follows the first at once.
#[test]
#[ignore = "issue 132: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_dwell_of_zero_between_moves_writes_an_idle_mark() {
    for round in 0..3 {
        let dir = scratch_in("tap-132", &format!("g4-p0-{round}"));
        let scenario: PathBuf = root().join("tests/fixtures/scenarios/tool-change-mode3.toml");
        let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0", "--speed", "0"]);
        let mut sender = Sender::connect(ctl.tcp());
        sender.send("G21 G91 F600\nG1 X0.5\nG4 P0\nG1 X0.5\n");
        for _ in 0..4 {
            assert_eq!(sender.until_reply().pop().unwrap(), "ok");
        }
        let start = Instant::now();
        let mut quiet = 0;
        while quiet < 5 {
            assert!(start.elapsed() < Duration::from_secs(50), "never idle");
            std::thread::sleep(Duration::from_millis(100));
            if sender.status().starts_with("<Idle") {
                quiet += 1;
            } else {
                quiet = 0;
            }
        }
        ctl.stop();
        // The gap between the two moves is the longest one between two steps; an `I 1` stands in it, whether the poll or the dwell
        // wrote it (the rebased file starts the second move from it).
        let events: Vec<(u64, String)> = read_lines(&ctl.events)
            .iter()
            .filter_map(|line| {
                let (tick, rest) = line.split_once(' ')?;
                Some((tick.parse().ok()?, rest.to_owned()))
            })
            .filter(|(_, rest)| rest.starts_with("S ") || rest.starts_with("I "))
            .collect();
        let steps: Vec<u64> = events
            .iter()
            .filter(|(_, e)| e.starts_with("S "))
            .map(|(t, _)| *t)
            .collect();
        let (from, to) = steps
            .windows(2)
            .map(|w| (w[0], w[1]))
            .max_by_key(|(a, b)| b - a)
            .unwrap();
        assert!(
            events
                .iter()
                .any(|(t, e)| e == "I 1" && *t > from && *t < to),
            "round {round}: no idle mark between the steps at {from} and {to}"
        );
    }
}

/// Edge: a dwell shorter than one slice (20 ms) is one whole slice. The core's `delay_sec` asks for `ceil(ms / 50)` slices of 50 ms, so
/// the firmware counts 50 `SysTick`s here, not 20 and not 21: the span is whole whatever the dwell's length.
#[test]
#[ignore = "issue 132: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_dwell_shorter_than_one_slice_is_one_whole_slice() {
    for (round, speed) in ["0", "1"].into_iter().enumerate() {
        let name = format!("g4-p002-{round}");
        // "G4 P0" arms the hook (the first command at rest does), so that the SysTicks before the real dwell are widened and the
        // dwell can start between a poll and a count; M8 waits in the buffer, so it runs the moment the slice is done.
        let spans = run(&name, speed, "400", &["G4 P0"], &["G4 P0.02", "M8"]);
        assert_slices(&name, &spans, 1);
    }
}
