//! Issue 139 (steps shift between two runs of the same program): the two delays of 50 ms that a homing cycle makes are 100 ms of busy time
//! before its first step, and the raw event file says so in every run. The grbl thread registered a delay with the tap
//! (`tap_delay_ms`) before it set the delay under the handler lock; a poll in between, the one that closes the stretch of the delay
//! before, wrote the exact end of the new one into that stretch, and the delay then began and was written once more as a stretch
//! of its own, so the rebased file had up to 50 ms (the length of the delay) more busy time in the first group and every step after
//! it moved. `MACHSIM_TAP_DELAY_LATE_PASSES` makes the grbl thread run passes between the call and the lock, which makes the rare
//! order regular. Needs `firmware/grblhal-sim/build/grblHAL_sim` from `scripts/build_grblhal.sh`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod kbc_support;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use kbc_support::*;

/// The busy ticks (`I 0` to the next `I 1`) before the first step of the raw event file, without the start-up's own pair.
fn busy_before_the_first_step(events: &[String]) -> u64 {
    let mut busy = 0;
    let mut open = None;
    let mut pairs = 0;
    for line in events {
        let Some((tick, rest)) = line.split_once(' ') else {
            continue;
        };
        let Ok(tick) = tick.parse::<u64>() else {
            continue;
        };
        if rest.starts_with("S ") {
            break;
        }
        match (rest, open) {
            ("I 0", None) => open = Some(tick),
            ("I 1", Some(from)) => {
                pairs += 1;
                if pairs > 1 {
                    busy += tick - from;
                }
                open = None;
            }
            _ => {}
        }
    }
    busy
}

/// `$H` of the tool-change scenario (two delays of 50 ms before the first step): 100 ms of `SysTick`s of 16 000 ticks, whatever the grbl thread does between the call of a delay and its start.
#[test]
#[ignore = "issue 139: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn the_delays_before_the_first_step_of_a_homing_cycle_are_counted_once() {
    let scenario: PathBuf = root().join("tests/fixtures/scenarios/tool-change-mode3.toml");
    for (round, passes) in ["0", "40"].into_iter().enumerate() {
        let dir = scratch_in("tap-139-homing", &round.to_string());
        let mut ctl = Ctl::start_with_env(
            &dir,
            &scenario,
            true,
            &["--tcp", "0", "--speed", "0"],
            &[("MACHSIM_TAP_DELAY_LATE_PASSES", passes)],
        );
        let mut sender = Sender::connect(ctl.tcp());
        assert_eq!(sender.reply("$H"), "ok", "passes {passes}");
        ctl.stop();
        let busy = busy_before_the_first_step(&read_lines(&ctl.events));
        assert_eq!(busy, 100 * 16_000, "passes {passes}");
    }
}

/// The stepper interrupt waits for the grbl thread (after a segment, after a changed input) between its timer running out and its
/// handler. If the grbl thread has read the limit switch and stopped the steppers meanwhile (a late simulator thread: the test hook
/// `MACHSIM_TAP_STEPPER_LATE_US` makes the pressing step the last of its segment and sleeps 50 ms there), the handler ran on the reset
/// segment buffer and took it for the end of the motion: a cycle stop that the next phase of the cycle took for its own end, `ALARM:8`
/// in the pull-off, and the homing cycle failed. The interrupt of a timer that was stopped meanwhile is not run now.
#[test]
#[ignore = "issue 139: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_timer_that_was_stopped_while_its_interrupt_waited_does_not_fire() {
    let scenario: PathBuf = root().join("tests/fixtures/scenarios/tool-change-mode3.toml");
    let dir = scratch_in("tap-139-homing", "stepper-late");
    let mut ctl = Ctl::start_with_env(
        &dir,
        &scenario,
        true,
        &["--tcp", "0", "--speed", "0"],
        &[("MACHSIM_TAP_STEPPER_LATE_US", "50000")],
    );
    let mut sender = Sender::connect(ctl.tcp());
    sender.send("$H\n");
    let start = Instant::now();
    let homed = loop {
        let events = read_lines(&ctl.events);
        if let Some(line) = events.iter().find(|line| line.contains(" H ")) {
            break (line.clone(), events.iter().any(|line| line.contains(" A ")));
        }
        assert!(start.elapsed() < Duration::from_secs(50), "no `H` line");
        std::thread::sleep(Duration::from_millis(100));
    };
    ctl.stop();
    assert!(homed.0.ends_with(" H XYZ 1") && !homed.1, "{homed:?}");
}
