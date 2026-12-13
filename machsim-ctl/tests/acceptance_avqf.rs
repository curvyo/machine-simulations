//! Black-box acceptance tests of spec avqf (`specs/avqf-g2core-controller/specification.md`) for g2core as a controller.
//! They start `machsim-ctl run --controller g2core`, `scripts/build_g2core.sh` and `g2core-sim` as processes and talk to
//! them only through their command line, stdout, stderr, exit status, event files, recordings and processes.
//! Gate tests (no `#[ignore]`) run against a fake `g2core-sim` (a shell script that copies the recorded fixtures or
//! deliberately misbehaves). The `#[ignore]` tests need the real g2core built by `scripts/build_g2core.sh`; run them
//! alone with `--run-ignored only`. Criterion numbers in the names refer to the specification. Written before the
//! implementation was read.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_lossless,
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::items_after_statements
)]

use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

#[path = "../../tests/support/reap.rs"]
mod reap;

const TICKS_PER_SECOND: i64 = 16_000_000;
const DDA_TICK_TICKS: i64 = 40; // 400 kHz DDA tick against the 16 MHz event clock
const TICKS_PER_MICROSECOND: i64 = 16; // 40 us = 640 ticks (criterion 6)
const STEPS_PER_MM: i64 = 250;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures").join(name)
}

fn s(path: &Path) -> String {
    path.display().to_string()
}

fn argv(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn real_firmware() -> PathBuf {
    root().join("firmware/g2core/sim/build/g2core-sim")
}

fn build_script() -> PathBuf {
    root().join("scripts/build_g2core.sh")
}

fn bash() -> PathBuf {
    let usr = PathBuf::from("/usr/bin/bash");
    if usr.exists() {
        usr
    } else {
        PathBuf::from("/bin/bash")
    }
}

/// An empty directory below the target directory, named for the test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("acc-avqf-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn gunzip(path: &Path) -> String {
    let mut text = String::new();
    flate2::read::GzDecoder::new(fs::File::open(path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// Whether a process with this pid exists and is not a zombie.
fn alive(pid: u32) -> bool {
    match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => {
            let state = stat
                .rsplit(')')
                .next()
                .unwrap_or("")
                .trim_start()
                .chars()
                .next();
            matches!(state, Some(c) if c != 'Z')
        }
        Err(_) => false,
    }
}

/// Waits up to `secs` for all of `pids` to be gone; returns the ones still running.
fn wait_dead(pids: &[u32], secs: u64) -> Vec<u32> {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let left: Vec<u32> = pids.iter().copied().filter(|pid| alive(*pid)).collect();
        if left.is_empty() || Instant::now() >= end {
            return left;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn signal(pid: u32, sig: &str) {
    let status = Command::new("kill")
        .args([sig, &pid.to_string()])
        .status()
        .unwrap();
    assert!(status.success(), "kill {sig} {pid}");
}

/// Writes an executable fake `g2core-sim`: it reads `--out`, `--steps`, `--setup` and the program as the launcher
/// passes them, then runs `body` (shell code using `$OUT`, `$STEPS` and `$PROG`).
fn fake_g2core(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("g2core-sim");
    let script = format!(
        "#!/bin/sh\nOUT=\"\"\nSTEPS=\"\"\nPROG=\"\"\nwhile [ $# -gt 0 ]; do\n  case \"$1\" in\n    --out) OUT=\"$2\"; shift 2;;\n    --steps) STEPS=\"$2\"; shift 2;;\n    --setup) shift 2;;\n    *) PROG=\"$1\"; shift;;\n  esac\ndone\n{body}\n"
    );
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// The recorded fixture recording as a plain file in `dir`.
fn fixture_recording_file(dir: &Path) -> PathBuf {
    let path = dir.join("recording.jsonl");
    fs::write(&path, gunzip(&fixture("g2core-3axis.recording.jsonl.gz"))).unwrap();
    path
}

/// A fake that behaves like a good g2core run of the recorded fixtures, with `steps` as its `--steps` output.
fn fixture_body(dir: &Path, steps: &Path) -> String {
    format!(
        "cp '{}' \"$OUT\"\ncp '{}' \"$STEPS\"",
        s(&fixture_recording_file(dir)),
        s(steps)
    )
}

/// The recorded fixture steps as a plain file in `dir`.
fn fixture_steps_file(dir: &Path) -> PathBuf {
    let path = dir.join("steps.txt");
    fs::write(&path, gunzip(&fixture("g2core-3axis.steps.txt.gz"))).unwrap();
    path
}

/// The outcome of one `machsim-ctl run`, after it exited.
struct Run {
    status: ExitStatus,
    stdout: Vec<String>,
    stderr: Vec<String>,
    events: Option<String>,
}

impl Run {
    fn stderr_text(&self) -> String {
        self.stderr.join("\n")
    }
}

/// Runs `machsim-ctl run` with `args` to its end (60 s at most) and returns what it printed and wrote.
fn run_ctl(args: &[String], events: Option<&Path>) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= end {
            reap::kill_all(&reap::descendants(child.id()));
            reap::kill_tree(&mut child);
            panic!("machsim-ctl run still running after 60 s: {args:?}");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    Run {
        status,
        stdout: non_empty_lines(&out),
        stderr: non_empty_lines(&err),
        events: events.and_then(|path| fs::read_to_string(path).ok()),
    }
}

fn non_empty_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

/// The arguments of a g2core batch run with the given firmware, program and events file.
fn g2core_args(events: &Path, firmware: &Path, gcode: &Path, extra: &[&str]) -> Vec<String> {
    let mut args = argv(&[
        "--controller",
        "g2core",
        "--events",
        &s(events),
        "--firmware",
        &s(firmware),
        "--gcode",
        &s(gcode),
    ]);
    args.extend(argv(extra));
    args
}

fn program() -> PathBuf {
    fixture("fluidnc-3axis.nc")
}

/// One batch run against the fake that copies the fixtures; returns the run and the events path.
fn fixture_run(name: &str, extra: &[&str]) -> (Run, PathBuf) {
    let dir = scratch(name);
    let events = dir.join("out.txt");
    let firmware = fake_g2core(&dir, &fixture_body(&dir, &fixture_steps_file(&dir)));
    let run = run_ctl(
        &g2core_args(&events, &firmware, &program(), extra),
        Some(&events),
    );
    (run, events)
}

// ---------------------------------------------------------------------------------------------------------------------
// Event file helpers (`<tick> <kind> <fields...>`, `G <n> <text>`, `I <n>`)
// ---------------------------------------------------------------------------------------------------------------------

struct Event<'a> {
    tick: i64,
    kind: &'a str,
    fields: Vec<&'a str>,
}

fn events_of(text: &str) -> Vec<Event<'_>> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut words = line.split_whitespace();
            let tick = words.next().unwrap().parse().unwrap();
            let kind = words.next().unwrap_or("");
            Event {
                tick,
                kind,
                fields: words.collect(),
            }
        })
        .collect()
}

/// Signed step totals and extremes per axis (bit 0 X, bit 1 Y, bit 2 Z; a set direction bit is minus).
#[derive(Debug, Default, PartialEq)]
struct Tally {
    unsigned: [i64; 3],
    signed: [i64; 3],
    min: [i64; 3],
    max: [i64; 3],
}

fn tally(text: &str) -> Tally {
    let mut t = Tally::default();
    for event in events_of(text) {
        if event.kind != "S" {
            continue;
        }
        let step: u32 = event.fields[0].parse().unwrap();
        let dir: u32 = event.fields[1].parse().unwrap();
        for axis in 0..3 {
            if step & (1 << axis) != 0 {
                t.unsigned[axis] += 1;
                t.signed[axis] += if dir & (1 << axis) != 0 { -1 } else { 1 };
                t.min[axis] = t.min[axis].min(t.signed[axis]);
                t.max[axis] = t.max[axis].max(t.signed[axis]);
            }
        }
    }
    t
}

/// The final position of a recording (`end` record, `pos` in steps for motors 0 to 2).
fn recording_end_pos(recording_text: &str) -> [i64; 3] {
    let end = recording_text
        .lines()
        .find(|line| line.contains("\"t\":\"end\""))
        .expect("no end record");
    let start = end.find("\"pos\":[").unwrap() + "\"pos\":[".len();
    let inner = &end[start..];
    let inner = &inner[..inner.find(']').unwrap()];
    let values: Vec<i64> = inner
        .split(',')
        .map(|v| v.trim().parse().unwrap())
        .collect();
    [values[0], values[1], values[2]]
}

fn ticks_are_monotone_from_zero(text: &str) -> bool {
    let ticks: Vec<i64> = events_of(text).iter().map(|e| e.tick).collect();
    ticks.first() == Some(&0) && ticks.windows(2).all(|pair| pair[0] <= pair[1])
}

/// The smallest and count of the step intervals below `limit` ticks per axis, over all steps of the file.
fn close_pulses(text: &str, limit: i64) -> ([i64; 3], usize) {
    let mut last: [Option<i64>; 3] = [None; 3];
    let mut smallest = [i64::MAX; 3];
    let mut close = 0;
    for event in events_of(text) {
        if event.kind != "S" {
            continue;
        }
        let step: u32 = event.fields[0].parse().unwrap();
        for axis in 0..3 {
            if step & (1 << axis) != 0 {
                if let Some(previous) = last[axis] {
                    let gap = event.tick - previous;
                    smallest[axis] = smallest[axis].min(gap);
                    if gap < limit {
                        close += 1;
                    }
                }
                last[axis] = Some(event.tick);
            }
        }
    }
    (smallest, close)
}

/// The steps file with the lines of each tick group in reverse order (the same pulses, shuffled within a tick).
fn reversed_within_ticks(text: &str) -> String {
    let mut groups: Vec<Vec<&str>> = Vec::new();
    for line in text.lines() {
        let tick = line.split_whitespace().next();
        let same = groups
            .last()
            .and_then(|group| group.first())
            .and_then(|first| first.split_whitespace().next())
            .is_some_and(|first_tick| Some(first_tick) == tick);
        if same {
            groups.last_mut().unwrap().push(line);
        } else {
            groups.push(vec![line]);
        }
    }
    let mut out = String::new();
    for group in groups {
        for line in group.iter().rev() {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------------
// Criteria 1 and 2: the build script and the patch files
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn c01_missing_tool_exits_non_zero_with_one_line_naming_it() {
    let empty = scratch("c01-missing-tool");
    let out = Command::new(bash())
        .arg(build_script())
        .env_clear()
        .env("PATH", s(&empty))
        .output()
        .unwrap();
    assert!(!out.status.success(), "the build ran without its tools");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let lines = non_empty_lines(&stderr);
    assert_eq!(lines.len(), 1, "stderr is not one line: {lines:?}");
}

#[test]
fn c01_build_script_runs_no_sudo() {
    let text = fs::read_to_string(build_script()).unwrap();
    let uses_sudo = text.lines().any(|line| {
        let t = line.trim_start();
        t.starts_with("sudo ")
            || t.contains("&& sudo ")
            || t.contains("; sudo ")
            || t.contains("| sudo ")
    });
    assert!(!uses_sudo, "scripts/build_g2core.sh calls sudo");
}

#[test]
fn c02_firmware_patches_have_no_g2core_file() {
    let names: Vec<String> = fs::read_dir(root().join("firmware-patches"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let g2core: Vec<&String> = names
        .iter()
        .filter(|name| name.contains("g2core"))
        .collect();
    assert!(g2core.is_empty(), "patch files for g2core: {g2core:?}");
}

#[test]
#[ignore = "real g2core build (criterion 1): needs scripts/build_g2core.sh and the network on a clean firmware/"]
fn c01_second_build_run_changes_nothing_and_takes_under_ten_seconds() {
    let before = fs::metadata(real_firmware()).unwrap().modified().unwrap();
    let started = Instant::now();
    let out = Command::new(bash()).arg(build_script()).output().unwrap();
    let took = started.elapsed();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "exit {:?}: {text}", out.status.code());
    assert!(
        text.contains("firmware/g2core/sim/build/g2core-sim"),
        "{text}"
    );
    assert!(took < Duration::from_secs(10), "second run took {took:?}");
    let after = fs::metadata(real_firmware()).unwrap().modified().unwrap();
    assert_eq!(before, after, "the second run rebuilt g2core-sim");
}

#[test]
#[ignore = "real g2core build (criterion 2): needs firmware/g2core and its static link"]
fn c02_program_is_static_and_the_checkout_is_unchanged() {
    let ldd = Command::new("ldd").arg(real_firmware()).output().unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&ldd.stdout),
        String::from_utf8_lossy(&ldd.stderr)
    );
    assert!(text.contains("not a dynamic executable"), "{text}");
    let status = Command::new("git")
        .current_dir(root().join("firmware/g2core"))
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&status.stdout).trim().is_empty(),
        "firmware/g2core has changes after the build"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Criteria 3, 4, 7, 8, 9, 10, 11, 13, 15, 18: the batch run (fake g2core copying the recorded fixtures)
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn c03_batch_run_prints_batch_line_first_and_ends_within_one_step_of_the_program() {
    let (run, events) = fixture_run("c03-batch", &[]);
    assert!(
        run.status.success(),
        "exit {:?}: {}",
        run.status.code(),
        run.stderr_text()
    );
    assert_eq!(
        run.stdout.first().map(String::as_str),
        Some(format!("batch g2core {}", s(&events)).as_str()),
        "stdout: {:?}",
        run.stdout
    );
    assert!(
        run.stdout.iter().all(|line| !line.starts_with("tcp")),
        "a tcp line on a batch run: {:?}",
        run.stdout
    );
    let text = run.events.expect("no events file written");
    let t = tally(&text);
    for (axis, target) in [0_i64, 0, 1250].iter().enumerate() {
        assert!(
            (t.signed[axis] - target).abs() <= 1,
            "axis {axis}: final {} steps, expected {target} within one step",
            t.signed[axis]
        );
    }
    assert!(
        ticks_are_monotone_from_zero(&text),
        "ticks do not start at 0 or go backwards"
    );
}

#[test]
fn c03_events_match_the_recorded_fixture_byte_for_byte() {
    let (run, _) = fixture_run("c03-fixture-bytes", &[]);
    assert!(run.status.success(), "{}", run.stderr_text());
    let expected = gunzip(&fixture("g2core-3axis.events.txt.gz"));
    assert_eq!(
        run.events.unwrap(),
        expected,
        "events differ from the recorded fixture"
    );
}

#[test]
fn c04_event_sums_equal_the_recording_end_position_exactly() {
    let (run, _) = fixture_run("c04-end-pos", &[]);
    assert!(run.status.success(), "{}", run.stderr_text());
    let text = run.events.clone().unwrap();
    let t = tally(&text);
    let end = recording_end_pos(&gunzip(&fixture("g2core-3axis.recording.jsonl.gz")));
    assert_eq!(end, [1, 1, 1251], "the fixture recording changed");
    assert_eq!(
        t.signed,
        [end[0], end[1], end[2]],
        "per-axis sums differ from the recording's end.pos"
    );
    assert!(
        events_of(&text)
            .iter()
            .filter(|e| e.kind == "S")
            .all(|e| e.fields[0].parse::<u32>().unwrap() < 8),
        "a step of motors 4 to 6 is in the event file"
    );
}

#[test]
fn c04_shuffling_pulses_within_a_tick_changes_nothing_and_ticks_never_go_backwards() {
    let dir = scratch("c04-shuffle");
    let steps = fixture_steps_file(&dir);
    let original = fs::read_to_string(&steps).unwrap();
    let shuffled_path = dir.join("shuffled.txt");
    fs::write(&shuffled_path, reversed_within_ticks(&original)).unwrap();
    assert_ne!(
        original,
        reversed_within_ticks(&original),
        "the shuffle changed nothing"
    );

    let firmware = fake_g2core(&dir, &fixture_body(&dir, &shuffled_path));
    let events = dir.join("out.txt");
    let run = run_ctl(
        &g2core_args(&events, &firmware, &program(), &[]),
        Some(&events),
    );
    assert!(run.status.success(), "{}", run.stderr_text());
    let text = run.events.unwrap();
    assert!(ticks_are_monotone_from_zero(&text));
    assert_eq!(
        text,
        gunzip(&fixture("g2core-3axis.events.txt.gz")),
        "group order changed the events"
    );
}

#[test]
fn c07_same_program_agrees_with_grblhal_within_one_step_and_extremes_within_0_02_mm() {
    let (run, _) = fixture_run("c07-grblhal", &[]);
    assert!(run.status.success(), "{}", run.stderr_text());
    let g = tally(&run.events.unwrap());
    let h = tally(&gunzip(&fixture("grblhal-3axis-nog81.events.txt.gz")));
    let tolerance_steps = (0.02 * STEPS_PER_MM as f64).round() as i64;
    for axis in 0..3 {
        assert!(
            (g.signed[axis] - h.signed[axis]).abs() <= 1,
            "axis {axis}: final g2core {} grblHAL {}",
            g.signed[axis],
            h.signed[axis]
        );
        assert!(
            (g.min[axis] - h.min[axis]).abs() <= tolerance_steps,
            "axis {axis}: minimum g2core {} grblHAL {}",
            g.min[axis],
            h.min[axis]
        );
        assert!(
            (g.max[axis] - h.max[axis]).abs() <= tolerance_steps,
            "axis {axis}: maximum g2core {} grblHAL {}",
            g.max[axis],
            h.max[axis]
        );
    }
}

#[test]
fn c08_spindle_lines_carry_the_programmed_speed_and_end_off() {
    let (run, _) = fixture_run("c08-spindle", &[]);
    assert!(run.status.success(), "{}", run.stderr_text());
    let text = run.events.unwrap();
    let m: Vec<Vec<&str>> = events_of(&text)
        .into_iter()
        .filter(|e| e.kind == "M")
        .map(|e| e.fields)
        .collect();
    assert!(!m.is_empty(), "no spindle lines");
    let rpm = |f: &Vec<&str>| -> f64 { f[2].parse().unwrap() };
    let on = |f: &Vec<&str>| f[0] == "1";
    for target in [12000.0_f64, 8000.0] {
        assert!(
            m.iter()
                .any(|f| on(f) && (rpm(f) - target).abs() <= target * 0.01),
            "no spindle-on line within 1 % of S{target}"
        );
    }
    let last = m.last().unwrap();
    assert!(!on(last), "the spindle is not off at the end: {last:?}");
}

#[test]
fn c08_flood_coolant_is_on_then_off() {
    let (run, _) = fixture_run("c08-coolant", &[]);
    assert!(run.status.success(), "{}", run.stderr_text());
    let text = run.events.unwrap();
    let c: Vec<&str> = events_of(&text)
        .into_iter()
        .filter(|e| e.kind == "C")
        .map(|e| e.fields[0])
        .collect();
    let first_on = c.iter().position(|v| *v == "1").expect("no coolant on");
    assert!(c[first_on..].contains(&"0"), "coolant never off: {c:?}");
}

#[test]
fn c09_spindle_ramp_is_kept_in_order_up_to_the_target() {
    let (run, _) = fixture_run("c09-ramp", &[]);
    assert!(run.status.success(), "{}", run.stderr_text());
    let text = run.events.unwrap();
    let on_rpm: Vec<f64> = events_of(&text)
        .into_iter()
        .filter(|e| e.kind == "M" && e.fields[0] == "1")
        .map(|e| e.fields[2].parse().unwrap())
        .collect();
    let first_target = on_rpm
        .iter()
        .position(|rpm| (rpm - 12000.0).abs() <= 120.0)
        .expect("the ramp never reaches S12000");
    let ramp = &on_rpm[..=first_target];
    assert!(ramp.len() > 2, "the start is not a ramp: {ramp:?}");
    assert!(
        ramp.windows(2).all(|pair| pair[0] <= pair[1]),
        "ramp goes down: {ramp:?}"
    );
}

#[test]
fn c10_tool_changes_are_t_lines_in_program_order() {
    let (run, _) = fixture_run("c10-tools", &[]);
    assert!(run.status.success(), "{}", run.stderr_text());
    let text = run.events.unwrap();
    let t: Vec<(i64, String)> = events_of(&text)
        .into_iter()
        .filter(|e| e.kind == "T")
        .map(|e| (e.tick, e.fields[0].to_owned()))
        .collect();
    let numbers: Vec<&str> = t.iter().map(|(_, n)| n.as_str()).collect();
    assert_eq!(numbers, ["1", "2"], "T lines: {t:?}");
    assert!(t[0].0 < t[1].0, "tool lines out of order: {t:?}");
}

#[test]
fn c11_event_file_starts_with_the_program_block() {
    let (run, _) = fixture_run("c11-program-lines", &[]);
    assert!(run.status.success(), "{}", run.stderr_text());
    let text = run.events.unwrap();
    let program_text = fs::read_to_string(program()).unwrap();
    let program_lines: Vec<&str> = program_text.lines().collect();
    let mut seen = 0;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("0 G ") else {
            continue;
        };
        let (number, body) = rest.split_once(' ').unwrap_or((rest, ""));
        let number: usize = number.parse().unwrap();
        let expected = program_lines[number - 1];
        let normalise = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(
            normalise(body),
            normalise(expected),
            "program line {number}"
        );
        seen += 1;
    }
    assert!(seen >= 30, "only {seen} G lines");
    let has_line_events = events_of(&text).iter().any(|e| e.kind == "L");
    if !has_line_events {
        let guide = fs::read_to_string(root().join("docs/guides/g2core.md")).unwrap();
        assert!(
            guide.contains("no `L` lines"),
            "no L lines and the guide does not say so (\"no `L` lines\")"
        );
    }
}

#[test]
fn c13_two_runs_are_byte_identical() {
    let (first, _) = fixture_run("c13-first", &["--speed", "0"]);
    let (second, _) = fixture_run("c13-second", &["--speed", "0"]);
    assert!(first.status.success() && second.status.success());
    assert_eq!(first.events, second.events, "two runs differ");
}

#[test]
fn c14_a_two_second_gap_is_kept_without_rebasing() {
    let dir = scratch("c14-gap");
    let steps = dir.join("steps.txt");
    // Two pulses on X, 2 s apart on the 400 kHz DDA clock (800 000 ticks).
    fs::write(&steps, "0 0 0\n800000 0 0\n").unwrap();
    let firmware = fake_g2core(&dir, &fixture_body(&dir, &steps));
    let events = dir.join("out.txt");
    let run = run_ctl(
        &g2core_args(&events, &firmware, &program(), &["--idle-gap", "0"]),
        Some(&events),
    );
    assert!(run.status.success(), "{}", run.stderr_text());
    let text = run.events.unwrap();
    let ticks: Vec<i64> = events_of(&text)
        .iter()
        .filter(|e| e.kind == "S")
        .map(|e| e.tick)
        .collect();
    assert_eq!(ticks.len(), 2, "steps: {ticks:?}");
    assert_eq!(
        ticks[1] - ticks[0],
        2 * TICKS_PER_SECOND,
        "gap {} ticks",
        ticks[1] - ticks[0]
    );
    assert_eq!(DDA_TICK_TICKS * 800_000, 2 * TICKS_PER_SECOND);
}

#[test]
fn c15_unknown_controller_lists_the_four_controllers() {
    let dir = scratch("c15-unknown");
    let events = dir.join("out.txt");
    let run = run_ctl(
        &argv(&[
            "--controller",
            "foo",
            "--events",
            &s(&events),
            "--gcode",
            &s(&program()),
        ]),
        None,
    );
    assert!(!run.status.success());
    let text = run.stderr_text();
    for name in ["grblhal", "linuxcnc", "fluidnc", "g2core"] {
        assert!(text.contains(name), "stderr does not list {name}: {text}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Criteria 16 and the edge cases of the launcher
// ---------------------------------------------------------------------------------------------------------------------

fn assert_one_line_refusal(run: &Run, what: &str) {
    assert!(!run.status.success(), "{what}: accepted");
    assert_eq!(
        run.stderr.len(),
        1,
        "{what}: stderr is not one line: {:?}",
        run.stderr
    );
    assert!(!run.stderr_text().contains("panicked"), "{what}: panic");
}

#[test]
fn c16_tcp_with_g2core_is_refused_in_one_line() {
    let dir = scratch("c16-tcp");
    let events = dir.join("out.txt");
    let firmware = fake_g2core(&dir, &fixture_body(&dir, &fixture_steps_file(&dir)));
    let run = run_ctl(
        &g2core_args(&events, &firmware, &program(), &["--tcp", "0"]),
        None,
    );
    assert_one_line_refusal(&run, "--tcp");
}

#[test]
fn c16_pty_with_g2core_is_refused_in_one_line() {
    let dir = scratch("c16-pty");
    let events = dir.join("out.txt");
    let firmware = fake_g2core(&dir, &fixture_body(&dir, &fixture_steps_file(&dir)));
    let run = run_ctl(
        &g2core_args(&events, &firmware, &program(), &["--pty"]),
        None,
    );
    assert_one_line_refusal(&run, "--pty");
}

#[test]
fn c16_speed_one_with_g2core_is_refused_in_one_line() {
    let dir = scratch("c16-speed");
    let events = dir.join("out.txt");
    let firmware = fake_g2core(&dir, &fixture_body(&dir, &fixture_steps_file(&dir)));
    let run = run_ctl(
        &g2core_args(&events, &firmware, &program(), &["--speed", "1"]),
        None,
    );
    assert_one_line_refusal(&run, "--speed 1");
}

#[test]
fn c16_without_gcode_is_refused_in_one_line() {
    let dir = scratch("c16-no-gcode");
    let events = dir.join("out.txt");
    let firmware = fake_g2core(&dir, &fixture_body(&dir, &fixture_steps_file(&dir)));
    let run = run_ctl(
        &argv(&[
            "--controller",
            "g2core",
            "--events",
            &s(&events),
            "--firmware",
            &s(&firmware),
        ]),
        None,
    );
    assert_one_line_refusal(&run, "no --gcode");
}

#[test]
fn c16_missing_firmware_exits_non_zero_in_one_line_and_writes_no_partial_events() {
    let dir = scratch("c16-missing");
    let events = dir.join("out.txt");
    let missing = dir.join("no-such-dir/g2core-sim");
    let run = run_ctl(
        &g2core_args(&events, &missing, &program(), &[]),
        Some(&events),
    );
    assert_one_line_refusal(&run, "missing g2core-sim");
    if let Some(text) = &run.events {
        assert!(text.ends_with('\n') || text.is_empty(), "partial last line");
    }
}

#[test]
fn c16_firmware_that_exits_early_gives_one_line_cause_and_no_panic() {
    let dir = scratch("c16-early");
    let events = dir.join("out.txt");
    let firmware = fake_g2core(&dir, "echo 'boom' >&2\nexit 3");
    let run = run_ctl(
        &g2core_args(&events, &firmware, &program(), &[]),
        Some(&events),
    );
    assert!(!run.status.success(), "an early exit was accepted");
    assert_eq!(
        run.stderr.len(),
        1,
        "stderr is not one line: {:?}",
        run.stderr
    );
    assert!(!run.stderr_text().contains("panicked"));
    if let Some(text) = &run.events {
        assert!(text.ends_with('\n') || text.is_empty(), "partial last line");
    }
}

#[test]
fn c16_firmware_that_exits_mid_job_gives_one_line_cause_and_no_partial_last_line() {
    let dir = scratch("c16-mid");
    let events = dir.join("out.txt");
    let all = gunzip(&fixture("g2core-3axis.steps.txt.gz"));
    let half: String =
        all.lines()
            .take(all.lines().count() / 2)
            .fold(String::new(), |mut acc, l| {
                acc.push_str(l);
                acc.push('\n');
                acc
            });
    let half_path = dir.join("half.txt");
    fs::write(&half_path, half).unwrap();
    let body = format!("{}\nexit 1", fixture_body(&dir, &half_path));
    let firmware = fake_g2core(&dir, &body);
    let run = run_ctl(
        &g2core_args(&events, &firmware, &program(), &[]),
        Some(&events),
    );
    assert!(!run.status.success(), "a mid-job exit was accepted");
    assert_eq!(
        run.stderr.len(),
        1,
        "stderr is not one line: {:?}",
        run.stderr
    );
    assert!(!run.stderr_text().contains("panicked"));
    if let Some(text) = &run.events {
        assert!(text.ends_with('\n') || text.is_empty(), "partial last line");
    }
}

#[test]
fn c16_empty_steps_output_gives_no_steps_or_one_line_no_panic() {
    let dir = scratch("c16-empty");
    let empty = dir.join("empty.txt");
    fs::write(&empty, "").unwrap();
    let firmware = fake_g2core(&dir, &fixture_body(&dir, &empty));
    let events = dir.join("out.txt");
    let run = run_ctl(
        &g2core_args(&events, &firmware, &program(), &[]),
        Some(&events),
    );
    assert!(
        !run.stderr_text().contains("panicked"),
        "{}",
        run.stderr_text()
    );
    if run.status.success() {
        let text = run.events.unwrap_or_default();
        assert!(
            events_of(&text).iter().all(|e| e.kind != "S"),
            "steps from an empty file"
        );
    } else {
        assert_eq!(
            run.stderr.len(),
            1,
            "stderr is not one line: {:?}",
            run.stderr
        );
    }
}

#[test]
fn c16_malformed_steps_output_gives_one_line_or_a_clean_run_no_panic() {
    let dir = scratch("c16-malformed");
    let bad = dir.join("bad.txt");
    fs::write(&bad, "garbage here\n1 x y\n").unwrap();
    let firmware = fake_g2core(&dir, &fixture_body(&dir, &bad));
    let events = dir.join("out.txt");
    let run = run_ctl(
        &g2core_args(&events, &firmware, &program(), &[]),
        Some(&events),
    );
    assert_ne!(run.status.code(), Some(101), "machsim-ctl panicked");
    assert!(
        !run.stderr_text().contains("panicked"),
        "{}",
        run.stderr_text()
    );
    if !run.status.success() {
        assert_eq!(
            run.stderr.len(),
            1,
            "stderr is not one line: {:?}",
            run.stderr
        );
    }
}

/// Starts a run whose fake firmware writes its pids (the shell and its sleep) to a file and sleeps; sends `sig` to
/// machsim-ctl once they exist; returns the pids still alive after the run ended.
fn stop_run_with(name: &str, sig: &str) -> Vec<u32> {
    let dir = scratch(name);
    let pids = dir.join("pids.txt");
    let body = format!(
        "echo $$ > '{p}'\nsleep 600 &\necho $! >> '{p}'\nwait",
        p = s(&pids)
    );
    let firmware = fake_g2core(&dir, &body);
    let events = dir.join("out.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .args(g2core_args(&events, &firmware, &program(), &[]))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let found: Vec<u32> = loop {
        let text = fs::read_to_string(&pids).unwrap_or_default();
        let values: Vec<u32> = text.lines().filter_map(|l| l.trim().parse().ok()).collect();
        if values.len() == 2 {
            break values;
        }
        assert!(Instant::now() < end, "the fake firmware never started");
        std::thread::sleep(Duration::from_millis(50));
    };
    signal(child.id(), sig);
    let stop = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= stop {
            reap::kill_all(&reap::descendants(child.id()));
            reap::kill_tree(&mut child);
            panic!("machsim-ctl still running 10 s after {sig}");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let _ = status;
    let left = wait_dead(&found, 5);
    for pid in &left {
        signal(*pid, "-KILL");
    }
    left
}

#[test]
fn c16_sigint_leaves_no_process_of_the_run() {
    let left = stop_run_with("c16-sigint", "-INT");
    assert!(left.is_empty(), "processes left after SIGINT: {left:?}");
}

#[test]
fn c16_sigterm_leaves_no_process_of_the_run() {
    let left = stop_run_with("c16-sigterm", "-TERM");
    assert!(left.is_empty(), "processes left after SIGTERM: {left:?}");
}

// ---------------------------------------------------------------------------------------------------------------------
// Criteria 19 and 20 and the README rows: the documents
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn c19_guide_says_batch_only_and_what_does_not_work() {
    let guide = fs::read_to_string(root().join("docs/guides/g2core.md")).unwrap();
    for needle in ["batch", "G81", "build_g2core.sh", "multilib", "M6"] {
        assert!(
            guide.contains(needle),
            "docs/guides/g2core.md does not mention {needle}"
        );
    }
}

#[test]
fn c20_adr_aafb_g2core_row_says_built() {
    let adr = fs::read_dir(root().join("docs/adr"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("aafb"))
        })
        .expect("no ADR aafb file");
    let text = fs::read_to_string(adr).unwrap();
    assert!(
        text.contains("built (spec avqf"),
        "ADR aafb does not say built (spec avqf)"
    );
}

#[test]
fn c18_fixture_readme_has_the_g2core_rows() {
    let readme = fs::read_to_string(fixture("README.md")).unwrap();
    for name in [
        "g2core-3axis.steps.txt.gz",
        "g2core-3axis.recording.jsonl.gz",
        "g2core-3axis.events.txt.gz",
    ] {
        assert!(
            readme.contains(name),
            "tests/fixtures/README.md has no row for {name}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Real g2core (nightly, `--run-ignored only`): criteria 3, 6, 12, 13
// ---------------------------------------------------------------------------------------------------------------------

#[test]
#[ignore = "real g2core (criterion 3): needs firmware/g2core/sim/build/g2core-sim from scripts/build_g2core.sh"]
fn c03_real_g2core_ends_within_one_step_of_the_program() {
    let dir = scratch("c03-real");
    let events = dir.join("out.txt");
    let run = run_ctl(
        &g2core_args(&events, &real_firmware(), &program(), &[]),
        Some(&events),
    );
    assert!(run.status.success(), "{}", run.stderr_text());
    let text = run.events.unwrap();
    let t = tally(&text);
    for (axis, target) in [0_i64, 0, 1250].iter().enumerate() {
        assert!(
            (t.signed[axis] - target).abs() <= 1,
            "axis {axis}: {}",
            t.signed[axis]
        );
    }
    assert!(ticks_are_monotone_from_zero(&text));
}

#[test]
#[ignore = "real g2core (criterion 6): needs firmware/g2core/sim/build/g2core-sim"]
fn c06_real_g2core_close_pulses_are_at_most_one_per_program_line() {
    let dir = scratch("c06-real");
    let events = dir.join("out.txt");
    let run = run_ctl(
        &g2core_args(&events, &real_firmware(), &program(), &[]),
        Some(&events),
    );
    assert!(run.status.success(), "{}", run.stderr_text());
    let text = run.events.unwrap();
    let (smallest, close) = close_pulses(&text, 40 * TICKS_PER_MICROSECOND);
    assert!(
        smallest.iter().all(|gap| *gap >= DDA_TICK_TICKS),
        "a gap below one DDA tick: {smallest:?}"
    );
    assert!(
        close <= 32,
        "{close} steps closer than 40 us; the program has 32 lines"
    );
}

#[test]
#[ignore = "real g2core (criterion 12): needs firmware/g2core/sim/build/g2core-sim"]
fn c12_real_g2core_rejects_g81_on_stderr_and_still_exits_zero() {
    let dir = scratch("c12-g81");
    let gcode = dir.join("g81.nc");
    fs::write(&gcode, "G21 G90\nG0 X1\nG81 X2 Y2 Z-1 R1 F100\nG0 X0\n").unwrap();
    let events = dir.join("out.txt");
    let run = run_ctl(
        &g2core_args(&events, &real_firmware(), &gcode, &[]),
        Some(&events),
    );
    assert!(
        run.status.success(),
        "a rejected line made the exit non-zero: {}",
        run.stderr_text()
    );
    let hit: Vec<&String> = run
        .stderr
        .iter()
        .filter(|line| line.contains("G81") || line.contains(" 3") || line.contains("line 3"))
        .collect();
    assert!(
        !hit.is_empty(),
        "no stderr line for the rejected G81: {:?}",
        run.stderr
    );
}

#[test]
#[ignore = "real g2core (criterion 13): needs firmware/g2core/sim/build/g2core-sim"]
fn c13_real_g2core_two_runs_are_byte_identical() {
    let (first, _) = {
        let dir = scratch("c13-real-first");
        let events = dir.join("out.txt");
        let run = run_ctl(
            &g2core_args(&events, &real_firmware(), &program(), &["--speed", "0"]),
            Some(&events),
        );
        (run, events)
    };
    let (second, _) = {
        let dir = scratch("c13-real-second");
        let events = dir.join("out.txt");
        let run = run_ctl(
            &g2core_args(&events, &real_firmware(), &program(), &["--speed", "0"]),
            Some(&events),
        );
        (run, events)
    };
    assert!(first.status.success() && second.status.success());
    assert_eq!(first.events, second.events, "two real runs differ");
}
