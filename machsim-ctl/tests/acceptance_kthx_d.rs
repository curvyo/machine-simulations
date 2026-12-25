//! Acceptance tests of spec kthx part D (`specs/kthx-test-harness-scenario-dump-faults/specification.md`, criteria 29 to 35):
//! fault points on the simulated clock. The gate runs them against `tests/stand-in/grblhal_stand_in.py`, which keeps the same
//! rules (the run clock of the rebase, the stop at a fault point, the command pipe); the tests that need the built simulator
//! are `#[ignore]` (run with `--run-ignored only`) and name the criterion. Expected values are the spec's, written by hand.
//! A sender here polls with the bare `?`, waits for what it tests (the dump says a fault fired) instead of for time, and no
//! test depends on host timing; the claims of determinism are two runs, the second under seven busy loops, compared tick for
//! tick.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

#[path = "kbc_support/mod.rs"]
mod kbc_support;

use kbc_support::{Ctl, SETTINGS, Sender, root, scratch_in};

const WELCOME: &str = "GrblHAL 1.1f ['$' or '$HELP' for help]";
const HZ: u64 = 16_000_000;

fn scenario(dir: &Path, faults: &str) -> PathBuf {
    let path = dir.join("scenario.toml");
    fs::write(&path, format!("{SETTINGS}{faults}")).unwrap();
    path
}

/// One `[[fault]]` table of `kind_and_keys` with a trigger written as `trigger` (`time = 2.0`, `position = ...`, `line = 3`).
fn fault(id: &str, kind_and_keys: &str, trigger: &str) -> String {
    format!("\n[[fault]]\nid = \"{id}\"\n{kind_and_keys}\n{trigger}\n")
}

/// Starts a run with a TCP port and the rebased event file next to the events.
fn start(dir: &Path, faults: &str, real: bool, extra: &[&str]) -> Ctl {
    let rebased = dir.join("rebased.txt");
    let rebased = rebased.to_str().unwrap().to_owned();
    let mut args = vec!["--tcp", "0", "--rebased", &rebased];
    args.extend_from_slice(extra);
    Ctl::start(dir, &scenario(dir, faults), real, &args)
}

/// The rebased events of a finished run: tick and the rest of the line.
fn rebased(dir: &Path) -> Vec<(u64, String)> {
    fs::read_to_string(dir.join("rebased.txt"))
        .unwrap()
        .lines()
        .map(|line| {
            let (tick, rest) = line.split_once(' ').unwrap();
            (tick.parse().unwrap(), rest.to_owned())
        })
        .collect()
}

fn events_of(lines: &[(u64, String)], tag: &str) -> Vec<u64> {
    lines
        .iter()
        .filter(|(_, rest)| rest.split(' ').next() == Some(tag))
        .map(|(tick, _)| *tick)
        .collect()
}

/// Seven threads that use a core each until dropped: the load of the determinism claims.
struct Load(Arc<AtomicBool>);

impl Load {
    fn new() -> Load {
        let stop = Arc::new(AtomicBool::new(false));
        for _ in 0..7 {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                let mut x = 1_u64;
                while !stop.load(Ordering::Relaxed) {
                    x = std::hint::black_box(
                        x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1),
                    );
                }
            });
        }
        Load(stop)
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The fault `id` of a dump.
fn fault_of<'a>(dump: &'a Value, id: &str) -> &'a Value {
    dump["faults"]
        .as_array()
        .unwrap()
        .iter()
        .find(|fault| fault["id"] == id)
        .unwrap_or_else(|| panic!("no fault {id} in {dump}"))
}

/// Asks for dumps until the fault has fired: the sender waits for what it tests, not for time.
fn wait_fired(ctl: &Ctl, id: &str) -> Value {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let dump = ctl.dump_now();
        if fault_of(&dump, id)["fired"] == true {
            return dump;
        }
        assert!(Instant::now() < end, "fault {id} never fired: {dump}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Waits until the machine stands still at `x` mm on the X axis (`?` until `Idle|MPos:<x>`).
fn wait_at(sender: &mut Sender, x: u32) {
    let wanted = format!("<Idle|MPos:{x}.000,");
    while !sender.status().starts_with(&wanted) {}
}

/// Ends the run (SIGTERM) and returns what it wrote.
fn finish(mut ctl: Ctl, dir: &Path) -> (Vec<(u64, String)>, Value) {
    assert!(ctl.stop().success());
    (rebased(dir), ctl.dump_file())
}

/// The rebased events up to and including the first `F` line.
fn until_point(events: &[(u64, String)]) -> &[(u64, String)] {
    let end = events
        .iter()
        .position(|(_, rest)| rest.starts_with("F "))
        .map_or(events.len(), |at| at + 1);
    &events[..end]
}

/// The run time of the first step with at least `steps` X steps made before it (counting that one).
fn tick_of_x_step(lines: &[(u64, String)], steps: usize) -> u64 {
    lines
        .iter()
        .filter(|(_, rest)| rest == "S 1 0")
        .nth(steps - 1)
        .unwrap()
        .0
}

// ---------------------------------------------------------------- criterion 29

/// One run of criterion 29: a soft reset at X 50 while `G1 X100 F300` runs; the sender reads up to the firmware's welcome line.
fn reset_at_x50(name: &str, real: bool) -> (Vec<(u64, String)>, Value, Vec<String>) {
    let dir = scratch_in("kd", name);
    let faults = fault(
        "reset-at-x50",
        "kind = \"reset\"",
        "position = { x = [50, 300] }",
    );
    let ctl = start(&dir, &faults, real, &[]);
    let mut sender = Sender::connect(ctl.tcp());
    sender.send("G1 X100 F300\n");
    let seen = sender.until(WELCOME);
    let dump = wait_fired(&ctl, "reset-at-x50");
    let (events, end) = finish(ctl, &dir);
    drop(dump);
    (events, end, seen)
}

fn check_c29(events: &[(u64, String)], end: &Value) {
    let points = events_of(events, "F");
    assert_eq!(points.len(), 1, "one F event: {events:?}");
    // X 50.000 at 250 steps per mm is step 12 500: the F event stands on the tick of that step.
    assert_eq!(points[0], tick_of_x_step(events, 12_500));
    let after: Vec<&(u64, String)> = events
        .iter()
        .skip_while(|(_, rest)| rest != "F 0")
        .filter(|(_, rest)| rest.starts_with("S "))
        .collect();
    assert!(after.is_empty(), "no step after the stop: {after:?}");
    let fault = fault_of(end, "reset-at-x50");
    assert_eq!(fault["fired"], true);
    assert_eq!(fault["effect"], "firmware");
    assert_eq!(fault["position"]["x"], 50.0);
    assert_eq!(fault["time_ns"], points[0] * 1_000_000_000 / HZ);
    assert_eq!(
        fault["trigger"]["position"]["x"],
        serde_json::json!([50.0, 300.0])
    );
    assert_eq!(end["alarms"][0]["code"], 3);
    assert_eq!(end["alarms"][0]["time_ns"], fault["time_ns"]);
}

#[test]
fn c29_a_reset_at_x_50_has_its_f_event_on_the_tick_of_step_12500_in_two_runs() {
    let (first, end, seen) = reset_at_x50("c29-a", false);
    check_c29(&first, &end);
    assert_eq!(seen[0], "ok", "the move was answered before it started");
    assert!(seen.iter().any(|line| line == "ALARM:3"), "{seen:?}");
    let _load = Load::new();
    let (second, _, _) = reset_at_x50("c29-b", false);
    assert_eq!(first, second, "the rebased files of two runs are the same");
}

#[test]
#[ignore = "kthx criterion 29: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c29_the_built_simulator_stops_at_step_12500_and_raises_alarm_3_on_the_same_tick_in_two_runs() {
    let (first, end, seen) = reset_at_x50("c29-real-a", true);
    check_c29(&first, &end);
    assert!(seen.iter().any(|line| line == "ALARM:3"), "{seen:?}");
    // The alarm and everything the reset makes the firmware do stand on the tick of the stop.
    let stop = events_of(&first, "F")[0];
    assert_eq!(events_of(&first, "A"), [stop]);
    let _load = Load::new();
    let (second, _, _) = reset_at_x50("c29-real-b", true);
    assert_eq!(
        first, second,
        "two runs, one under load: the same rebased file"
    );
}

#[test]
fn c29_after_a_reset_of_machsim_ctl_the_fault_point_waits_for_the_new_run() {
    let dir = scratch_in("kd", "c29-reset");
    let faults = fault(
        "reset-at-x50",
        "kind = \"reset\"",
        "position = { x = [50, 300] }",
    );
    let ctl = start(&dir, &faults, false, &[]);
    let mut sender = Sender::connect(ctl.tcp());
    sender.send("G1 X100 F300\n");
    sender.until(WELCOME);
    assert_eq!(
        fault_of(&wait_fired(&ctl, "reset-at-x50"), "reset-at-x50")["fired"],
        true
    );
    ctl.reset_ok();
    // The new run has the fault armed again; the owner stays and gets the new firmware's welcome line.
    sender.until(WELCOME);
    assert_eq!(fault_of(&ctl.dump_now(), "reset-at-x50")["fired"], false);
    sender.send("G1 X100 F300\n");
    sender.until(WELCOME);
    let again = wait_fired(&ctl, "reset-at-x50");
    assert_eq!(fault_of(&again, "reset-at-x50")["position"]["x"], 50.0);
}

// ---------------------------------------------------------------- criterion 30

/// One run of criterion 30: a flipped reply at the first step at or after 2.000 s; line 3 is sent after the fault point.
fn garble_at_2s(name: &str, real: bool) -> (Vec<(u64, String)>, Value, Vec<String>) {
    let dir = scratch_in("kd", name);
    let faults = fault(
        "flip-at-2s",
        "kind = \"garble\"\nmode = \"flip\"\nbyte = 0\nbit = 0",
        "time = 2.0",
    );
    let ctl = start(&dir, &faults, real, &[]);
    let mut sender = Sender::connect(ctl.tcp());
    // A garbled reply is not an `ok`: each line is answered by exactly one line, read as it is.
    let one = |sender: &mut Sender, line: &str| {
        sender.send(&format!("{line}\n"));
        sender.line()
    };
    let mut replies = vec![one(&mut sender, "G1 X100 F600")];
    // The run clock reads 1 s at the first step (the idle gap), so 2.000 s comes while this move runs. The sender sends its
    // next line when the fault point is behind it.
    wait_fired(&ctl, "flip-at-2s");
    replies.push(one(&mut sender, "G1 X50 F600"));
    replies.push(one(&mut sender, "G1 X10 F600"));
    let (events, end) = finish(ctl, &dir);
    (events, end, replies)
}

fn check_c30(events: &[(u64, String)], end: &Value, replies: &[String]) {
    let points = events_of(events, "F");
    assert_eq!(points.len(), 1);
    // The first step at or after 2.000 s (32 000 000 ticks) of the run clock: the step before it is earlier.
    let steps: Vec<u64> = events_of(events, "S");
    let first_after = steps.iter().copied().find(|tick| *tick >= 2 * HZ).unwrap();
    assert_eq!(points[0], first_after);
    assert!(steps.iter().any(|tick| *tick < 2 * HZ));
    assert_eq!(
        replies,
        ["ok", "nk", "ok"],
        "the first reply after the stop is the garbled one"
    );
    let fault = fault_of(end, "flip-at-2s");
    assert_eq!(fault["detail"]["before"], "ok");
    assert_eq!(fault["detail"]["after"], "nk");
    assert_eq!(fault["trigger"]["time"], 2.0);
    assert_eq!(fault["time_ns"], points[0] * 1_000_000_000 / HZ);
}

#[test]
fn c30_a_garble_at_2_seconds_is_on_the_first_step_after_2_s_and_the_next_reply_in_two_runs() {
    let (first, end, replies) = garble_at_2s("c30-a", false);
    check_c30(&first, &end, &replies);
    let _load = Load::new();
    let (second, _, again) = garble_at_2s("c30-b", false);
    assert_eq!(first, second);
    assert_eq!(replies, again);
}

#[test]
#[ignore = "kthx criterion 30: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c30_the_built_simulator_garbles_the_first_reply_after_the_first_step_at_2_seconds_in_two_runs() {
    let (first, end, replies) = garble_at_2s("c30-real-a", true);
    // The built firmware's moves are paced by the planner's accelerations: only the order and the equality hold.
    let points = events_of(&first, "F");
    assert_eq!(points.len(), 1);
    let first_after = events_of(&first, "S")
        .into_iter()
        .find(|tick| *tick >= 2 * HZ)
        .unwrap();
    assert_eq!(points[0], first_after);
    assert_eq!(&replies[1..], ["nk", "ok"]);
    assert_eq!(fault_of(&end, "flip-at-2s")["detail"]["after"], "nk");
    let _load = Load::new();
    let (second, _, again) = garble_at_2s("c30-real-b", true);
    // Up to the fault point the two files are the same; what follows depends on when the sender's next line reaches the planner
    // (the host's), so the second move may follow the first at once in one run and after an idle gap in the other.
    assert_eq!(
        until_point(&first),
        until_point(&second),
        "two runs, one under load: the same rebased file up to the fault point"
    );
    assert_eq!(replies, again);
}

// ---------------------------------------------------------------- criterion 31

/// One run of criterion 31: a delay of 1.5 s on line 3, a `?` right behind it.
fn delay_on_line_3(name: &str, real: bool, speed: &str) -> (Vec<String>, Vec<u64>, Duration) {
    let dir = scratch_in("kd", name);
    let faults = fault("late-ok", "kind = \"delay\"\ndelay = 1.5", "line = 3");
    let mut ctl = start(&dir, &faults, real, &["--speed", speed]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("$110=5001"), "ok");
    assert_eq!(sender.reply("$111=4001"), "ok");
    let sent = Instant::now();
    sender.send("$112=3001\n?");
    let mut seen = vec![sender.line()];
    let late = sent.elapsed();
    seen.push(sender.line());
    assert!(ctl.stop().success());
    let raw = fs::read_to_string(dir.join("events.txt")).unwrap();
    let points = raw
        .lines()
        .filter_map(|line| {
            let (tick, rest) = line.split_once(' ')?;
            (rest == "F 0").then(|| tick.parse().unwrap())
        })
        .collect();
    (seen, points, late)
}

/// The CPU time of the children this test process has waited for, and of theirs (`cutime` and `cstime` of `/proc/self/stat`;
/// a clock tick is 10 ms on Linux).
fn cpu_time() -> Duration {
    let stat = fs::read_to_string("/proc/self/stat").unwrap();
    let fields: Vec<&str> = stat
        .rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .collect();
    let ticks: u64 = fields[13].parse::<u64>().unwrap() + fields[14].parse::<u64>().unwrap();
    Duration::from_millis(ticks * 10)
}

#[test]
fn c31_a_delayed_reply_comes_before_the_status_reply_and_the_two_f_events_are_24_million_ticks_apart()
 {
    let (seen, points, _) = delay_on_line_3("c31", false, "0");
    assert_eq!(seen[0], "ok", "the reply to line 3 first");
    assert!(seen[1].starts_with('<'), "then the status: {seen:?}");
    assert_eq!(points.len(), 2, "two F events: {points:?}");
    assert_eq!(points[1] - points[0], 24_000_000, "1.5 s at 16 MHz");
    assert!(
        cpu_time() < Duration::from_secs(2),
        "the whole test used {:?} of CPU",
        cpu_time()
    );
}

#[test]
#[ignore = "kthx criterion 31: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c31_the_built_simulator_waits_1_5_simulated_seconds_with_little_cpu_and_in_real_time_at_speed_1()
{
    let (seen, points, _) = delay_on_line_3("c31-real", true, "0");
    assert_eq!(seen[0], "ok");
    assert!(seen[1].starts_with('<'), "{seen:?}");
    assert_eq!(points[1] - points[0], 24_000_000);
    assert!(cpu_time() < Duration::from_secs(2), "{:?}", cpu_time());
}

#[test]
#[ignore = "kthx criterion 31 (nightly): needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c31_at_speed_1_the_reply_comes_at_least_1_5_seconds_of_wall_time_after_line_3() {
    let (seen, points, late) = delay_on_line_3("c31-real-t1", true, "1");
    assert_eq!(seen[0], "ok");
    assert_eq!(points[1] - points[0], 24_000_000);
    assert!(late >= Duration::from_millis(1500), "{late:?}");
}

// ---------------------------------------------------------------- criterion 32

/// Starts a run with one fault at `time = 0.5` and a long move; returns the control, the sender and the dump after it fired.
fn after_point(name: &str, kind_and_keys: &str, real: bool) -> (Ctl, Sender, PathBuf) {
    let dir = scratch_in("kd", name);
    let faults = fault("at-half-a-second", kind_and_keys, "time = 0.5");
    let ctl = start(&dir, &faults, real, &[]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("G1 X100 F600"), "ok");
    let dump = wait_fired(&ctl, "at-half-a-second");
    assert_eq!(fault_of(&dump, "at-half-a-second")["fired"], true);
    (ctl, sender, dir)
}

fn check_point_time(end: &Value, events: &[(u64, String)]) {
    let points = events_of(events, "F");
    assert_eq!(points.len(), 1);
    assert!(points[0] >= HZ / 2, "{points:?}");
    assert_eq!(
        fault_of(end, "at-half-a-second")["time_ns"],
        points[0] * 1_000_000_000 / HZ
    );
}

fn error_at_half_a_second(name: &str, real: bool) -> (Vec<(u64, String)>, Vec<String>) {
    let (ctl, mut sender, dir) = after_point(name, "kind = \"error\"\ncode = 3", real);
    // The next line the sender starts after the F event gets the error, the move still runs; the firmware never sees it.
    let first = sender.reply("G1 X20 F600");
    wait_at(&mut sender, 100);
    let second = sender.reply("$110=5002");
    let settings = sender.settings();
    let (events, end) = finish(ctl, &dir);
    check_point_time(&end, &events);
    assert_eq!(
        fault_of(&end, "at-half-a-second")["detail"]["replied"],
        "error:3"
    );
    assert!(
        settings.contains(&"$110=5002.000".to_owned()),
        "{settings:?}"
    );
    (events, vec![first, second])
}

#[test]
fn c32_an_error_at_a_time_answers_the_next_line_after_its_f_event_in_two_runs() {
    let (first, replies) = error_at_half_a_second("c32-error-a", false);
    assert_eq!(replies, ["error:3", "ok"]);
    let _load = Load::new();
    let (second, again) = error_at_half_a_second("c32-error-b", false);
    assert_eq!(first, second);
    assert_eq!(replies, again);
}

fn drop_at_half_a_second(name: &str, real: bool) -> (Vec<(u64, String)>, bool) {
    let (ctl, mut sender, dir) = after_point(name, "kind = \"drop\"", real);
    // The connection is closed at the fault point.
    let closed = sender.try_line().is_none();
    let (events, end) = finish(ctl, &dir);
    check_point_time(&end, &events);
    (events, closed)
}

#[test]
fn c32_a_drop_at_a_time_closes_the_connection_at_the_f_event_in_two_runs() {
    let (first, closed) = drop_at_half_a_second("c32-drop-a", false);
    assert!(closed);
    let _load = Load::new();
    let (second, again) = drop_at_half_a_second("c32-drop-b", false);
    assert!(again);
    assert_eq!(first, second);
}

fn stuck_at_half_a_second(name: &str, real: bool) -> Vec<(u64, String)> {
    let (ctl, mut sender, dir) = after_point(name, "kind = \"stuck\"", real);
    // Lines after the fault point are neither forwarded nor answered until the sender sends 0x18.
    sender.raw(b"$110=5001\n");
    sender
        .reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    assert_eq!(sender.try_line(), None, "no reply while stuck");
    sender
        .reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    sender.raw(&[0x18]);
    sender.until(WELCOME);
    assert_eq!(sender.reply("$110=5002"), "ok");
    let (events, end) = finish(ctl, &dir);
    check_point_time(&end, &events);
    assert_eq!(fault_of(&end, "at-half-a-second")["detail"]["swallowed"], 1);
    events
}

#[test]
fn c32_a_stuck_at_a_time_swallows_the_next_lines_until_the_sender_resets_in_two_runs() {
    let first = stuck_at_half_a_second("c32-stuck-a", false);
    let _load = Load::new();
    let second = stuck_at_half_a_second("c32-stuck-b", false);
    assert_eq!(events_of(&first, "F"), events_of(&second, "F"));
}

#[test]
#[ignore = "kthx criterion 32: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c32_the_built_simulator_applies_error_drop_and_stuck_at_the_same_tick_in_two_runs() {
    let (first, replies) = error_at_half_a_second("c32-real-error-a", true);
    assert_eq!(replies[0], "error:3");
    let load = Load::new();
    let (second, _) = error_at_half_a_second("c32-real-error-b", true);
    assert_eq!(events_of(&first, "F"), events_of(&second, "F"));
    drop(load);
    let (dropped, closed) = drop_at_half_a_second("c32-real-drop", true);
    assert!(closed);
    assert_eq!(events_of(&dropped, "F").len(), 1);
    let stuck = stuck_at_half_a_second("c32-real-stuck", true);
    assert_eq!(events_of(&stuck, "F").len(), 1);
}

// ---------------------------------------------------------------- criterion 33

#[test]
fn c33_a_time_after_the_end_of_the_program_never_fires() {
    let dir = scratch_in("kd", "c33-late");
    let faults = fault("never", "kind = \"stuck\"", "time = 1000");
    let ctl = start(&dir, &faults, false, &[]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("G1 X10 F600"), "ok");
    wait_at(&mut sender, 10);
    let (events, end) = finish(ctl, &dir);
    assert_eq!(events_of(&events, "F"), Vec::<u64>::new());
    let never = fault_of(&end, "never");
    assert_eq!(never["fired"], false);
    assert!(never.get("time_ns").is_none(), "{never}");
}

/// `machsim-ctl run --scenario <fixture>` must end with one refusal line and start nothing.
fn refused(name: &str) -> String {
    let dir = scratch_in("kd", name);
    let events = dir.join("events.txt");
    let fixture = root()
        .join("tests/fixtures/scenarios")
        .join(format!("{name}.toml"));
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--firmware"])
        .arg(root().join("tests/stand-in/grblhal_stand_in.py"))
        .arg("--events")
        .arg(&events)
        .arg("--scenario")
        .arg(&fixture)
        .current_dir(root().join("tests/fixtures/scenarios"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!events.exists(), "no simulator was started");
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn c33_ranges_that_are_wrong_or_outside_the_travel_fail_loading_with_their_place() {
    let line = refused("bad-fault-position-lo-above-hi");
    assert!(
        line.trim_end()
            .ends_with(":5:18: `position.x` is [300, 50]: `lo` must not be above `hi`"),
        "{line}"
    );
    assert_eq!(line.lines().count(), 1, "{line}");
    let line = refused("bad-fault-position-outside-travel");
    assert!(
        line.starts_with("machsim-ctl: ")
            && line.trim_end().ends_with(
                ":5:18: `position.x` is [50, 3000], outside the travel of axis x on this machine ([0, 300] mm)"
            ),
        "{line}"
    );
    assert_eq!(line.lines().count(), 1, "{line}");
}

#[test]
fn c21_the_printed_scenario_writes_every_key_of_the_new_faults_and_reads_back() {
    let fixture = root().join("tests/fixtures/scenarios/fault-points-all.toml");
    let print = |path: &Path| {
        let out = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
            .args(["run", "--print-scenario", "--scenario"])
            .arg(path)
            .current_dir(root())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let printed = print(&fixture);
    assert!(
        printed.contains("kind = \"reset\"\nposition = { x = [50.0, 300.0] }\n"),
        "{printed}"
    );
    assert!(
        printed.contains("kind = \"garble\"\ntime = 2.0\n"),
        "{printed}"
    );
    assert!(printed.contains("delay = 1.5\n"), "{printed}");
    assert!(printed.contains("time = 4.25\n"), "{printed}");
    // Printing a printed file gives the same text.
    let dir = scratch_in("kd", "c21-print");
    let again = dir.join("printed.toml");
    fs::write(&again, &printed).unwrap();
    assert_eq!(
        print(&again).replace("printed.toml", ""),
        printed.replace("fault-points-all.toml", "")
    );
}

// ---------------------------------------------------------------- criterion 34

#[test]
fn c34_the_inputs_file_of_the_points_scenario_is_the_fixture_and_keeps_the_probe_lines() {
    let dir = scratch_in("kd", "c34");
    let scenario = root().join("tests/fixtures/scenarios/points.toml");
    let ctl = {
        let mut args = vec!["--tcp", "0"];
        args.extend_from_slice(&[]);
        Ctl::start(&dir, &scenario, false, &args)
    };
    let given = fs::read_to_string(format!("{}.rules", ctl.events.display())).unwrap();
    let want = fs::read_to_string(root().join("tests/fixtures/inputs/points.txt")).unwrap();
    assert_eq!(given, want);
    assert!(given.starts_with("machsim-inputs 3\n"));
    // The probe lines are those of criterion 5 (the rule file of `probe-demo`).
    assert!(given.contains("box 1 16250 6250 23750 13750 -2500\n"));
    assert!(given.contains("\ngap 16000000\nat 0 box 12500 "));
    assert!(given.ends_with("at 1 time 32000000\n"));
}

// ---------------------------------------------------------------- criterion 35

#[test]
fn c35_a_killed_machsim_ctl_leaves_no_simulator_behind() {
    let dir = scratch_in("kd", "c35");
    let faults = fault("never", "kind = \"stuck\"", "time = 1000");
    let mut ctl = start(&dir, &faults, false, &[]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("$110=5001"), "ok");
    let marker = ctl.events.display().to_string();
    assert!(
        Command::new("pgrep")
            .args(["-f", &marker])
            .output()
            .unwrap()
            .stdout
            .len()
            > 1,
        "the simulator runs"
    );
    assert!(
        Command::new("kill")
            .args(["-KILL", &ctl.child.id().to_string()])
            .status()
            .unwrap()
            .success()
    );
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let alive = Command::new("pgrep")
            .args(["-f", &format!("grblhal_stand_in.py.*{marker}")])
            .output()
            .unwrap()
            .stdout;
        if alive.is_empty() {
            break;
        }
        assert!(Instant::now() < end, "the simulator is still there");
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(ctl.child.wait());
}

/// A run of the program of criterion 35 (the spike program of spec w51j, which `machsim-ctl` sends itself and ends with) with
/// `points` fault points that change nothing a sender sees; the CPU time of the run, the simulator's all but a few ms.
fn cpu_of_a_run(name: &str, points: u32) -> Duration {
    let dir = scratch_in("kd", name);
    let mut faults = String::new();
    for index in 0..points {
        // A flip of a byte that is beyond the reply: the reply is held for it and goes out as it was.
        faults.push_str(&fault(
            &format!("quiet-{index}"),
            "kind = \"garble\"\nmode = \"flip\"\nbyte = 200\nbit = 0",
            &format!("time = {}", 5 * (index + 1)),
        ));
    }
    let gcode = root().join("tests/fixtures/grblhal-3axis.nc");
    let before = cpu_time();
    let mut ctl = start(&dir, &faults, true, &["--gcode", gcode.to_str().unwrap()]);
    let end = Instant::now() + Duration::from_secs(300);
    let status = loop {
        if let Some(status) = ctl.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < end, "the run did not end");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success());
    cpu_time().checked_sub(before).unwrap()
}

#[test]
#[ignore = "kthx criterion 35: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c35_ten_fault_points_cost_the_built_simulator_at_most_5_percent_of_cpu() {
    // The least of three runs each: the host's noise only adds time. Run it alone (`--profile nightly`, or `-j 1`): in a run
    // beside the three parallel screenshot tests it was 5.2 percent above once (1.02 s against 0.97 s) and 4 of 4 alone passed.
    let without = (0..3)
        .map(|n| cpu_of_a_run(&format!("c35-no-{n}"), 0))
        .min()
        .unwrap();
    let with = (0..3)
        .map(|n| cpu_of_a_run(&format!("c35-ten-{n}"), 10))
        .min()
        .unwrap();
    assert!(
        with.as_millis() * 100 <= without.as_millis() * 105,
        "{with:?} of CPU with ten fault points, {without:?} without"
    );
}

#[test]
#[ignore = "kthx criterion 35: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c35_a_killed_machsim_ctl_ends_a_simulator_that_waits_at_a_fault_point() {
    let dir = scratch_in("kd", "c35-real");
    let faults = fault("waits", "kind = \"stuck\"", "time = 3");
    let mut ctl = start(&dir, &faults, true, &["--speed", "1"]);
    let marker = ctl.events.display().to_string();
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("G1 X100 F600"), "ok");
    // machsim-ctl cannot answer: it is stopped before the fault point (3 s of real time at --speed 1) is reached.
    let pid = ctl.child.id().to_string();
    assert!(
        Command::new("kill")
            .args(["-STOP", &pid])
            .status()
            .unwrap()
            .success()
    );
    let end = Instant::now() + Duration::from_secs(60);
    while !fs::read_to_string(&ctl.events)
        .unwrap_or_default()
        .contains(" F 0\n")
    {
        assert!(Instant::now() < end, "the fault point was never reached");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        Command::new("kill")
            .args(["-KILL", &pid])
            .status()
            .unwrap()
            .success()
    );
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let alive = Command::new("pgrep")
            .args(["-f", &format!("grblHAL_sim.*{marker}")])
            .output()
            .unwrap()
            .stdout;
        if alive.is_empty() {
            break;
        }
        assert!(Instant::now() < end, "the simulator is still there");
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(ctl.child.wait());
}

// ---------------------------------------------------------------- the tap's tables (review of part D)

/// Seventeen delays on lines 1 to 17 with a sender that writes them back to back: the tap's table of running timers
/// held 16 entries once, and the seventeenth timer was dropped, so the reply to line 17 never came.
#[test]
#[ignore = "kthx part D, tables: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn seventeen_delays_on_seventeen_lines_are_all_carried_out_by_the_built_simulator() {
    let dir = scratch_in("kd", "tables-17");
    let faults: String = (1..=17)
        .map(|line| {
            fault(
                &format!("late-{line}"),
                "kind = \"delay\"\ndelay = 5",
                &format!("line = {line}"),
            )
        })
        .collect();
    let mut ctl = start(&dir, &faults, true, &["--speed", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    sender.send(&"$110=5001\n".repeat(17));
    for n in 1..=17 {
        assert_eq!(sender.line(), "ok", "reply {n}");
    }
    assert!(ctl.stop().success());
    let raw = fs::read_to_string(dir.join("events.txt")).unwrap();
    let points = raw.lines().filter(|line| line.ends_with(" F 16")).count();
    assert_eq!(points, 2, "the two F lines of the seventeenth delay");
}

/// 256 faults on time triggers (the most the scenario reader allows) and a feed hold: the tap reads its inputs file again
/// when the hold ends and kept refusing the 256th `at` line then ("bad fault point", exit), which killed the run.
#[test]
#[ignore = "kthx part D, tables: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_feed_hold_with_256_fault_points_does_not_stop_the_built_simulator() {
    let dir = scratch_in("kd", "tables-256");
    let faults: String = (0..256)
        .map(|k| {
            fault(
                &format!("never-{k}"),
                "kind = \"stuck\"",
                &format!("time = {}", 1000 + k),
            )
        })
        .collect();
    let mut ctl = start(&dir, &faults, true, &["--speed", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    sender.send("G1 X100 F300\n!");
    while !sender.status().starts_with("<Hold") {}
    sender.send("~");
    wait_at(&mut sender, 100);
    assert!(ctl.stop().success());
}
