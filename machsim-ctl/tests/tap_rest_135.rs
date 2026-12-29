//! Issue 135 (the rest between a probe, or another command that waits for the planner, and the move after it): the rebase writes the
//! idle gap in front of the first step that follows an idle mark. The grbl thread wrote that mark only when a `SysTick` poll
//! happened to see the empty planner before the next command queued its block, so whether the gap was normalised depended on the
//! host. Now the probe's end, the end of every planner synchronisation and a program stop's wait (M0, a probe alarm waiting for `$X`)
//! are rests whatever a poll saw. `MACHSIM_TAP_REST_HOLD_MS` keeps the simulator thread out of every handler from the end of a
//! motion until the next one starts, which makes the rare order regular (it starts with the first `G4`). Needs
//! `firmware/grblhal-sim/build/grblHAL_sim` from `scripts/build_grblhal.sh`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod kbc_support;

use std::path::PathBuf;
use std::time::Duration;

use kbc_support::dialog::Dialog;
use kbc_support::*;

/// The idle gap of the rebase: one second of the grblHAL clock.
const GAP: u64 = 16_000_000;

fn scenario() -> PathBuf {
    root().join("tests/fixtures/scenarios/tool-change-mode3.toml")
}

/// The replies (`ok` or `error:<n>`) among the lines read so far; a status poll reads the replies that come before its answer, so the
/// replies are counted from the wire, not taken from the poll.
fn replied(dialog: &Dialog) -> usize {
    dialog
        .wire
        .iter()
        .filter(|line| *line == "ok" || line.starts_with("error:"))
        .count()
}

fn await_replies(dialog: &mut Dialog, total: usize) {
    while replied(dialog) < total {
        dialog.line();
    }
}

/// The rebased file of a run: `$H`, a move over the setter, `G4 P0` (which arms the hook), then what `body` does; `body` is given the
/// number of replies read so far. Returns the file once the firmware is idle again.
fn run(name: &str, env: &[(&str, &str)], body: impl FnOnce(&mut Dialog, usize)) -> String {
    let dir = scratch_in("tap-135", name);
    let rebased = dir.join("rebased.txt");
    let mut ctl = Ctl::start_with_env(
        &dir,
        &scenario(),
        true,
        &[
            "--tcp",
            "0",
            "--speed",
            "0",
            "--rebased",
            rebased.to_str().unwrap(),
        ],
        env,
    );
    let mut dialog = Dialog::new(Sender::connect(ctl.tcp()));
    for line in ["$H", "G90 G0 X250 Y150 Z-20", "G4 P0"] {
        assert_eq!(dialog.command(line).pop().unwrap(), "ok", "{line}");
    }
    body(&mut dialog, 3);
    dialog.wait_state("Idle", None);
    // The status line is answered before the last events are written: wait until the file has stopped growing.
    std::thread::sleep(Duration::from_millis(300));
    dialog.wait_state("Idle", None);
    ctl.stop();
    std::fs::read_to_string(&rebased).unwrap()
}

/// The batch goes out as one write so that its lines wait in the receive buffer when the hook holds the handlers.
fn batch(dialog: &mut Dialog, lines: &[&str]) {
    dialog.raw(format!("{}\n", lines.join("\n")).as_bytes());
}

/// The ticks between consecutive steps that are 1 000 000 or more apart: the idle gaps the rebase wrote (and the homing's own).
fn long_gaps(rebased: &str) -> Vec<u64> {
    let ticks: Vec<u64> = rebased
        .lines()
        .filter_map(|line| {
            let (tick, rest) = line.split_once(' ')?;
            rest.starts_with("S ").then(|| tick.parse().unwrap())
        })
        .collect();
    ticks
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|gap| *gap >= 1_000_000)
        .collect()
}

/// The set-up's move and the move after the command under test are each one idle gap away from the step before them.
fn assert_two_gaps(name: &str, rebased: &str) {
    let gaps = long_gaps(rebased);
    // The homing cycle before them has gaps of its own (a seek, a pull-off and a locate).
    assert_eq!(
        gaps[gaps.len().saturating_sub(2)..],
        [GAP, GAP],
        "{name}: {gaps:?}"
    );
}

const HOLD: &[(&str, &str)] = &[("MACHSIM_TAP_REST_HOLD_MS", "1500")];

/// A probe followed at once by a move, with no poll between the probe's end and the move: the gap before the move is the idle gap.
#[test]
#[ignore = "issue 135: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_probe_directly_followed_by_a_move_has_the_idle_gap_when_no_poll_falls_between() {
    let rebased = run("probe-move", HOLD, |d, n| {
        batch(d, &["G38.2 Z-100 F100", "G1 X249 F600"]);
        await_replies(d, n + 2);
    });
    assert_two_gaps("probe-move", &rebased);
}

/// The same for a probe that finds nothing (G38.3, no alarm).
#[test]
#[ignore = "issue 135: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_probe_that_finds_nothing_followed_by_a_move_has_the_idle_gap() {
    let rebased = run("miss-move", HOLD, |d, n| {
        batch(d, &["G38.3 Z-0.1 F100", "G1 X249 F600"]);
        await_replies(d, n + 2);
    });
    assert_two_gaps("miss-move", &rebased);
}

/// A command that waits for the planner and changes no motion (G92) is a rest too, after a move and before the next one.
#[test]
#[ignore = "issue 135: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_g92_between_two_moves_has_the_idle_gap_when_no_poll_falls_between() {
    let rebased = run("g92", HOLD, |d, n| {
        batch(d, &["G1 X249 F600", "G92 X0", "G1 X10 F600"]);
        await_replies(d, n + 3);
    });
    assert_two_gaps("g92", &rebased);
}

/// Waits `ms` of real time and asks for the status every 10 ms, so that the simulated clock goes on while the firmware stands in its
/// hold or alarm and the poll of a `SysTick` has a state that waits for the sender to look at.
fn wait_polling(dialog: &mut Dialog, ms: u64) {
    let end = std::time::Instant::now() + Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        dialog.status();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The time a program stop waits for the sender is host time: the move after it is the idle gap away whatever the wait was.
fn stop_run(name: &str, program: &[&str], wait_ms: u64) -> String {
    run(name, &[], |d, n| {
        batch(d, program);
        d.wait_state("Hold", None);
        wait_polling(d, wait_ms);
        d.raw(b"~");
        await_replies(d, n + program.len());
    })
}

#[test]
#[ignore = "issue 135: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_program_stop_gives_the_same_file_whatever_the_wait() {
    let program = ["G1 X249 F600", "M0", "G1 X248 F600"];
    let short = stop_run("m0-short", &program, 300);
    let long = stop_run("m0-long", &program, 900);
    assert_two_gaps("m0-short", &short);
    assert_eq!(short, long);
}

#[test]
#[ignore = "issue 135: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_probe_then_a_program_stop_gives_the_same_file_whatever_the_wait() {
    let program = ["G38.2 Z-100 F100", "M0", "G1 X249 F600"];
    let short = stop_run("p-m0-short", &program, 300);
    let long = stop_run("p-m0-long", &program, 900);
    assert_two_gaps("p-m0-short", &short);
    assert_eq!(short, long);
}

/// `M49` (a planner synchronisation like G92, not a motion) between two moves: the rest after the synchronisation is the mark. The
/// command before it is a plain move (a probe would write the mark itself at its end and hide a missing mark here).
#[test]
#[ignore = "issue 135: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_m49_between_two_moves_has_the_idle_gap_when_no_poll_falls_between() {
    let rebased = run("m49", HOLD, |d, n| {
        batch(d, &["G1 X249 F600", "M49", "G1 X10 F600"]);
        await_replies(d, n + 3);
    });
    assert_two_gaps("m49", &rebased);
}

/// A dwell with an on-delay after a held probe: the delay's wait loop runs no real-time pass, so the hold must end by itself (n ms)
/// instead of keeping the handlers away from the `SysTick` that counts the delay down.
#[test]
#[ignore = "issue 135: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_delay_after_a_held_probe_does_not_hang_the_simulator() {
    let rebased = run("probe-dwell", HOLD, |d, n| {
        batch(d, &["G38.2 Z-100 F100", "G4 P0.1", "G1 X249 F600"]);
        await_replies(d, n + 3);
    });
    // The dwell's 100 SysTicks are machine time in front of the move's idle gap.
    let gaps = long_gaps(&rebased);
    assert_eq!(
        gaps[gaps.len() - 2..],
        [GAP, GAP + 100 * 15_999],
        "probe-dwell: {gaps:?}"
    );
}

/// A probe alarm waits for `$X` in host time: the move after it is the idle gap away whatever the wait was.
fn alarm_run(name: &str, wait_ms: u64) -> String {
    run(name, &[], |d, n| {
        d.raw(b"G38.2 Z-0.1 F100\n");
        d.wait_state("Alarm", None);
        std::thread::sleep(Duration::from_millis(wait_ms));
        d.raw(b"$X\nG1 X249 F600\n");
        await_replies(d, n + 3);
    })
}

#[test]
#[ignore = "issue 135: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_probe_alarm_gives_the_same_file_whatever_the_wait() {
    let short = alarm_run("alarm-short", 300);
    let long = alarm_run("alarm-long", 900);
    assert_eq!(short, long);
    // The firmware's own delay when the alarm is raised (hal.delay_ms(100) in report_alarm_message: an `I 0` / `I 1` pair of 100
    // SysTicks in the raw file) is machine time, the same in every run: the gap is the idle gap plus exactly those 100 SysTicks.
    let last = *long_gaps(&short).last().unwrap();
    assert_eq!(last, GAP + 100 * 15_999, "alarm: {last}");
}
