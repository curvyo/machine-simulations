//! Issue 139: the steps of a program do not depend on when the host runs the grbl thread. The firmware's planner recalculates the
//! rest of the block in execution from the segment its preparation has reached (`planner_recalculate`), so a line that is planned
//! one segment earlier or later moves the last steps of that block by a few ticks. The simulator's interrupts run on the
//! simulator thread while the grbl thread goes on; the stepper therefore waits for the grbl thread (mcu.c) at the points where a
//! controller's main loop would have run many times. Each test makes one of those points regular (the test hook of the late
//! passes, a sender that ends its lines with CR LF or polls with `?`, a feed hold) or loads the host with busy loops, and compares
//! the step lines (`S`) of one run at rest with those of several others: they must be equal. They need
//! `firmware/grblhal-sim/build/grblHAL_sim` from `scripts/build_grblhal.sh`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod kbc_support;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use kbc_support::*;

const SCENARIO: &str = "tests/fixtures/scenarios/laser-fast.toml";
/// A pause longer than this (ticks of the 16 MHz clock, 1.5 ms) between two steps is a rest of the machine, and is cut to it: no
/// step of these programs is further from the one before (20 368 ticks at the most), but the length of a rest, after a hold, a
/// synchronised `M5` or a sender that took its time, is not a fact of the machine.
const REST_TICKS: u64 = 25_000;

/// The `S` lines of a raw event file: tick relative to the first step, rests clipped, the step and direction bits.
fn steps(events: &Path) -> Vec<(u64, String)> {
    let text = std::fs::read_to_string(events).unwrap();
    let mut out = Vec::new();
    let (mut first, mut last, mut cut) = (None, 0u64, 0u64);
    for line in text.lines() {
        let mut words = line.splitn(3, ' ');
        let (Some(tick), Some("S"), Some(bits)) = (words.next(), words.next(), words.next()) else {
            continue;
        };
        let tick: u64 = tick.parse().unwrap();
        let first = *first.get_or_insert(tick);
        if tick - last > REST_TICKS && last != 0 {
            cut += tick - last - REST_TICKS;
        }
        last = tick;
        out.push((tick - first - cut, bits.to_owned()));
    }
    assert!(out.len() > 1000, "a run with {} steps", out.len());
    out
}

/// The first difference of two step sequences, or `None`.
fn first_difference(a: &[(u64, String)], b: &[(u64, String)]) -> Option<String> {
    if let Some(i) = (0..a.len().min(b.len())).find(|&i| a[i] != b[i]) {
        return Some(format!(
            "step {i} of {} and {}: {:?} against {:?}",
            a.len(),
            b.len(),
            a[i],
            b[i]
        ));
    }
    (a.len() != b.len()).then(|| format!("{} steps against {}", a.len(), b.len()))
}

fn assert_equal_runs(what: &str, runs: &[Vec<(u64, String)>]) {
    let mut problems = String::new();
    for (n, run) in runs.iter().enumerate().skip(1) {
        if let Some(d) = first_difference(&runs[0], run) {
            let _ = writeln!(problems, "run {n} differs from run 0: {d}");
        }
    }
    assert!(problems.is_empty(), "{what}:\n{problems}");
}

/// `machsim-ctl run --gcode <program>` at speed 0 until the machine is idle; the program is read from the file, line by line.
fn run_program(dir: &Path, program: &str, env: &[(&str, &str)]) -> Vec<(u64, String)> {
    run_program_at(dir, program, "0", env)
}

/// `machsim-ctl run --gcode <program>` at `speed` (0 or 1, a speed-up) until the machine is idle.
fn run_program_at(
    dir: &Path,
    program: &str,
    speed: &str,
    env: &[(&str, &str)],
) -> Vec<(u64, String)> {
    std::fs::create_dir_all(dir).unwrap();
    let file = dir.join("program.nc");
    std::fs::write(&file, program).unwrap();
    let events = dir.join("events.txt");
    let status = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--speed", speed, "--scenario", SCENARIO, "--gcode"])
        .arg(&file)
        .arg("--events")
        .arg(&events)
        .arg("--exit-when-idle")
        .envs(env.iter().copied())
        .current_dir(root())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "machsim-ctl run: {status:?}");
    steps(&events)
}

/// Three short strokes 0.1 mm apart (Y20.05, Y20.15, Y20.25), long enough for the planner to recalculate the block under way when
/// the next line arrives. The program has one rest only: the synchronised `M5` after the third stroke (its gap is cut to
/// `REST_TICKS`); the strokes themselves follow each other without a pause.
const SMALL: &str = "G21 G90\nM4 S1000 F6000\nG0 X20 Y20.05\nG1 X40\nG0 X20 Y20.15\nG1 X40\nG0 X20 Y20.25\nG1 X40\nM5\nG0 X0 Y0\n";

/// The test hook `MACHSIM_TAP_PLAN_LATE_PASSES` lets the grbl thread run twelve more passes between its reading a line and its
/// planning it, as a host does that schedules the thread late. Before the fix the stepper went on in those passes: the block under
/// way was recalculated from a later segment, and the steps after it moved.
#[test]
#[ignore = "issue 139: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_line_that_is_planned_late_gives_the_same_steps() {
    let base = scratch_in("steps-139", "late");
    let mut runs = vec![run_program(&base.join("rest"), SMALL, &[])];
    for n in 0..3 {
        runs.push(run_program(
            &base.join(format!("late{n}")),
            SMALL,
            &[("MACHSIM_TAP_PLAN_LATE_PASSES", "12")],
        ));
    }
    assert_equal_runs("a line planned twelve passes late", &runs);
}

/// Edge of the test above at a speed-up (`--speed 1`): there the clock's wait for the sender is 50 ms instead of 300 ms
/// (`SIM_INPUT_WAIT_LIVE_MS`, simulator.c) and is paid back at the speed-up, so a late line must give the same steps as an unhurried
/// run at the same speed and as a run at speed 0.
#[test]
#[ignore = "issue 139: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_line_that_is_planned_late_gives_the_same_steps_at_a_speed_up() {
    let base = scratch_in("steps-139", "late-speed-up");
    let mut runs = vec![run_program(&base.join("speed0"), SMALL, &[])];
    runs.push(run_program_at(&base.join("rest"), SMALL, "1", &[]));
    for n in 0..3 {
        runs.push(run_program_at(
            &base.join(format!("late{n}")),
            SMALL,
            "1",
            &[("MACHSIM_TAP_PLAN_LATE_PASSES", "12")],
        ));
    }
    assert_equal_runs(
        "a line planned twelve passes late at a speed-up, and at speed 0",
        &runs,
    );
}

/// The simulator behind a TCP connection at `speed`, a sender connected, the first (empty) line answered.
fn start_sender(dir: &Path, speed: &str, env: &[(&str, &str)]) -> (Ctl, Sender) {
    std::fs::create_dir_all(dir).unwrap();
    let scenario: PathBuf = root().join(SCENARIO);
    let ctl = Ctl::start_with_env(dir, &scenario, true, &["--tcp", "0", "--speed", speed], env);
    let mut sender = Sender::connect(ctl.tcp());
    sender.send("\n");
    sender.until_reply();
    (ctl, sender)
}

/// Waits until the machine is idle, stops the simulator and returns its steps.
fn finish_sender(mut ctl: Ctl, mut sender: Sender) -> Vec<(u64, String)> {
    while !sender.status().starts_with("<Idle") {
        std::thread::sleep(Duration::from_millis(50));
    }
    let events = ctl.events.clone();
    ctl.stop();
    steps(&events)
}

/// What a line-by-line sender does between an `ok` and its next line.
#[derive(Clone, Copy)]
enum Gap {
    /// Nothing: the next line follows at once.
    None,
    /// 30 ms of silence, well inside the clock's wait of 50 ms at a speed-up.
    Quiet,
    /// A poll (`?`) after 5 ms, the next line after 25 ms more: a status display that polls from a timer, whose `?` falls in
    /// the wait for the line.
    Polled,
}

/// `program` sent line by line, each line ended with `eol` and sent when the `ok` of the line before has been read, with `gap` in
/// between.
fn run_sender(
    dir: &Path,
    program: &str,
    (speed, eol, gap): (&str, &str, Gap),
    env: &[(&str, &str)],
) -> Vec<(u64, String)> {
    let (ctl, mut sender) = start_sender(dir, speed, env);
    for line in program.lines() {
        sender.send(&format!("{line}{eol}"));
        let reply = sender.until_reply().pop().unwrap();
        assert_eq!(reply, "ok", "line {line}");
        match gap {
            Gap::None => {}
            Gap::Quiet => std::thread::sleep(Duration::from_millis(30)),
            Gap::Polled => {
                std::thread::sleep(Duration::from_millis(5));
                sender.raw(b"?");
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }
    finish_sender(ctl, sender)
}

/// A sender that ends its lines with CR LF. grblHAL takes the LF after a CR as part of the same line end and writes no reply for it;
/// the simulator's record of ended lines (mcu.c) has to do the same, or every second `ok` is taken for the answer to an empty line and
/// no longer holds the stepper from the moment it is written, and a segment that ends before the sender's next line is read moves
/// the steps after it. The test hook `MACHSIM_TAP_REPLY_LATE_PASSES` lets the grbl thread run twelve more passes after it noted an
/// `ok`, which makes that gap long enough in every run; the busy host does the same by chance.
#[test]
#[ignore = "issue 139: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_sender_that_ends_its_lines_with_cr_lf_gets_the_same_steps() {
    let base = scratch_in("steps-139", "crlf");
    let late = [("MACHSIM_TAP_REPLY_LATE_PASSES", "24")];
    let mut runs = vec![run_sender(
        &base.join("lf"),
        SMALL,
        ("0", "\n", Gap::None),
        &late,
    )];
    runs.push(run_sender(
        &base.join("rest"),
        SMALL,
        ("0", "\r\n", Gap::None),
        &[],
    ));
    for n in 0..3 {
        runs.push(run_sender(
            &base.join(format!("late{n}")),
            SMALL,
            ("0", "\r\n", Gap::None),
            &late,
        ));
    }
    {
        let _busy = BusyHost::start();
        for n in 0..3 {
            runs.push(run_sender(
                &base.join(format!("load{n}")),
                SMALL,
                ("0", "\r\n", Gap::None),
                &[],
            ));
        }
    }
    assert_equal_runs(
        "CR LF line ends: after the LF, replies late, a busy host",
        &runs,
    );
}

/// At a speed-up the clock waits at most 50 ms for the sender after an `ok`. A status poll that arrives inside that wait is no line:
/// the wait goes on for the line that follows (a sender that answers within the wait gives the same steps, polled or not).
#[test]
#[ignore = "issue 139: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_status_poll_inside_the_wait_for_the_next_line_gives_the_same_steps_at_a_speed_up() {
    let base = scratch_in("steps-139", "poll");
    let mut runs = vec![run_sender(
        &base.join("rest"),
        SMALL,
        ("1", "\n", Gap::Quiet),
        &[],
    )];
    for n in 0..3 {
        runs.push(run_sender(
            &base.join(format!("polled{n}")),
            SMALL,
            ("1", "\n", Gap::Polled),
            &[],
        ));
    }
    assert_equal_runs("a `?` 5 ms after each ok, the next line 25 ms later", &runs);
}

/// Busy loops on every core beside the simulator (the condition of issue 139): the grbl thread and the simulator thread are
/// scheduled late and unevenly, and the steps stay those of a run at rest. The loops stop when the guard goes out of scope.
struct BusyHost {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl BusyHost {
    fn start() -> BusyHost {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
        let threads = (0..cores)
            .map(|_| {
                let stop = stop.clone();
                std::thread::spawn(move || {
                    let mut x = 1u64;
                    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                        x = std::hint::black_box(
                            x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1),
                        );
                    }
                })
            })
            .collect();
        BusyHost { stop, threads }
    }
}

impl Drop for BusyHost {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

#[test]
#[ignore = "issue 139: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_host_with_every_core_busy_gives_the_same_steps() {
    let base = scratch_in("steps-139", "load");
    let mut runs = vec![run_program(&base.join("rest"), SMALL, &[])];
    {
        let _busy = BusyHost::start();
        for n in 0..4 {
            runs.push(run_program(&base.join(format!("load{n}")), SMALL, &[]));
        }
    }
    assert_equal_runs("every core busy", &runs);
}

/// The lines of the feed-hold program before which the sender holds. The planner has 100 blocks (`DEFAULT_PLANNER_BUFFER_BLOCKS`):
/// the first hold comes after more than 100 motions have been sent, and each hold asserts that the planner is full (`Bf:0`).
const HOLDS: [u32; 3] = [111, 151, 191];

/// A sender that holds the feed after an `ok` while the planner is full, waits for `Hold:0` and resumes with `~` and the next line in
/// one packet (a pause button of a sender); the machine stops at the same step in every run. The stepper must not load a segment
/// between the arrival of the `!` and the grbl thread's taking it.
fn run_feed_hold(dir: &Path) -> Vec<(u64, String)> {
    let (ctl, mut sender) = start_sender(dir, "0", &[]);
    for line in ["G21 G90", "M4 S1000 F2400", "G0 X20 Y20"] {
        assert_eq!(sender.reply(line), "ok");
    }
    for i in 0..200u32 {
        let y = 20.0 + f64::from(i) * 0.1;
        let x = if i % 2 == 0 { 23.0 } else { 20.0 };
        let line = format!("G1 X{x:.1} Y{y:.1}\n");
        if HOLDS.contains(&i) {
            // the first byte of the line comes after the hold, in the packet of the `~`
            sender.raw(b"!");
            let held = loop {
                let status = sender.status();
                if status.starts_with("<Hold:0") {
                    break status;
                }
            };
            // `Bf:<free blocks of the planner>,<free bytes of the receive buffer>`: the planner is full, the stated case
            assert!(
                held.contains("|Bf:0,"),
                "the planner is not full at the hold before line {i}: {held}"
            );
            sender.raw(format!("~{line}").as_bytes());
        } else {
            sender.send(&line);
        }
        let reply = sender.until_reply().pop().unwrap();
        assert_eq!(reply, "ok", "line {i}");
    }
    finish_sender(ctl, sender)
}

#[test]
#[ignore = "issue 139: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_feed_hold_right_after_an_ok_stops_at_the_same_step() {
    let base = scratch_in("steps-139", "hold");
    let runs: Vec<_> = (0..6)
        .map(|n| run_feed_hold(&base.join(format!("run{n}"))))
        .collect();
    assert_equal_runs("a feed hold sent right after an ok, planner full", &runs);
}
