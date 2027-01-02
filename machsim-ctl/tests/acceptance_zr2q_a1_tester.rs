//! Black-box acceptance tests of zr2q part A-i (`specs/zr2q-grblhal-tool-change-sequences/specification.md`, criteria 1 to
//! 11, with `adrs.md`), written from the specification before the implementation was read. Real-firmware tests are
//! `#[ignore]` and need `scripts/build_grblhal.sh`; the others run on the stand-in or without a firmware.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::too_many_lines,
    clippy::needless_pass_by_value,
    clippy::similar_names
)]

mod kbc_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use kbc_support::reap;
use kbc_support::*;
use serde_json::Value;

/// Tolerance of a position in mm: one step is 0.004 mm (250 steps per mm on every axis of limits-setter-router).
const MM: f64 = 0.02;
const PER_MM: f64 = 250.0;
const STEP_MM: f64 = 0.004;

/// The homing settings of tests/fixtures/scenarios/limits-home.toml (the fixture tool-change-mode3 has them too).
const HOMING: &[&str] = &[
    "$22=9", "$23=3", "$24=100", "$25=1000", "$26=25", "$27=1", "$130=300", "$131=200", "$132=100",
];

const DEMO_GCODE: &str = "tests/fixtures/tool-change-mode3.nc";

// ---------------------------------------------------------------- scenarios, configs, processes

fn argv_owned(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// A scenario file in `dir` with the homing settings and `$341=<mode>` on the `settings` line.
fn mode_scenario(dir: &Path, config: &Path, machine: &str, tools: &str, mode: u32) -> PathBuf {
    mode_scenario_with(dir, config, machine, tools, mode, &[])
}

/// [`mode_scenario`] with more settings after `$341`.
fn mode_scenario_with(
    dir: &Path,
    config: &Path,
    machine: &str,
    tools: &str,
    mode: u32,
    more: &[&str],
) -> PathBuf {
    let mut settings: Vec<String> = HOMING.iter().map(|s| (*s).to_owned()).collect();
    settings.push(format!("$341={mode}"));
    settings.extend(more.iter().map(|s| (*s).to_owned()));
    let list = settings
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let text = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"{machine}\"\ntools = \"{tools}\"\nsettings = [{list}]\n",
        config.display()
    );
    scenario_as(dir, "scenario.toml", &text)
}

/// The 1-based line and column of the first `key` in `text`.
fn position_of(text: &str, key: &str) -> (u32, u32) {
    for (i, line) in text.lines().enumerate() {
        if let Some(col) = line.find(key) {
            return (i as u32 + 1, col as u32 + 1);
        }
    }
    panic!("{key} not in the text");
}

/// The stderr names `file` with `line` and `col` (`file:line:col`, or `line N` and `column N`).
fn names_position(stderr: &str, file: &str, line: u32, col: u32) -> bool {
    stderr.contains(file)
        && (stderr.contains(&format!("{file}:{line}:{col}"))
            || (stderr.contains(&format!("line {line}"))
                && stderr.contains(&format!("column {col}")))
            || stderr.contains(&format!("{line}:{col}")))
}

/// The `$341` setting's position: its `$` column, or the column of the quote that opens its TOML string (both name the
/// setting; the firmware's own error for a setting names the string).
fn names_setting(stderr: &str, file: &str, line: u32, dollar_col: u32) -> bool {
    names_position(stderr, file, line, dollar_col)
        || names_position(stderr, file, line, dollar_col - 1)
}

/// A copy of the shipped config folder below `dir` (scenario and machine files may then be edited).
fn copy_config(dir: &Path) -> PathBuf {
    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }
    let to = dir.join("config");
    copy_tree(&root().join("config"), &to);
    to
}

/// Result of a process that ended on its own: its status and its stderr.
struct Exit {
    status: ExitStatus,
    stderr: String,
}

/// Starts `machsim-ctl` with `args`, waits for its exit (killed and failed after `WITHIN`).
fn spawn_capture(dir: &Path, args: Vec<String>) -> Exit {
    let stderr_path = dir.join("stderr.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(&args)
        .current_dir(root())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(fs::File::create(&stderr_path).unwrap()))
        .spawn()
        .unwrap();
    let end = Instant::now() + WITHIN;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            let stderr = fs::read_to_string(&stderr_path).unwrap_or_default();
            return Exit { status, stderr };
        }
        if Instant::now() > end {
            reap::kill_tree(&mut child);
            panic!("machsim-ctl did not exit within {WITHIN:?}: {args:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A run of a G-code program (`machsim-ctl run --gcode`) that ended on its own.
struct Run {
    exit: Exit,
    events: PathBuf,
    dump: PathBuf,
}

fn gcode_run(name: &str, scenario: &Path, gcode: &Path, real: bool) -> Run {
    let dir = scratch_in("tester-zr2q-a1", name);
    let events = dir.join("events.txt");
    let dump = dir.join("dump.json");
    let mut args = argv_owned(&[
        "run",
        "--events",
        &text(&events),
        "--scenario",
        &text(scenario),
        "--gcode",
        &text(gcode),
        "--dump",
        &text(&dump),
        "--exit-when-idle",
    ]);
    if !real {
        args.extend(argv_owned(&["--firmware", &text(&stand_in())]));
    }
    let exit = spawn_capture(&dir, args);
    Run { exit, events, dump }
}

/// Busy loops that share the host while `body` runs; they are killed and reaped on every exit path.
struct Loops(Vec<Child>);

impl Drop for Loops {
    fn drop(&mut self) {
        for child in &mut self.0 {
            drop(child.kill());
            drop(child.wait());
        }
    }
}

fn under_load(threads: usize, body: impl FnOnce()) {
    let loops = Loops(
        (0..threads)
            .map(|_| {
                Command::new("sh")
                    .args(["-c", "while :; do :; done"])
                    .spawn()
                    .unwrap()
            })
            .collect(),
    );
    body();
    drop(loops);
}

// ---------------------------------------------------------------- reading events, status and `$#`

fn fields(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

/// The event lines with the tag `tag` as (tick, the fields after the tag).
fn rows<'a>(events: &'a [String], tag: &str) -> Vec<(u64, Vec<&'a str>)> {
    events
        .iter()
        .filter_map(|line| {
            let f = fields(line);
            (f.len() >= 2 && f[1] == tag).then(|| (f[0].parse().unwrap(), f[2..].to_vec()))
        })
        .collect()
}

/// The steps of X, Y and Z (bit 0, 1, 2 of the `S` line; a set direction bit is negative) after every `S` line.
fn track(events: &[String]) -> Vec<(u64, [i64; 3])> {
    let mut at = [0i64; 3];
    rows(events, "S")
        .into_iter()
        .map(|(tick, f)| {
            let bits: u32 = f[0].parse().unwrap();
            let dir: u32 = f[1].parse().unwrap();
            for (axis, value) in at.iter_mut().enumerate() {
                if bits >> axis & 1 == 1 {
                    *value += if dir >> axis & 1 == 1 { -1 } else { 1 };
                }
            }
            (tick, at)
        })
        .collect()
}

/// The machine position of a finished run: the dump's final position and steps, and the `S` lines before them.
struct Frame {
    track: Vec<(u64, [i64; 3])>,
    last: [i64; 3],
    end_mm: [f64; 3],
}

impl Frame {
    fn new(events: &[String], dump: &Value) -> Frame {
        let track = track(events);
        let last = track.last().map_or([0; 3], |t| t.1);
        let steps = [
            dump["steps"]["x"].as_i64().unwrap(),
            dump["steps"]["y"].as_i64().unwrap(),
            dump["steps"]["z"].as_i64().unwrap(),
        ];
        assert_eq!(last, steps, "the S lines do not add up to the dump's steps");
        let end_mm = [
            dump["position"]["x"].as_f64().unwrap(),
            dump["position"]["y"].as_f64().unwrap(),
            dump["position"]["z"].as_f64().unwrap(),
        ];
        Frame {
            track,
            last,
            end_mm,
        }
    }

    fn steps_at(&self, tick: u64) -> [i64; 3] {
        self.track
            .iter()
            .take_while(|(t, _)| *t <= tick)
            .last()
            .map_or([0; 3], |t| t.1)
    }

    fn mm_at(&self, tick: u64) -> [f64; 3] {
        let s = self.steps_at(tick);
        std::array::from_fn(|i| self.end_mm[i] + (s[i] - self.last[i]) as f64 / PER_MM)
    }
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn assert_xyz(got: [f64; 3], want: [f64; 3], tol: f64, what: &str) {
    for axis in 0..3 {
        assert!(
            close(got[axis], want[axis], tol),
            "{what}: axis {axis} is {:.3}, expected {:.3} (got {got:?})",
            got[axis],
            want[axis]
        );
    }
}

/// The status line without `<` and `>`, split into its `|` fields.
fn parts(status: &str) -> Vec<String> {
    status
        .trim_start_matches('<')
        .trim_end_matches('>')
        .split('|')
        .map(str::to_owned)
        .collect()
}

fn head(status: &str) -> String {
    parts(status).into_iter().next().unwrap_or_default()
}

fn field(status: &str, key: &str) -> Option<String> {
    parts(status)
        .into_iter()
        .find_map(|p| p.strip_prefix(key).map(str::to_owned))
}

/// The `MPos:` of a status line in mm.
fn mpos(status: &str) -> [f64; 3] {
    let v = field(status, "MPos:").unwrap_or_else(|| panic!("no MPos in {status}"));
    let n: Vec<f64> = v.split(',').map(|x| x.parse().unwrap()).collect();
    [n[0], n[1], n[2]]
}

/// Polls `?` until `ok` holds; fails after the guard time.
fn wait_status(s: &mut Sender, what: &str, mut ok: impl FnMut(&str) -> bool) -> String {
    let end = Instant::now() + WITHIN;
    loop {
        let status = s.status();
        if ok(&status) {
            return status;
        }
        assert!(Instant::now() < end, "{what}: last status {status}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `$H` and the wait until the machine is idle again.
fn home(s: &mut Sender) {
    assert_eq!(s.command("$H").last().unwrap(), "ok");
    wait_status(s, "homed", |st| head(st) == "Idle");
}

/// The numbers inside `[KEY:...]` of the `$#` lines (the part before a `:` is kept, so `[PRB:x,y,z:1]` gives x,y,z).
fn bracket(lines: &[String], key: &str) -> Option<Vec<f64>> {
    let prefix = format!("[{key}:");
    let line = lines.iter().find(|l| l.contains(&prefix))?;
    let rest = &line[line.find(&prefix)? + prefix.len()..];
    let body = &rest[..rest.find(']')?];
    let body = body.split(':').next()?;
    Some(body.split(',').map(|x| x.parse().unwrap()).collect())
}

fn events_of(path: &Path) -> Vec<String> {
    read_lines(path)
}

fn dump_of(path: &Path) -> Value {
    read_json(path)
}

/// The `T` event lines as (tick, tool).
fn tool_events(events: &[String]) -> Vec<(u64, u32)> {
    rows(events, "T")
        .into_iter()
        .map(|(tick, f)| (tick, f[0].parse().unwrap()))
        .collect()
}

/// The `R` state of every state line with `state`, in order.
fn state_ticks(events: &[String], state: &str) -> Vec<u64> {
    rows(events, "R")
        .into_iter()
        .filter(|(_, f)| f[0] == state)
        .map(|(t, _)| t)
        .collect()
}

/// A `T2 M6` through the TCP sender: `ok`, the `Tool` state, 0xA3, `~`, the return to `Idle`.
fn change_to(s: &mut Sender, tool: u32) -> String {
    assert_eq!(s.command(&format!("T{tool} M6")).last().unwrap(), "ok");
    wait_status(s, "tool", |st| head(st) == "Tool");
    s.raw(&[0xA3]);
    s.raw(b"~");
    wait_status(s, "idle after the change", |st| head(st) == "Idle")
}

// ---------------------------------------------------------------- criteria

/// Criterion 1 (first task): the same touch-off in two runs, the second beside eight busy loops, the same P, R, U and T
/// lines, the same number of steps and the same end position (rebased clock).
fn touch_off_run(name: &str, load: bool) -> (Vec<String>, Value) {
    let dir = scratch_in("tester-zr2q-a1", name);
    let scenario = mode_scenario(
        &dir,
        &root().join("config"),
        "limits-setter-router",
        "probe-tools",
        3,
    );
    let rebased = dir.join("rebased.txt");
    let mut ctl = Ctl::start(
        &dir,
        &scenario,
        true,
        &["--tcp", "0", "--speed", "0", "--rebased", &text(&rebased)],
    );
    let mut s = Sender::connect(ctl.tcp());
    let body = |s: &mut Sender| {
        home(s);
        assert_eq!(s.command("G90 G0 X100 Y60 Z-20").last().unwrap(), "ok");
        wait_status(s, "at the start", |st| head(st) == "Idle");
        change_to(s, 2);
    };
    if load {
        under_load(8, || body(&mut s));
    } else {
        body(&mut s);
    }
    ctl.stop();
    (read_lines(&rebased), ctl.dump_file())
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 1, first task: a touch-off in two runs, the second beside eight busy loops)"]
fn c01_two_runs_one_under_load_have_the_same_tap_lines_steps_and_end() {
    let (quiet, quiet_dump) = touch_off_run("c01-quiet", false);
    let (loaded, loaded_dump) = touch_off_run("c01-load", true);
    let kept = |events: &[String]| -> Vec<String> {
        events
            .iter()
            .filter(|line| {
                let f = fields(line);
                f.len() >= 2 && matches!(f[1], "P" | "R" | "U" | "T")
            })
            .cloned()
            .collect()
    };
    assert_eq!(
        kept(&quiet),
        kept(&loaded),
        "the P, R, U and T lines differ"
    );
    assert_eq!(
        rows(&quiet, "S").len(),
        rows(&loaded, "S").len(),
        "the number of steps differs"
    );
    assert_eq!(
        quiet_dump["steps"], loaded_dump["steps"],
        "the end steps differ"
    );
    assert_eq!(
        quiet_dump["position"], loaded_dump["position"],
        "the end position differs"
    );
    assert!(
        !tool_events(&quiet).is_empty(),
        "the run has no T event: {quiet:?}"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 2: T2 M6 unhomed is error:46 and nothing moves)"]
fn c02_unhomed_tool_change_is_error_46_and_nothing_moves() {
    let dir = scratch_in("tester-zr2q-a1", "c02");
    let scenario = mode_scenario(
        &dir,
        &root().join("config"),
        "limits-setter-router",
        "probe-tools",
        3,
    );
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    let before = wait_status(&mut s, "start", |st| head(st) == "Idle");
    assert_eq!(s.command("T2 M6").last().unwrap(), "error:46");
    let after = s.status();
    assert_eq!(head(&after), "Idle", "{after}");
    assert_eq!(mpos(&before), mpos(&after), "the machine moved");
    ctl.stop();
    let events = events_of(&ctl.events);
    assert!(
        rows(&events, "S").is_empty(),
        "a step was written: {events:?}"
    );
    assert!(tool_events(&events).is_empty(), "a T event: {events:?}");
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 3: T2 M6 from the built-in sender; the moves, the states and the T event)"]
fn c03_the_touch_off_moves_states_and_t_event_as_the_spec_says() {
    let run = gcode_run(
        "c03",
        &root().join("tests/fixtures/scenarios/tool-change-mode3.toml"),
        &root().join(DEMO_GCODE),
        true,
    );
    assert!(run.exit.status.success(), "{}", run.exit.stderr);
    let events = events_of(&run.events);
    let dump = dump_of(&run.dump);
    let frame = Frame::new(&events, &dump);

    // States: `tool` from the M6 through the return, then idle; exactly one stretch.
    let tool = state_ticks(&events, "tool");
    let idle = state_ticks(&events, "idle");
    assert_eq!(tool.len(), 1, "one tool stretch: {tool:?}");
    let t0 = tool[0];
    let t1 = *idle
        .iter()
        .find(|t| **t > t0)
        .expect("no idle after the tool stretch");
    let states: Vec<&str> = dump["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["state"].as_str().unwrap())
        .collect();
    assert!(
        states.contains(&"tool"),
        "the dump has no tool state: {states:?}"
    );

    // `T 2` after the return, none before; one T event.
    let t = tool_events(&events);
    assert_eq!(t.len(), 1, "T events: {t:?}");
    assert_eq!(t[0].1, 2, "T event: {t:?}");
    let tt = t[0].0;
    assert!(tt > t0, "the T event comes before the change: {tt} <= {t0}");

    // The probes: two touches at the setter, inside the stretch.
    let probes = rows(&events, "P");
    let rising: Vec<u64> = probes
        .iter()
        .filter(|(_, f)| f[0] == "1")
        .map(|(t, _)| *t)
        .collect();
    assert_eq!(rising.len(), 2, "rising probe edges: {rising:?}");
    for tick in &rising {
        assert!(
            *tick > t0 && *tick < tt,
            "a probe outside the change: {tick}"
        );
        let at = frame.mm_at(*tick);
        assert_xyz(
            [at[0], at[1], 0.0],
            [250.0, 150.0, 0.0],
            MM,
            "probe at the setter",
        );
    }
    let last_probe = probes.iter().map(|(t, _)| *t).max().unwrap();
    assert!(
        tt > last_probe,
        "the T event comes before the last probe edge"
    );
    assert!(t1 > last_probe, "idle before the last probe");

    // The first XY move of the stretch is above the old Z (-20): Z is at its home, X and Y were at 100, 60.
    let at_start = frame.mm_at(t0);
    assert_xyz(
        [at_start[0], at_start[1], 0.0],
        [100.0, 60.0, 0.0],
        MM,
        "XY at the M6",
    );
    let first_xy = rows(&events, "S")
        .into_iter()
        .find(|(tick, f)| *tick > t0 && f[0].parse::<u32>().unwrap() & 0b11 != 0)
        .map(|(tick, _)| tick)
        .expect("no XY move in the change");
    assert!(first_xy < tt, "XY moved only after the T event");
    assert!(
        frame.mm_at(first_xy)[2] >= -20.0 - MM,
        "the first XY move is below the old Z: {:?}",
        frame.mm_at(first_xy)
    );

    // The offsets the firmware reports: G59.3 at the setter, the reference from the setter's probe.
    let offsets = &dump["firmware"]["offsets"];
    assert_xyz(nums3(&offsets["G59.3"]), [250.0, 150.0, -40.0], MM, "G59.3");
    assert_xyz(
        nums3(&offsets["PRB"]["position"]),
        [250.0, 150.0, -57.5],
        MM,
        "PRB",
    );
    assert!(
        close(offsets["TLR"][0].as_f64().unwrap(), -57.5, MM),
        "TLR {}",
        offsets["TLR"]
    );
    assert_xyz(nums3(&offsets["TLO"]), [0.0, 0.0, 0.0], MM, "TLO");
    assert_eq!(dump["tool"], 2);
    assert_xyz(
        [
            dump["position"]["x"].as_f64().unwrap(),
            dump["position"]["y"].as_f64().unwrap(),
            dump["position"]["z"].as_f64().unwrap(),
        ],
        [120.0, 60.0, -20.0],
        MM,
        "the end position",
    );
}

/// Three numbers of a JSON array.
fn nums3(v: &Value) -> [f64; 3] {
    [
        v[0].as_f64().unwrap(),
        v[1].as_f64().unwrap(),
        v[2].as_f64().unwrap(),
    ]
}

/// The `?` reply lines (all lines up to the status line, which is the last one).
fn status_lines(s: &mut Sender) -> Vec<String> {
    s.raw(b"?");
    let mut all = Vec::new();
    loop {
        let line = s.line();
        let done = line.starts_with('<');
        all.push(line);
        if done {
            return all;
        }
    }
}

/// The `$#` lines that hold the tool length offsets.
fn tool_offset_lines(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter(|l| l.contains("[TLR:") || l.contains("[TLO:"))
        .cloned()
        .collect()
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 3: ? says Tool with Z at its home and X, Y unchanged; then 0xA3 and ~; the $# values)"]
fn c03_status_while_waiting_in_tool_and_the_offsets_after_the_return() {
    let dir = scratch_in("tester-zr2q-a1", "c03-status");
    let scenario = mode_scenario(
        &dir,
        &root().join("config"),
        "limits-setter-router",
        "probe-tools",
        3,
    );
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    home(&mut s);
    let home_pos = mpos(&s.status());
    assert_eq!(s.command("G90 G0 X100 Y60 Z-20").last().unwrap(), "ok");
    let at_start = wait_status(&mut s, "at the start", |st| head(st) == "Idle");
    assert_xyz(mpos(&at_start), [100.0, 60.0, -20.0], MM, "the start");
    assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
    let waiting = wait_status(&mut s, "tool", |st| head(st) == "Tool");
    assert_xyz(
        mpos(&waiting),
        [100.0, 60.0, home_pos[2]],
        MM,
        "in Tool: X and Y unchanged, Z at its home",
    );
    s.raw(&[0xA3]);
    s.raw(b"~");
    let idle = wait_status(&mut s, "idle after the return", |st| head(st) == "Idle");
    assert_eq!(field(&idle, "T:").as_deref(), Some("2"), "{idle}");
    assert_xyz(mpos(&idle), [100.0, 60.0, -20.0], MM, "after the return");
    let offsets = s.command("$#");
    let prb = bracket(&offsets, "PRB").expect("no PRB");
    assert_xyz([prb[0], prb[1], prb[2]], [250.0, 150.0, -57.5], MM, "PRB");
    let tlr = bracket(&offsets, "TLR").expect("no TLR");
    assert!(close(tlr[0], -57.5, MM), "TLR {tlr:?}");
    let tlo = bracket(&offsets, "TLO").expect("no TLO");
    assert_xyz([tlo[0], tlo[1], tlo[2]], [0.0, 0.0, 0.0], MM, "TLO");
    let g59 = bracket(&offsets, "G59.3").expect("no G59.3");
    assert_xyz([g59[0], g59[1], g59[2]], [250.0, 150.0, -40.0], MM, "G59.3");
    ctl.stop();
}

/// Criterion 4 needs a setup in which one `touch_off_z` serves both tools: the setter's start must lie above the contact of the
/// longest tool (T1 at 72.5 touches at Z -17.5; the shipped example's -40 is below it, so the probe is closed at the start,
/// `ALARM:4`, which e10 of `edges_zr2q_a1_tester` records) and `$342` must reach the contact of the shortest (T2 at -57.5). The
/// first version of this test used the shipped -40 and the default `$342=30`, a wrong setup, not a defect: the spec names no
/// `touch_off_z`.
#[test]
#[ignore = "needs the built grblHAL simulator (criterion 4: T1 40 mm longer than T2 gives TLO as the difference of the two probe heights, within one step)"]
fn c04_a_longer_tool_gives_tlo_as_the_difference_of_the_two_probe_heights() {
    longer_tool_check("c04", "-15", &["$342=60"]);
}

/// Criterion 4: T2, then T1 with a gauge 40 mm longer (72.5 against 32.5), the setter's `touch_off_z` as given.
fn longer_tool_check(name: &str, touch_off_z: &str, more: &[&str]) {
    let dir = scratch_in("tester-zr2q-a1", name);
    let config = copy_config(&dir);
    let machine = config.join("machines/limits-setter-router.toml");
    let body = fs::read_to_string(&machine).unwrap();
    assert!(body.contains("touch_off_z = -40\n"), "{body}");
    fs::write(
        &machine,
        body.replacen(
            "touch_off_z = -40\n",
            &format!("touch_off_z = {touch_off_z}\n"),
            1,
        ),
    )
    .unwrap();
    let tools = config.join("tools/probe-tools.toml");
    let before = fs::read_to_string(&tools).unwrap();
    assert!(before.contains("gauge_length = 40\n"), "{before}");
    fs::write(
        &tools,
        before.replacen("gauge_length = 40\n", "gauge_length = 72.5\n", 1),
    )
    .unwrap();
    let scenario = mode_scenario_with(
        &dir,
        &config,
        "limits-setter-router",
        "probe-tools",
        3,
        more,
    );
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    home(&mut s);
    change_to(&mut s, 2);
    let first = s.command("$#");
    let tlr = bracket(&first, "TLR").expect("no TLR")[0];
    assert!(close(tlr, -57.5, MM), "TLR of T2 {tlr}");
    change_to(&mut s, 1);
    let second = s.command("$#");
    let prb = bracket(&second, "PRB").expect("no PRB");
    assert!(
        close(prb[2], -17.5, MM),
        "a 72.5 mm tool touches the pad (top -90) at Z -17.5: {prb:?}"
    );
    let tlo = bracket(&second, "TLO").expect("no TLO");
    let difference = prb[2] - tlr;
    assert!(
        close(tlo[2], difference, STEP_MM),
        "TLO Z {} is not the difference of the probe heights {difference}",
        tlo[2]
    );
    ctl.stop();
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 5: U 2 before the first probe edge, both probes at the T2 height at the setter)"]
fn c05_the_probe_model_uses_tool_2_from_the_start_of_the_touch_off() {
    let scenario_dir = scratch_in("tester-zr2q-a1", "c05-scenario");
    let scenario = mode_scenario(
        &scenario_dir,
        &root().join("config"),
        "limits-setter-router",
        "probe-tools",
        3,
    );
    let run = gcode_run("c05", &scenario, &root().join(DEMO_GCODE), true);
    assert!(run.exit.status.success(), "{}", run.exit.stderr);
    let events = events_of(&run.events);
    let frame = Frame::new(&events, &dump_of(&run.dump));
    let t0 = state_ticks(&events, "tool")[0];
    let u: Vec<(u64, u32)> = rows(&events, "U")
        .into_iter()
        .map(|(t, f)| (t, f[0].parse().unwrap()))
        .collect();
    assert_eq!(u.len(), 1, "U lines: {u:?}");
    assert_eq!(u[0].1, 2, "the probe model's tool: {u:?}");
    assert!(u[0].0 > t0, "U before the change");
    let probes_before_u: Vec<u64> = rows(&events, "P")
        .into_iter()
        .map(|(t, _)| t)
        .filter(|t| *t > t0 && *t < u[0].0)
        .collect();
    assert!(
        probes_before_u.is_empty(),
        "a probe edge before U: {probes_before_u:?}"
    );
    let rising: Vec<u64> = rows(&events, "P")
        .into_iter()
        .filter(|(_, f)| f[0] == "1")
        .map(|(t, _)| t)
        .filter(|t| *t > t0)
        .collect();
    assert_eq!(rising.len(), 2, "rising probe edges: {rising:?}");
    assert!(u[0].0 < rising[0], "U comes after the first probe edge");
    for tick in rising {
        assert_xyz(
            frame.mm_at(tick),
            [250.0, 150.0, -57.5],
            MM,
            "probe edge at the setter",
        );
    }
}

#[test]
fn c06_the_setup_line_is_sent_after_the_settings_for_modes_2_and_3_only() {
    for mode in [0u32, 1, 2, 3, 4] {
        let dir = scratch_in("tester-zr2q-a1", &format!("c06-mode{mode}"));
        let scenario = mode_scenario(
            &dir,
            &root().join("config"),
            "limits-setter-router",
            "probe-tools",
            mode,
        );
        let mut ctl = Ctl::start(&dir, &scenario, false, &["--tcp", "0"]);
        let mut s = Sender::connect(ctl.tcp());
        assert_ne!(s.settings().len(), 0, "no settings reply");
        ctl.stop();
        let received = ctl.received();
        let mode_line = received
            .iter()
            .position(|l| l == &format!("$341={mode}"))
            .unwrap_or_else(|| panic!("$341={mode} not sent: {received:?}"));
        let setup: Vec<(usize, &String)> = received
            .iter()
            .enumerate()
            .filter(|(_, l)| l.starts_with("G10 L2 P9"))
            .collect();
        if mode == 2 || mode == 3 {
            assert_eq!(setup.len(), 1, "mode {mode}: {received:?}");
            assert!(setup[0].0 > mode_line, "the setup line comes before $341");
            let f = fields(setup[0].1);
            assert_eq!(f.len(), 6, "{}", setup[0].1);
            let value = |tok: &str| tok[1..].parse::<f64>().unwrap();
            assert_xyz(
                [value(f[3]), value(f[4]), value(f[5])],
                [250.0, 150.0, -40.0],
                MM,
                "the setup line",
            );
        } else {
            assert!(setup.is_empty(), "mode {mode} sent a setup line: {setup:?}");
        }
    }
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 6: G59.3 is the setter; no setup line for modes 0, 1 and 4)"]
fn c06_g59_3_is_the_setter_for_mode_3_and_not_for_mode_0() {
    for mode in [0u32, 3] {
        let dir = scratch_in("tester-zr2q-a1", &format!("c06-real-mode{mode}"));
        let scenario = mode_scenario(
            &dir,
            &root().join("config"),
            "limits-setter-router",
            "probe-tools",
            mode,
        );
        let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
        let mut s = Sender::connect(ctl.tcp());
        let offsets = s.command("$#");
        let g59 = bracket(&offsets, "G59.3").expect("no G59.3");
        if mode == 3 {
            assert_xyz([g59[0], g59[1], g59[2]], [250.0, 150.0, -40.0], MM, "G59.3");
        } else {
            assert!(
                !close(g59[0], 250.0, MM) || !close(g59[2], -40.0, MM),
                "mode 0 has the setter as G59.3: {g59:?}"
            );
        }
        ctl.stop();
    }
}

/// The byte position of `needle` in the relevant text, for the machine file's key.
fn value_column(line: &str) -> u32 {
    let eq = line.find('=').unwrap();
    let rest = &line[eq + 1..];
    let skipped = rest.len() - rest.trim_start().len();
    (eq + 1 + skipped) as u32 + 1
}

#[test]
fn c06_missing_touch_off_z_fails_at_load_naming_the_341_setting() {
    let dir = scratch_in("tester-zr2q-a1", "c06-missing");
    let config = copy_config(&dir);
    let machine = config.join("machines/limits-setter-router.toml");
    let before = fs::read_to_string(&machine).unwrap();
    let kept = before
        .lines()
        .filter(|l| !l.starts_with("touch_off_z"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert!(kept.len() < before.len(), "no touch_off_z line to remove");
    fs::write(&machine, kept).unwrap();
    let scenario = mode_scenario(&dir, &config, "limits-setter-router", "probe-tools", 3);
    let (line, col) = position_of(&fs::read_to_string(&scenario).unwrap(), "$341=");
    let events = dir.join("events.txt");
    let exit = spawn_capture(
        &dir,
        argv_owned(&[
            "run",
            "--events",
            &text(&events),
            "--scenario",
            &text(&scenario),
            "--firmware",
            &text(&stand_in()),
            "--tcp",
            "0",
        ]),
    );
    assert!(!exit.status.success(), "a load without touch_off_z started");
    assert!(exit.stderr.contains("touch_off_z"), "{}", exit.stderr);
    assert!(
        names_setting(&exit.stderr, "scenario.toml", line, col),
        "not the $341 setting at {line}:{col}: {}",
        exit.stderr
    );
}

#[test]
fn c06_touch_off_z_at_or_below_top_z_or_above_travel_fails_with_file_line_and_column() {
    for value in ["-90", "-95", "3"] {
        let dir = scratch_in("tester-zr2q-a1", &format!("c06-range-{value}"));
        let config = copy_config(&dir);
        let machine = config.join("machines/limits-setter-router.toml");
        let before = fs::read_to_string(&machine).unwrap();
        assert!(before.contains("touch_off_z = -40\n"), "{before}");
        fs::write(
            &machine,
            before.replace("touch_off_z = -40\n", &format!("touch_off_z = {value}\n")),
        )
        .unwrap();
        let (line, key_col) = position_of(&fs::read_to_string(&machine).unwrap(), "touch_off_z");
        let value_col = value_column(
            fs::read_to_string(&machine)
                .unwrap()
                .lines()
                .nth(line as usize - 1)
                .unwrap(),
        );
        let scenario = mode_scenario(&dir, &config, "limits-setter-router", "probe-tools", 3);
        let events = dir.join("events.txt");
        let exit = spawn_capture(
            &dir,
            argv_owned(&[
                "run",
                "--events",
                &text(&events),
                "--scenario",
                &text(&scenario),
                "--firmware",
                &text(&stand_in()),
                "--tcp",
                "0",
            ]),
        );
        assert!(!exit.status.success(), "touch_off_z {value} loaded");
        assert!(
            names_position(&exit.stderr, "limits-setter-router.toml", line, key_col)
                || names_position(&exit.stderr, "limits-setter-router.toml", line, value_col),
            "touch_off_z {value}: no file, line and column {line}:{key_col} or {value_col}: {}",
            exit.stderr
        );
    }
}

#[test]
fn c07_the_built_in_sender_sends_0xa3_then_tilde_only_for_mode_3() {
    for mode in [0u32, 3] {
        let scenario_dir = scratch_in("tester-zr2q-a1", &format!("c07-scenario-{mode}"));
        let scenario = mode_scenario(
            &scenario_dir,
            &root().join("config"),
            "limits-setter-router",
            "probe-tools",
            mode,
        );
        let run = gcode_run(
            &format!("c07-mode{mode}"),
            &scenario,
            &root().join(DEMO_GCODE),
            false,
        );
        assert!(run.exit.status.success(), "{}", run.exit.stderr);
        let realtime = read_lines(&PathBuf::from(format!("{}.realtime", run.events.display())));
        let acks: Vec<usize> = realtime
            .iter()
            .enumerate()
            .filter(|(_, l)| *l == "0xA3")
            .map(|(i, _)| i)
            .collect();
        if mode == 3 {
            assert_eq!(acks.len(), 1, "realtime: {realtime:?}");
            assert_eq!(
                realtime.get(acks[0] + 1).map(String::as_str),
                Some("~"),
                "{realtime:?}"
            );
        } else {
            assert!(acks.is_empty(), "mode 0 sent 0xA3: {realtime:?}");
            assert!(
                realtime.iter().any(|l| l == "~"),
                "mode 0 sent no ~: {realtime:?}"
            );
        }
    }
}

#[test]
fn c07_modes_1_and_2_are_refused_for_a_program_in_one_line_and_start_nothing() {
    for mode in [1u32, 2] {
        let dir = scratch_in("tester-zr2q-a1", &format!("c07-refused-{mode}"));
        let scenario = mode_scenario(
            &dir,
            &root().join("config"),
            "limits-setter-router",
            "probe-tools",
            mode,
        );
        let events = dir.join("events.txt");
        let exit = spawn_capture(
            &dir,
            argv_owned(&[
                "run",
                "--events",
                &text(&events),
                "--scenario",
                &text(&scenario),
                "--gcode",
                &text(&root().join(DEMO_GCODE)),
                "--firmware",
                &text(&stand_in()),
                "--exit-when-idle",
            ]),
        );
        assert!(!exit.status.success(), "mode {mode} ran a program");
        let lines: Vec<&str> = exit
            .stderr
            .lines()
            .filter(|l| !l.trim().is_empty())
            .collect();
        assert_eq!(lines.len(), 1, "mode {mode}: {}", exit.stderr);
        assert!(!events.exists(), "mode {mode} wrote an event file");
        assert!(
            !PathBuf::from(format!("{}.received", events.display())).exists(),
            "mode {mode} sent lines to a firmware"
        );
    }
}

#[test]
fn c08_a_magazine_without_macro_in_mode_1_to_3_fails_at_load_naming_the_341_setting() {
    for mode in [1u32, 2, 3] {
        let dir = scratch_in("tester-zr2q-a1", &format!("c08-mode{mode}"));
        let scenario = mode_scenario(
            &dir,
            &config_with_ed3f_atc(&dir),
            "atc-router",
            "probe-tools",
            mode,
        );
        let (line, col) = position_of(&fs::read_to_string(&scenario).unwrap(), "$341=");
        let events = dir.join("events.txt");
        let exit = spawn_capture(
            &dir,
            argv_owned(&[
                "run",
                "--events",
                &text(&events),
                "--scenario",
                &text(&scenario),
                "--firmware",
                &text(&stand_in()),
                "--tcp",
                "0",
            ]),
        );
        assert!(!exit.status.success(), "magazine with $341={mode} loaded");
        assert!(
            names_setting(&exit.stderr, "scenario.toml", line, col),
            "mode {mode}: not the $341 setting at {line}:{col}: {}",
            exit.stderr
        );
    }
}

#[test]
fn c08_mode_0_on_a_magazine_loads() {
    let dir = scratch_in("tester-zr2q-a1", "c08-mode0");
    let scenario = mode_scenario(
        &dir,
        &config_with_ed3f_atc(&dir),
        "atc-router",
        "probe-tools",
        0,
    );
    let mut ctl = Ctl::start(&dir, &scenario, false, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    assert!(!s.settings().is_empty(), "no settings reply");
    ctl.stop();
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 9: mode 0 with only ~ writes no U, W or R tool lines)"]
fn c09_mode_0_writes_no_touch_off_lines_and_the_program_goes_on() {
    let scenario_dir = scratch_in("tester-zr2q-a1", "c09-scenario");
    let scenario = mode_scenario(
        &scenario_dir,
        &root().join("config"),
        "limits-setter-router",
        "probe-tools",
        0,
    );
    let run = gcode_run("c09", &scenario, &root().join(DEMO_GCODE), true);
    assert!(run.exit.status.success(), "{}", run.exit.stderr);
    let events = events_of(&run.events);
    assert!(rows(&events, "U").is_empty(), "a U line in mode 0");
    assert!(rows(&events, "W").is_empty(), "a W line in mode 0");
    assert!(
        state_ticks(&events, "tool").is_empty(),
        "an R tool line in mode 0"
    );
    let t = tool_events(&events);
    assert_eq!(t.len(), 1, "{t:?}");
    assert_eq!(t[0].1, 2);
    let dump = dump_of(&run.dump);
    assert_xyz(
        [
            dump["position"]["x"].as_f64().unwrap(),
            dump["position"]["y"].as_f64().unwrap(),
            dump["position"]["z"].as_f64().unwrap(),
        ],
        [120.0, 60.0, -20.0],
        MM,
        "mode 0 stands where the program left it, then G0 X120",
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 10, characterisation: a ~ without 0xA3 ends the change at once)"]
fn c10_a_tilde_without_0xa3_ends_the_change_at_once_with_no_touch_off() {
    let dir = scratch_in("tester-zr2q-a1", "c10");
    let scenario = mode_scenario(
        &dir,
        &root().join("config"),
        "limits-setter-router",
        "probe-tools",
        3,
    );
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    home(&mut s);
    assert_eq!(s.command("G90 G0 X100 Y60 Z-20").last().unwrap(), "ok");
    let before = wait_status(&mut s, "at the start", |st| head(st) == "Idle");
    let before_offsets = s.command("$#");
    assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
    let waiting = wait_status(&mut s, "tool", |st| head(st) == "Tool");
    // The M6 retracts Z to its home before Tool (the spec's "Z to home (at the M6)"): XY stay where they were.
    assert_xyz(
        [mpos(&waiting)[0], mpos(&waiting)[1], 0.0],
        [mpos(&before)[0], mpos(&before)[1], 0.0],
        MM,
        "in Tool: XY unchanged",
    );
    s.raw(b"~");
    let after = wait_status(&mut s, "idle", |st| head(st) == "Idle");
    assert_xyz(
        mpos(&after),
        mpos(&waiting),
        MM,
        "no move toward the setter after the ~",
    );
    let after_offsets = s.command("$#");
    assert_eq!(
        tool_offset_lines(&after_offsets),
        tool_offset_lines(&before_offsets),
        "TLR or TLO changed"
    );
    ctl.stop();
    let events = events_of(&ctl.events);
    let t = tool_events(&events);
    assert_eq!(t.len(), 1, "{t:?}");
    assert_eq!(t[0].1, 2);
    assert!(rows(&events, "P").is_empty(), "a probe edge without 0xA3");
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 11, characterisation: in Tool no line is read until 0xA3, and the X jog runs after ~)"]
fn c11_in_tool_no_line_is_read_until_0xa3_and_the_pending_jog_runs_after_the_tilde() {
    let dir = scratch_in("tester-zr2q-a1", "c11");
    let scenario = mode_scenario(
        &dir,
        &root().join("config"),
        "limits-setter-router",
        "probe-tools",
        0,
    );
    let mut ctl = Ctl::start(&dir, &scenario, true, &["--tcp", "0"]);
    let mut s = Sender::connect(ctl.tcp());
    home(&mut s);
    assert_eq!(s.command("G90 G0 X100 Y60 Z-20").last().unwrap(), "ok");
    wait_status(&mut s, "at the start", |st| head(st) == "Idle");
    assert_eq!(s.command("T2 M6").last().unwrap(), "ok");
    let waiting = wait_status(&mut s, "tool", |st| head(st) == "Tool");
    let start = mpos(&waiting);

    // A jog in Tool gets no reply and does not move.
    s.send("$J=G91 X5 F600\n");
    let lines = status_lines(&mut s);
    assert!(
        !lines.iter().any(|l| l == "ok" || l.starts_with("error:")),
        "a reply to a line read in Tool: {lines:?}"
    );
    assert_xyz(mpos(lines.last().unwrap()), start, MM, "the X jog in Tool");

    // After 0xA3 a jog gets its ok and moves in Y.
    s.raw(&[0xA3]);
    let reply = s.command("$J=G91 Y5 F600");
    assert_eq!(reply.last().unwrap(), "ok", "{reply:?}");
    wait_status(&mut s, "Y moved", |st| {
        close(mpos(st)[1], start[1] + 5.0, MM)
    });

    // The ~ ends the change; the X jog that was waiting runs after it and is answered then.
    s.raw(b"~");
    let answered = s.until_reply();
    assert_eq!(answered.last().unwrap(), "ok", "{answered:?}");
    let idle = wait_status(&mut s, "idle", |st| {
        head(st) == "Idle" && close(mpos(st)[0], start[0] + 5.0, MM)
    });
    assert_xyz(
        mpos(&idle),
        [start[0] + 5.0, start[1] + 5.0, start[2]],
        MM,
        "after the X jog",
    );
    ctl.stop();

    let events = events_of(&ctl.events);
    let frame = Frame::new(&events, &dump_of(&ctl.dump));
    let t = tool_events(&events);
    assert_eq!(t.len(), 1, "{t:?}");
    // The waiting X jog ran after the ~: X is still at the start at the T event.
    let x_at_t = frame.mm_at(t[0].0)[0];
    assert!(
        close(x_at_t, start[0], MM),
        "X at the T event is {x_at_t}, expected the start {}",
        start[0]
    );
}
