//! Acceptance tests of spec anjs part B (`specs/anjs-limit-home-door-estop-inputs/specification.md`, criteria 16 to 24):
//! scripted control inputs (door, e-stop, reset, feed hold, cycle start) at a position or a line. The gate runs them against
//! `tests/stand-in/grblhal_stand_in.py`, which keeps the same rules (the pipe command `input`, `N` letters, `R` states, the
//! hold behind a door); the tests that need the built simulator are `#[ignore]` (run with `--run-ignored only`) and name
//! the criterion. Expected values are the spec's, written by hand, with its dated notes: the `?` words `Door:1`, `Door:0` and
//! `Hold:0` last as long as the simulated clock says, which at `--speed 0` is a few milliseconds of host time, so a test waits
//! for the state that stays (`Door:0` waits for the cycle start) and reads the others from the dump. A sender here polls with
//! the bare `?`, waits for the end position after an `ok`, and follows the firmware's recovery sequence after an alarm.
//! No test depends on host timing; the claims of determinism are two runs, the second under seven busy loops.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

#[path = "kbc_support/mod.rs"]
mod kbc_support;

use kbc_support::{Ctl, Sender, root, scratch_in};

const UNLOCK_MESSAGE: &str = "[MSG:'$H'|'$X' to unlock]";

fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures/scenarios").join(name)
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

/// A run of `machsim-ctl run` with a TCP sender (spec anjs part B, Proposal: the built-in machine, which stands at its origin; a
/// machine that starts inside the range of a `position` trigger, such as the limits router at X 150, fires it while it homes).
struct Session {
    ctl: Ctl,
    sender: Sender,
    dir: PathBuf,
}

fn open(name: &str, scenario: &Path, real: bool) -> Session {
    let dir = scratch_in("ab", name);
    let rebased = dir.join("rebased.txt");
    let ctl = Ctl::start(
        &dir,
        scenario,
        real,
        &["--tcp", "0", "--rebased", rebased.to_str().unwrap()],
    );
    let sender = Sender::connect(ctl.tcp());
    Session { ctl, sender, dir }
}

/// What a finished run left: the rebased events, the raw events and the end dump.
struct Ended {
    rebased: Vec<(u64, String)>,
    raw: Vec<String>,
    dump: Value,
}

impl Session {
    fn finish(mut self) -> Ended {
        assert!(self.ctl.stop().success());
        Ended {
            rebased: rebased(&self.dir),
            raw: fs::read_to_string(&self.ctl.events)
                .unwrap()
                .lines()
                .map(str::to_owned)
                .collect(),
            dump: self.ctl.dump_file(),
        }
    }

    /// Polls with the bare `?` until `done` is satisfied by the status; returns the words seen on the way and the last status.
    fn poll(&mut self, what: &str, done: impl Fn(&str) -> bool) -> (Vec<String>, String) {
        let end = Instant::now() + Duration::from_secs(120);
        let mut words: Vec<String> = Vec::new();
        loop {
            let status = ask_status(&mut self.sender);
            let word = status[1..]
                .split(['|', '>'])
                .next()
                .unwrap_or_default()
                .to_owned();
            if words.last() != Some(&word) {
                words.push(word);
            }
            if done(&status) {
                return (words, status);
            }
            assert!(
                Instant::now() < end,
                "never reached {what}: {words:?} {status}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Waits until the machine stands still on X at `x` mm (`Idle` with that `MPos`).
    fn wait_at(&mut self, x: u32) {
        let wanted = format!("<Idle|MPos:{x}.000,");
        self.poll(&format!("X {x}"), |status| status.starts_with(&wanted));
    }
}

/// The status line the firmware answers to a bare `?`, asked again every few seconds: a `?` that reaches the firmware just before
/// it resets (a reset input, an e-stop) is thrown away with the rest of its input and never answered.
fn ask_status(sender: &mut Sender) -> String {
    use std::io::BufRead;
    let asked = Instant::now();
    loop {
        assert!(
            asked.elapsed() < Duration::from_secs(60),
            "no status report to a bare `?` asked again every 3 s for 60 s"
        );
        sender.raw(b"?");
        sender
            .reader
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        let mut answer = None;
        while answer.is_none() && Instant::now() < end {
            let mut line = String::new();
            match sender.reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let line = line.trim_end_matches(['\r', '\n']);
                    if line.starts_with('<') {
                        answer = Some(line.to_owned());
                    }
                }
            }
        }
        sender
            .reader
            .get_ref()
            .set_read_timeout(Some(kbc_support::WITHIN))
            .unwrap();
        if let Some(status) = answer {
            return status;
        }
    }
}

/// The next line that is not a status report: a bare `?` that `ask_status` asked again may be answered twice (the first answer
/// came late), and the second report then stands in the stream where a reply is read.
fn next_reply(sender: &mut Sender) -> String {
    loop {
        let line = sender.line();
        if !line.starts_with('<') {
            return line;
        }
    }
}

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

/// The lines whose tag is one of `tags`, with their rebased tick.
fn tagged(events: &[(u64, String)], tags: &[&str]) -> Vec<(u64, String)> {
    events
        .iter()
        .filter(|(_, rest)| tags.contains(&rest.split(' ').next().unwrap_or_default()))
        .cloned()
        .collect()
}

fn fault_of<'a>(dump: &'a Value, id: &str) -> &'a Value {
    dump["faults"]
        .as_array()
        .unwrap()
        .iter()
        .find(|fault| fault["id"] == id)
        .unwrap_or_else(|| panic!("no fault {id} in {dump}"))
}

/// The `Pn:` letters of a status line.
fn pins(status: &str) -> String {
    status
        .trim_end_matches('>')
        .split('|')
        .find_map(|field| field.strip_prefix("Pn:"))
        .unwrap_or_default()
        .to_owned()
}

/// The states of the dump, as words.
fn states(dump: &Value) -> Vec<String> {
    dump["states"].as_array().map_or_else(Vec::new, |list| {
        list.iter()
            .map(|state| state["state"].as_str().unwrap().to_owned())
            .collect()
    })
}

/// The inputs of the dump: the active ones after each change.
fn inputs(dump: &Value) -> Vec<Vec<String>> {
    dump["inputs"].as_array().map_or_else(Vec::new, |list| {
        list.iter()
            .map(|input| {
                input["active"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|name| name.as_str().unwrap().to_owned())
                    .collect()
            })
            .collect()
    })
}

/// Whether `names` appear in `list` in this order (not necessarily next to each other).
fn in_order(list: &[String], names: &[&str]) -> bool {
    let mut wanted = names.iter();
    let mut next = wanted.next();
    for item in list {
        if next == Some(&item.as_str()) {
            next = wanted.next();
        }
    }
    next.is_none()
}

fn near(value: &Value, want: f64) {
    let got = value.as_f64().unwrap();
    assert!((got - want).abs() <= 0.0015, "{got} vs {want}");
}

// ---------------------------------------------------------------- criteria 16 and 17

/// One run of criterion 16: the door opens at X 50 during `G1 X100 F600` for two seconds of the firmware's clock, the
/// machine holds, the door closes, `~` resumes.
fn door_run(name: &str, real: bool) -> (Ended, Vec<String>, String) {
    let mut session = open(name, &fixture("door.toml"), real);
    session.sender.send("G1 X100 F600\n");
    assert_eq!(session.sender.line(), "ok");
    // The door closes when the firmware's clock says: what stays is `Door:0`, the door closed and the machine waiting for `~`.
    let (words, closed) = session.poll("the door closed", |status| status.starts_with("<Door:0"));
    session.sender.send("~");
    session.wait_at(100);
    (session.finish(), words, closed)
}

fn check_c16(ended: &Ended, words: &[String], closed: &str) {
    assert!(
        words.iter().any(|word| word.starts_with("Door:")),
        "the sender saw the door state: {words:?}"
    );
    assert!(
        !pins(closed).contains('D'),
        "the closed door is not in Pn: {closed}"
    );
    let dump = &ended.dump;
    // The door input changed at the first step at or above X 50.000, and went back: two changes after the homing's.
    let changes = inputs(dump);
    let door: Vec<&Vec<String>> = changes
        .iter()
        .filter(|active| active.iter().any(|name| name == "door") || active.is_empty())
        .collect();
    assert!(
        changes
            .windows(2)
            .any(|pair| pair[0].iter().any(|name| name == "door") && pair[1].is_empty()),
        "the door opened and closed: {changes:?} {door:?}"
    );
    let opening = fault_of(dump, "door-opens");
    assert_eq!(opening["fired"], true);
    assert_eq!(opening["effect"], "firmware");
    assert_eq!(opening["detail"]["pin"], "door");
    assert_eq!(opening["detail"]["level"], "on");
    near(&opening["position"]["x"], 50.0);
    let sequence = states(dump);
    assert!(
        in_order(&sequence, &["run", "door", "idle"]),
        "the states: {sequence:?}"
    );
    near(&dump["position"]["x"], 100.0);
    // The door's own lines of the event file: `N D` at the tick of the fault point, then `N -` two seconds of the firmware's clock
    // later (the raw file; the rebased one puts a change while the machine waits on the tick of the event before it).
    let raw_points: Vec<&String> = ended
        .raw
        .iter()
        .filter(|line| line.ends_with(" N D"))
        .collect();
    assert_eq!(raw_points.len(), 1, "{:?}", ended.raw);
    let door_at: u64 = raw_points[0].split(' ').next().unwrap().parse().unwrap();
    let back = ended
        .raw
        .iter()
        .position(|line| line.ends_with(" N D"))
        .unwrap();
    let off_line = ended.raw[back..]
        .iter()
        .find(|line| line.ends_with(" N -"))
        .unwrap();
    let closed_at: u64 = off_line.split(' ').next().unwrap().parse().unwrap();
    assert!(
        (closed_at - door_at).abs_diff(32_000_000) <= 1,
        "2 s of the 16 MHz clock apart: {door_at} {closed_at}"
    );
}

#[test]
fn c16_the_door_opens_at_x_50_the_machine_holds_the_door_closes_and_tilde_resumes() {
    let (ended, words, closed) = door_run("c16", false);
    check_c16(&ended, &words, &closed);
}

#[test]
#[ignore = "anjs criterion 16: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c16_the_built_simulator_holds_behind_the_door_and_goes_on_with_tilde() {
    let (ended, words, closed) = door_run("c16-real", true);
    check_c16(&ended, &words, &closed);
    // The firmware's own states: the door state in the dump comes with the cycle before it.
    assert_eq!(ended.dump["alarms"], serde_json::json!([]));
}

#[test]
fn c17_two_runs_of_the_door_give_the_same_steps_inputs_and_states() {
    let (first, _, _) = door_run("c17-a", false);
    let _load = Load::new();
    let (second, _, _) = door_run("c17-b", false);
    assert_eq!(
        tagged(&first.rebased, &["S", "N", "R"]),
        tagged(&second.rebased, &["S", "N", "R"]),
        "S, N and R lines of the two rebased files"
    );
}

#[test]
#[ignore = "anjs criterion 17: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c17_the_built_simulator_decelerates_after_the_door_by_the_same_steps_in_two_runs() {
    let (first, _, _) = door_run("c17-real-a", true);
    let _load = Load::new();
    let (second, _, _) = door_run("c17-real-b", true);
    let (one, two) = (
        through(&first.rebased, "N D", "N -"),
        through(&second.rebased, "N D", "N -"),
    );
    assert_eq!(
        one, two,
        "S, N and R lines of the two rebased files up to the door closing"
    );
    // After the cycle start the move goes on to its end: the same number of steps.
    assert_eq!(
        tagged(&first.rebased, &["S"]).len(),
        tagged(&second.rebased, &["S"]).len()
    );
    // The deceleration after the door opened is part of it: steps lie between the `N D` line and the next `N -`.
    let from = one.iter().position(|(_, rest)| rest == "N D").unwrap();
    let steps = one[from..]
        .iter()
        .take_while(|(_, rest)| rest != "N -")
        .filter(|(_, rest)| rest.starts_with("S "))
        .count();
    assert!(steps > 0, "the machine decelerated");
}

// ---------------------------------------------------------------- criterion 18

/// One run of criterion 18: an e-stop at X 30 stops the machine at that step, and the sender recovers by the firmware's sequence
/// once the input is off again (its own fault before the fourth line: the move, `$X`, `$X` after the reset, then `$$`).
fn estop_run(name: &str, real: bool) -> (Ended, Vec<String>) {
    let mut session = open(name, &fixture("estop-release.toml"), real);
    let mut seen: Vec<String> = Vec::new();
    session.sender.send("G1 X100 F600\n");
    assert_eq!(session.sender.line(), "ok");
    // The alarm is the firmware's own, with its message.
    seen.extend(session.sender.until("ALARM:10"));
    seen.push(session.sender.line());
    let (_, alarm) = session.poll("the alarm", |status| status.starts_with("<Alarm"));
    assert!(pins(&alarm).contains('E'), "the e-stop in Pn: {alarm}");
    // While the input is on, `$X` and a soft reset do not unlock: the firmware stays in its alarm loop and the reset byte shows
    // nothing (no welcome line), so the test only sees that the state and the refusal stay.
    assert_eq!(session.sender.reply("$X"), "error:79");
    session.sender.send("\x18");
    assert_eq!(session.sender.reply("$X"), "error:79");
    let (_, still) = session.poll("still in alarm", |status| status.starts_with("<Alarm"));
    assert!(pins(&still).contains('E'), "{still}");
    // Line four presses the input off (its own fault); the line then goes on.
    let lines = session.sender.command("$$");
    assert_eq!(lines.last().map(String::as_str), Some("ok"), "{lines:?}");
    let (_, released) = session.poll("the input off", |status| !pins(status).contains('E'));
    assert!(
        released.starts_with("<Alarm"),
        "still in alarm until the reset: {released}"
    );
    // The firmware's recovery: a soft reset, its unlock message, then `$X`.
    session.sender.send("\x18");
    seen.extend(session.sender.until(UNLOCK_MESSAGE));
    let unlocked = session.sender.command("$X");
    assert_eq!(
        unlocked.last().map(String::as_str),
        Some("ok"),
        "{unlocked:?}"
    );
    let (_, idle) = session.poll("idle again", |status| status.starts_with("<Idle"));
    assert!(!pins(&idle).contains('E'), "{idle}");
    (session.finish(), seen)
}

fn check_c18(ended: &Ended) {
    let dump = &ended.dump;
    assert_eq!(dump["alarms"][0]["code"], 10);
    let fault = fault_of(dump, "estop-presses");
    assert_eq!(fault["fired"], true);
    near(&fault["position"]["x"], 30.0);
    // The last step is the one that reached X 30.000: the machine stands there, and no step follows the stop.
    near(&dump["position"]["x"], 30.0);
    let from = ended
        .rebased
        .iter()
        .position(|(_, rest)| rest.starts_with("F 0"))
        .unwrap();
    assert!(
        !ended.rebased[from..]
            .iter()
            .any(|(_, rest)| rest.starts_with("S ")),
        "no step after the e-stop"
    );
    assert!(inputs(dump).iter().any(|active| active == &["estop"]));
    assert_eq!(inputs(dump).last().unwrap(), &Vec::<String>::new());
    assert!(
        in_order(&states(dump), &["alarm", "idle"]),
        "{:?}",
        states(dump)
    );
}

#[test]
fn c18_an_estop_at_x_30_stops_at_that_step_and_only_the_firmware_s_sequence_unlocks_it() {
    let (ended, _) = estop_run("c18", false);
    check_c18(&ended);
}

#[test]
#[ignore = "anjs criterion 18: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c18_the_built_simulator_raises_alarm_10_at_x_30_and_unlocks_after_the_input_is_off() {
    let (ended, seen) = estop_run("c18-real", true);
    check_c18(&ended);
    assert!(
        seen.iter()
            .any(|line| line.starts_with("[MSG:Emergency stop")),
        "the firmware's e-stop message: {seen:?}"
    );
}

#[test]
fn c18_two_runs_of_the_estop_stop_at_the_same_step() {
    let (first, _) = estop_run("c18-a", false);
    let _load = Load::new();
    let (second, _) = estop_run("c18-b", false);
    assert_eq!(
        until_alarm(&first.rebased),
        until_alarm(&second.rebased),
        "up to the alarm the rebased files are the same"
    );
}

#[test]
#[ignore = "anjs criterion 18: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c18_two_runs_on_the_built_simulator_stop_at_the_same_step_and_tick() {
    let (first, _) = estop_run("c18-real-a", true);
    let _load = Load::new();
    let (second, _) = estop_run("c18-real-b", true);
    assert_eq!(until_alarm(&first.rebased), until_alarm(&second.rebased));
}

/// The S, N and R lines up to and including the first `then` line after the first `first` line (both the events' text without the
/// tick, `N D` and `N -`): the moment the input has done its part. What the firmware's planner does after a cycle start is its own
/// (the first steps of the acceleration after a resume differ by a fraction of a millisecond from run to run on the built
/// simulator, host timing in the restart of the held block), so the claims of determinism of the built simulator stop there.
fn through(events: &[(u64, String)], first: &str, then: &str) -> Vec<(u64, String)> {
    let from = events
        .iter()
        .position(|(_, rest)| rest == first)
        .unwrap_or_else(|| panic!("no {first} line"));
    let end = events[from..]
        .iter()
        .position(|(_, rest)| rest == then)
        .map_or(events.len(), |at| from + at + 1);
    tagged(&events[..end], &["S", "N", "R"])
}

/// The S, N, R, F and A lines up to and including the first `A` line.
fn until_alarm(events: &[(u64, String)]) -> Vec<(u64, String)> {
    let end = events
        .iter()
        .position(|(_, rest)| rest.starts_with("A "))
        .map_or(events.len(), |at| at + 1);
    tagged(&events[..end], &["S", "N", "R", "F", "A"])
}

// ---------------------------------------------------------------- criterion 19

/// One run of criterion 19: a reset input for 10 ms at X 30 during `G1 X100 F600`.
fn reset_run(name: &str, real: bool) -> Ended {
    let mut session = open(name, &fixture("input-reset.toml"), real);
    session.sender.send("G1 X100 F600\n");
    assert_eq!(session.sender.line(), "ok");
    // The firmware behaves as after 0x18 in motion.
    let (_, alarm) = session.poll("the alarm", |status| status.starts_with("<Alarm"));
    assert!(alarm.contains("MPos:30.000,"), "{alarm}");
    session.finish()
}

fn check_c19(ended: &Ended) {
    assert_eq!(ended.dump["alarms"][0]["code"], 3);
    near(&ended.dump["position"]["x"], 30.0);
    let fault = fault_of(&ended.dump, "reset-presses");
    assert_eq!(fault["fired"], true);
    near(&fault["position"]["x"], 30.0);
}

#[test]
fn c19_a_reset_input_at_x_30_is_alarm_3_with_the_last_step_at_x_30_in_two_runs() {
    let first = reset_run("c19-a", false);
    check_c19(&first);
    let _load = Load::new();
    let second = reset_run("c19-b", false);
    assert_eq!(until_alarm(&first.rebased), until_alarm(&second.rebased));
}

#[test]
#[ignore = "anjs criterion 19: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c19_the_built_simulator_raises_alarm_3_for_a_reset_input_in_motion_in_two_runs() {
    let first = reset_run("c19-real-a", true);
    check_c19(&first);
    let _load = Load::new();
    let second = reset_run("c19-real-b", true);
    assert_eq!(until_alarm(&first.rebased), until_alarm(&second.rebased));
}

// ---------------------------------------------------------------- criterion 20

/// One run of criterion 20: a feed hold for 10 ms at X 30, and the cycle start input as the sender's third line: the machine
/// is at rest in its hold when that line comes (the broker holds it until then).
fn hold_run(name: &str, real: bool) -> Ended {
    let mut session = open(name, &fixture("input-hold-start.toml"), real);
    session.sender.send("G1 X100 F600\n");
    assert_eq!(session.sender.line(), "ok");
    // The start input is pressed once the machine has stopped in its hold; `$G` is the line that waited for it.
    let parser = session.sender.command("$G");
    assert_eq!(parser.last().map(String::as_str), Some("ok"), "{parser:?}");
    session.wait_at(100);
    session.finish()
}

fn check_c20(ended: &Ended) {
    let dump = &ended.dump;
    let hold = fault_of(dump, "hold-presses");
    assert_eq!(hold["fired"], true);
    near(&hold["position"]["x"], 30.0);
    let start = fault_of(dump, "start-presses");
    assert_eq!(start["fired"], true);
    // The press came when the machine stood: a little beyond X 30 (the hold's deceleration), never at X 30 itself.
    assert!(start["position"]["x"].as_f64().unwrap() > 30.0, "{start}");
    assert!(
        in_order(&states(dump), &["run", "hold", "run", "idle"]),
        "{:?}",
        states(dump)
    );
    let changes = inputs(dump);
    assert!(
        changes
            .iter()
            .any(|active| active.iter().any(|name| name == "hold")),
        "{changes:?}"
    );
    assert!(
        changes
            .iter()
            .any(|active| active.iter().any(|name| name == "start")),
        "{changes:?}"
    );
    near(&dump["position"]["x"], 100.0);
}

#[test]
fn c20_a_hold_at_x_30_and_a_start_input_at_the_next_line_resume_the_move_in_two_runs() {
    let first = hold_run("c20-a", false);
    check_c20(&first);
    let _load = Load::new();
    let second = hold_run("c20-b", false);
    assert_eq!(
        tagged(&first.rebased, &["S", "N", "R"]),
        tagged(&second.rebased, &["S", "N", "R"])
    );
}

#[test]
#[ignore = "anjs criterion 20: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c20_the_built_simulator_holds_at_x_30_and_resumes_after_the_start_input_in_two_runs() {
    let first = hold_run("c20-real-a", true);
    check_c20(&first);
    let _load = Load::new();
    let second = hold_run("c20-real-b", true);
    assert_eq!(
        through(&first.rebased, "N H", "N S"),
        through(&second.rebased, "N H", "N S"),
        "up to the start input"
    );
    assert_eq!(
        tagged(&first.rebased, &["S"]).len(),
        tagged(&second.rebased, &["S"]).len()
    );
}

#[test]
#[ignore = "anjs criterion 20: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c20_the_start_input_of_a_line_is_released_exactly_its_duration_after_the_press_in_two_runs() {
    // Review finding: the `timer` for the `duration` used to reach the tap after the clock had run on, so the release came at a
    // host-dependent tick (and the `N` line of it carried that tick, while the `F` line claimed the nominal one).
    let tick_of = |line: &String| line.split(' ').next().unwrap().parse::<u64>().unwrap();
    for name in ["c20-timer-a", "c20-timer-b"] {
        let ended = hold_run(name, true);
        let start = 1; // `start-presses` is the second fault of the scenario
        let ticks: Vec<u64> = ended
            .raw
            .iter()
            .filter(|line| line.ends_with(&format!(" F {start}")))
            .map(tick_of)
            .collect();
        assert_eq!(ticks.len(), 2, "the press and its timer: {ticks:?}");
        assert_eq!(
            ticks[1] - ticks[0],
            160_000,
            "0.01 s on the firmware's clock after the press"
        );
        // The input goes back on the tick after its timer's `F` line, as at a fault point.
        let release = ended.raw.iter().find(|line| tick_of(line) == ticks[1] + 1);
        assert!(
            release.is_some_and(|line| line.ends_with(" N -")),
            "{release:?}"
        );
    }
}

// ---------------------------------------------------------------- criterion 21

/// One run of criterion 21: a five-line program of moves; the door opens before the third line and closes before the fifth. The
/// firmware answers no motion line behind an open door, so lines 3 to 5 are answered when `~` has gone on with the move.
fn lines_run(name: &str, real: bool) -> Ended {
    let mut session = open(name, &fixture("input-lines.toml"), real);
    for (target, feed) in [(20, " F600"), (40, "")] {
        let reply = session.sender.command(&format!("G1 X{target}{feed}"));
        assert_eq!(reply.last().map(String::as_str), Some("ok"), "{reply:?}");
    }
    // The door fault holds line 3 until the machine stands at X 40 and the input is pressed: the line then goes on and is held
    // behind the open door (queued, not answered), line 4 too, and the fault before line 5 releases the input.
    for target in [60, 80, 100] {
        session.sender.send(&format!("G1 X{target}\n"));
    }
    session.poll("the door closed", |status| status.starts_with("<Door:0"));
    session.sender.send("~");
    for _ in 0..3 {
        assert_eq!(next_reply(&mut session.sender), "ok");
    }
    session.wait_at(100);
    session.finish()
}

fn check_c21(ended: &Ended) {
    let dump = &ended.dump;
    let opens = fault_of(dump, "door-opens-before-3");
    let closes = fault_of(dump, "door-closes-before-5");
    assert_eq!(opens["fired"], true);
    assert_eq!(closes["fired"], true);
    // Both presses came with the machine at rest at X 40: line 2's move was done, line 3 queued behind the door.
    near(&opens["position"]["x"], 40.0);
    near(&closes["position"]["x"], 40.0);
    // The `N` event of the door lies inside the idle group: the last idle marker before it is `I 1`.
    let at = ended
        .raw
        .iter()
        .position(|line| line.ends_with(" N D"))
        .unwrap();
    let marker = ended.raw[..at]
        .iter()
        .rev()
        .find(|line| line.split(' ').nth(1) == Some("I"))
        .unwrap();
    assert!(marker.ends_with(" I 1"), "{marker}");
    // No step between the door opening and its closing.
    let until_close = ended.raw[at..]
        .iter()
        .position(|line| line.ends_with(" N -"))
        .unwrap();
    assert!(
        !ended.raw[at..at + until_close]
            .iter()
            .any(|line| line.split(' ').nth(1) == Some("S")),
        "no step behind the open door"
    );
    near(&dump["position"]["x"], 100.0);
}

#[test]
fn c21_the_door_changes_while_the_firmware_is_idle_and_line_3_is_queued_behind_it() {
    let first = lines_run("c21-a", false);
    check_c21(&first);
    let _load = Load::new();
    let second = lines_run("c21-b", false);
    assert_eq!(
        tagged(&first.rebased, &["S", "N", "R"]),
        tagged(&second.rebased, &["S", "N", "R"])
    );
}

#[test]
#[ignore = "anjs criterion 21: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c21_the_built_simulator_queues_line_3_in_the_door_state_and_repeats_the_steps() {
    let first = lines_run("c21-real-a", true);
    check_c21(&first);
    let _load = Load::new();
    let second = lines_run("c21-real-b", true);
    assert_eq!(
        through(&first.rebased, "N D", "N -"),
        through(&second.rebased, "N D", "N -"),
        "up to the door closing"
    );
    assert_eq!(
        tagged(&first.rebased, &["S"]).len(),
        tagged(&second.rebased, &["S"]).len()
    );
}

// ---------------------------------------------------------------- criterion 22

/// A scenario that presses `pin` before the sender's second line, on the built-in machine.
fn press_scenario(dir: &Path, pin: &str) -> PathBuf {
    let path = dir.join("press.toml");
    fs::write(
        &path,
        format!(
            "format_version = 1\n\n[[fault]]\nkind = \"input\"\npin = \"{pin}\"\nlevel = \"on\"\nline = 2\n"
        ),
    )
    .unwrap();
    path
}

/// The `Pn:` letters after `pin` is pressed.
fn letter_of(name: &str, pin: &str, real: bool) -> String {
    let dir = scratch_in("ab", name);
    let scenario = press_scenario(&dir, pin);
    let ctl = Ctl::start(&dir, &scenario, real, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("$G"), "ok");
    // The second line is the one the press waited for. What the firmware answers to it depends on the input (behind an open door
    // nothing before the cycle start, in an alarm `ok` or an error), so the answer is not read: the status is.
    sender.send("$G\n");
    let end = Instant::now() + Duration::from_secs(120);
    loop {
        let status = ask_status(&mut sender);
        if !pins(&status).is_empty() {
            return pins(&status);
        }
        assert!(Instant::now() < end, "no Pn: {status}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn check_c22(real: bool, tag: &str) {
    for (pin, letter) in [
        ("door", "D"),
        ("estop", "E"),
        ("hold", "H"),
        ("start", "S"),
        ("reset", "R"),
    ] {
        assert_eq!(
            letter_of(&format!("c22-{tag}{letter}"), pin, real),
            letter,
            "{pin}"
        );
    }
}

#[test]
fn c22_each_input_shows_its_letter_in_pn() {
    check_c22(false, "s");
}

#[test]
#[ignore = "anjs criterion 22: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c22_the_built_simulator_prints_d_e_h_s_and_r_in_pn() {
    check_c22(true, "r");
}

/// The limits router with the settings of `limits-home.toml` (homing on), and a door that opens before the third line.
fn xd_scenario() -> String {
    let home = fs::read_to_string(fixture("limits-home.toml")).unwrap();
    format!(
        "{}\n[[fault]]\nkind = \"input\"\npin = \"door\"\nlevel = \"on\"\nline = 3\n",
        home.replace("../../../config", root().join("config").to_str().unwrap())
    )
}

/// A switch pressed and the door open: the axis letter comes first, as the firmware prints them.
fn axis_and_door(name: &str, real: bool) -> String {
    let dir = scratch_in("ab", name);
    let scenario = dir.join("xd.toml");
    fs::write(&scenario, xd_scenario()).unwrap();
    let ctl = Ctl::start(&dir, &scenario, real, &["--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("$H"), "ok");
    // The switch of X is pressed at X -1.000 (the limits router, no hard limits): the machine moves past it.
    assert_eq!(sender.reply("G0 X-1.5"), "ok");
    let mut session = Session { ctl, sender, dir };
    session.poll("X on the switch", |status| {
        status.starts_with("<Idle|MPos:-1.500,")
    });
    // The third line is the one the door waited for; behind the open door the firmware does not answer it.
    session.sender.send("$G\n");
    let (_, status) = session.poll("the door", |status| pins(status).contains('D'));
    pins(&status)
}

#[test]
fn c22_a_pressed_switch_comes_before_the_door_letter() {
    assert_eq!(axis_and_door("c22-xd", false), "XD");
}

#[test]
#[ignore = "anjs criterion 22: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c22_the_built_simulator_prints_x_before_d() {
    assert_eq!(axis_and_door("c22-real-xd", true), "XD");
}

// ---------------------------------------------------------------- the inputs file

#[test]
fn the_inputs_file_of_the_door_scenario_is_header_4_with_the_gap_and_the_box_of_the_position() {
    let dir = scratch_in("ab", "file");
    let ctl = Ctl::start(&dir, &fixture("door.toml"), false, &["--tcp", "0"]);
    let given = fs::read_to_string(format!("{}.rules", ctl.events.display())).unwrap();
    let want = fs::read_to_string(root().join("tests/fixtures/inputs/inputs-door.txt")).unwrap();
    // X 50 and X 300 at 250 steps per mm are steps 12 500 and 75 000 from the power-on position X 0.
    assert_eq!(given, want);
}

#[test]
fn the_inputs_file_of_a_door_at_a_line_keeps_the_limit_lines_and_has_no_at_line() {
    let dir = scratch_in("ab", "file-xd");
    let scenario = dir.join("xd.toml");
    fs::write(&scenario, xd_scenario()).unwrap();
    let ctl = Ctl::start(&dir, &scenario, false, &["--tcp", "0"]);
    let given = fs::read_to_string(format!("{}.rules", ctl.events.display())).unwrap();
    assert_eq!(
        given,
        "machsim-inputs 4\nlimit x min -37750 no\nlimit y min -25250 no\nlimit z max 12750 no\ngap 16000000\n"
    );
}

// ---------------------------------------------------------------- criterion 23

#[test]
fn c23_a_bad_input_fault_ends_the_run_before_any_simulator_starts_with_one_line() {
    for (name, message) in [
        (
            "bad-fault-input-pin.toml",
            ":5:7: `pin` \"bell\" is not one of door, estop, reset, hold, start, probe",
        ),
        (
            "bad-fault-input-level.toml",
            ":6:9: `level` must be \"on\" or \"off\"",
        ),
        (
            "bad-fault-input-duration-zero.toml",
            ":7:12: `duration` is 0; allowed: above 0 to 600 seconds",
        ),
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
            .args(["run", "--events"])
            .arg(scratch_in("ab", "c23").join("e.txt"))
            .arg("--scenario")
            .arg(fixture(name))
            .arg("--firmware")
            .arg(root().join("tests/stand-in/grblhal_stand_in.py"))
            .current_dir(root())
            .output()
            .unwrap();
        assert!(!out.status.success(), "{name}");
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert_eq!(stderr.lines().count(), 1, "{stderr}");
        assert!(
            stderr.starts_with("machsim-ctl: ") && stderr.trim_end().ends_with(message),
            "{name}: {stderr}"
        );
    }
}

// ---------------------------------------------------------------- criterion 24

/// The CPU time of the children this test process has waited for (`cutime` and `cstime` of `/proc/self/stat`; 10 ms steps).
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

/// The CPU time of one run of the spike program after `$H` on the limits router, with or without a door input that never fires
/// (the position lies outside the program's path).
fn cpu_of_a_run(name: &str, with_door: bool) -> Duration {
    let dir = scratch_in("ab", name);
    let mut text = fs::read_to_string(fixture("limits-home.toml")).unwrap();
    if with_door {
        text.push_str(
            "\n[[fault]]\nkind = \"input\"\npin = \"door\"\nlevel = \"on\"\nposition = { x = [200, 300] }\n",
        );
    }
    let scenario = dir.join("s.toml");
    // The scenario sits in another folder than the fixture: its `config` key is made absolute.
    let text = text.replace("../../../config", root().join("config").to_str().unwrap());
    fs::write(&scenario, text).unwrap();
    let program = dir.join("p.nc");
    let spike = fs::read_to_string(root().join("tests/fixtures/grblhal-3axis.nc")).unwrap();
    fs::write(&program, format!("$H\n{spike}")).unwrap();
    let before = cpu_time();
    let mut ctl = Ctl::start(
        &dir,
        &scenario,
        true,
        &["--gcode", program.to_str().unwrap()],
    );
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
#[ignore = "anjs criterion 24: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c24_a_door_input_that_never_fires_costs_the_built_simulator_at_most_5_percent_of_cpu() {
    // The least of five runs each: the host's noise only adds time (on a busy host the CPU time of one run varies by several
    // percent, with and without the fault alike). Run it alone (`--profile nightly`).
    let without = (0..5)
        .map(|n| cpu_of_a_run(&format!("c24-no-{n}"), false))
        .min()
        .unwrap();
    let with = (0..5)
        .map(|n| cpu_of_a_run(&format!("c24-door-{n}"), true))
        .min()
        .unwrap();
    assert!(
        with.as_millis() * 100 <= without.as_millis() * 105,
        "{with:?} of CPU with the door fault, {without:?} without"
    );
}

#[test]
fn c24_a_door_fault_that_never_fires_changes_nothing_a_sender_sees_on_the_stand_in() {
    let dir = scratch_in("ab", "c24-s");
    let mut text = fs::read_to_string(fixture("door.toml")).unwrap();
    text = text.replace("../../../config", root().join("config").to_str().unwrap());
    text = text.replace("x = [50, 300]", "x = [250, 300]");
    let scenario = dir.join("s.toml");
    fs::write(&scenario, text).unwrap();
    let rebased = dir.join("rebased.txt");
    let ctl = Ctl::start(
        &dir,
        &scenario,
        false,
        &["--tcp", "0", "--rebased", rebased.to_str().unwrap()],
    );
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("G1 X100 F600"), "ok");
    let mut session = Session { ctl, sender, dir };
    session.wait_at(100);
    let ended = session.finish();
    assert_eq!(fault_of(&ended.dump, "door-opens")["fired"], false);
    assert!(!ended.raw.iter().any(|line| line.contains(" N D")));
}
