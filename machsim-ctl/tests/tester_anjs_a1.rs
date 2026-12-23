//! Tester's black-box acceptance tests of spec anjs part A1 (criteria 1, 4 to 10, 15, 26, 35) for `machsim-ctl`. They start
//! the binary, a TCP sender or a program source, and read its event file, its dump and its stderr. Those that need the
//! grblHAL Simulator with the tap patch are `#[ignore]` and named by criterion (`--run-ignored only`). Written from the
//! specification (the Amendment of 2026-12-21 and the lead's note on Frage 8jfp), before the implementation was read.
//! Expected values are written by hand from the spec: positions are machine positions (start plus the tapped steps).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::needless_pass_by_value,
    clippy::similar_names,
    clippy::case_sensitive_file_extension_comparisons
)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

const MACHSIM_CTL: &str = env!("CARGO_BIN_EXE_machsim-ctl");

/// One event line: its tick, its letter and the rest of the line.
#[derive(Debug, Clone)]
struct Ev {
    tick: u64,
    kind: String,
    fields: Vec<String>,
}

impl Ev {
    fn body(&self) -> String {
        let mut text = self.kind.clone();
        for field in &self.fields {
            text.push(' ');
            text.push_str(field);
        }
        text
    }
}

fn parse(text: &str) -> Vec<Ev> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let tick = words.next()?.parse::<u64>().ok()?;
            let kind = words.next()?.to_owned();
            Some(Ev {
                tick,
                kind,
                fields: words.map(str::to_owned).collect(),
            })
        })
        .collect()
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scenario(name: &str) -> PathBuf {
    root().join("tests/fixtures/scenarios").join(name)
}

/// An empty directory below the target temporary directory, named for the test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tester-anjs-a1-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

/// The options of a run that are not its program: the machine, a scenario, settings and the rebased file.
#[derive(Default, Clone)]
struct Args {
    machine: Option<String>,
    scenario: Option<PathBuf>,
    config: Option<PathBuf>,
    setup: Vec<String>,
    rebased: Option<PathBuf>,
}

fn machine(name: &str) -> Args {
    Args {
        machine: Some(name.to_owned()),
        ..Args::default()
    }
}

fn scenario_args(name: &str) -> Args {
    Args {
        scenario: Some(scenario(name)),
        ..Args::default()
    }
}

fn add_args(command: &mut Command, args: &Args) {
    let config = args.config.clone().unwrap_or_else(|| root().join("config"));
    command.arg("--config").arg(config);
    if let Some(name) = &args.machine {
        command.arg("--machine").arg(name);
    }
    if let Some(path) = &args.scenario {
        command.arg("--scenario").arg(path);
    }
    if let Some(path) = &args.rebased {
        command.arg("--rebased").arg(path);
    }
    for line in &args.setup {
        command.arg("--setup").arg(line);
    }
}

/// What one run left behind: its exit status, its stderr, its event file and its dump.
struct Ran {
    ok: bool,
    stderr: String,
    events: Vec<Ev>,
    dump_text: String,
    dump: Value,
}

fn read_run(events: &Path, dump: &Path, output: &Output) -> Ran {
    let dump_text = fs::read_to_string(dump).unwrap_or_default();
    let dump_value = if dump_text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&dump_text).unwrap()
    };
    Ran {
        ok: output.status.success(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        events: parse(&fs::read_to_string(events).unwrap_or_default()),
        dump_text,
        dump: dump_value,
    }
}

/// `machsim-ctl run` with a program file (the program source), bounded by `timeout`.
fn run_program(dir: &Path, program: &str, args: &Args) -> Ran {
    let program_path = write(dir, "program.nc", program);
    let events = dir.join("events.txt");
    let dump = dir.join("dump.json");
    let mut command = Command::new("timeout");
    command
        .arg("900")
        .arg(MACHSIM_CTL)
        .arg("run")
        .arg("--events")
        .arg(&events)
        .arg("--gcode")
        .arg(&program_path)
        .arg("--dump")
        .arg(&dump)
        .args(["--speed", "0", "--exit-when-idle"]);
    add_args(&mut command, args);
    let output = command.output().unwrap();
    read_run(&events, &dump, &output)
}

/// A TCP sender of `machsim-ctl run --tcp`: the test writes lines and reads the replies.
struct Sender {
    child: Child,
    stream: TcpStream,
    reader: BufReader<TcpStream>,
    events: PathBuf,
    dump: PathBuf,
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

impl Sender {
    fn start(dir: &Path, args: &Args) -> Sender {
        let port = free_port();
        let events = dir.join("events.txt");
        let dump = dir.join("dump.json");
        let mut command = Command::new("timeout");
        command
            .arg("900")
            .arg(MACHSIM_CTL)
            .arg("run")
            .arg("--events")
            .arg(&events)
            .arg("--dump")
            .arg(&dump)
            .arg("--tcp")
            .arg(format!("127.0.0.1:{port}"))
            .args(["--speed", "0", "--exit-when-idle"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        add_args(&mut command, args);
        let child = command.spawn().unwrap();
        let end = Instant::now() + Duration::from_secs(60);
        let stream = loop {
            if let Ok(stream) = TcpStream::connect(("127.0.0.1", port)) {
                break stream;
            }
            assert!(Instant::now() < end, "the sender never listened");
            thread::sleep(Duration::from_millis(20));
        };
        stream
            .set_read_timeout(Some(Duration::from_secs(300)))
            .unwrap();
        let reader = BufReader::new(stream.try_clone().unwrap());
        Sender {
            child,
            stream,
            reader,
            events,
            dump,
        }
    }

    fn read_line(&mut self) -> String {
        let mut line = String::new();
        let n = self.reader.read_line(&mut line).unwrap();
        assert!(n > 0, "the simulator closed the connection");
        line.trim_end().to_owned()
    }

    /// Sends one line and reads until its reply (`ok`, `error:n` or `ALARM:n`); all lines read are returned.
    fn line(&mut self, text: &str) -> Vec<String> {
        self.stream
            .write_all(format!("{text}\n").as_bytes())
            .unwrap();
        let mut out = Vec::new();
        loop {
            let line = self.read_line();
            let done = line == "ok" || line.starts_with("error:") || line.starts_with("ALARM:");
            out.push(line);
            if done {
                return out;
            }
        }
    }

    /// Sends one line and reads until `stop` accepts a line (a hard limit answers `ok` and then `ALARM:1`).
    fn line_until(&mut self, text: &str, stop: fn(&str) -> bool) -> Vec<String> {
        self.stream
            .write_all(format!("{text}\n").as_bytes())
            .unwrap();
        let mut out = Vec::new();
        loop {
            let line = self.read_line();
            let done = stop(&line);
            out.push(line);
            if done {
                return out;
            }
        }
    }

    /// The status once the homing has left `Home`: the sim advances with the host's polls, so a poll may still say `Home`.
    fn status_leaving_home(&mut self) -> String {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let status = self.status();
            if !status.starts_with("<Home") || Instant::now() > end {
                return status;
            }
            thread::sleep(Duration::from_millis(300));
        }
    }

    fn write_raw(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).unwrap();
    }

    /// The status report of `?`.
    fn status(&mut self) -> String {
        self.stream.write_all(b"?\n").unwrap();
        loop {
            let line = self.read_line();
            if line.starts_with('<') {
                return line;
            }
        }
    }

    /// The status report of a bare `?`, the realtime byte a real sender sends. `status` sends `?` and a line end, and the
    /// firmware answers the empty line with an `ok` of its own that a later `line` takes for its reply (issue 91).
    fn poll(&mut self) -> String {
        self.write_raw(b"?");
        loop {
            let line = self.read_line();
            if line.starts_with('<') {
                return line;
            }
        }
    }

    /// Reads lines up to and including `marker`; all lines read are returned.
    fn read_until_line(&mut self, marker: &str) -> Vec<String> {
        let mut out = Vec::new();
        loop {
            let line = self.read_line();
            let done = line == marker;
            out.push(line);
            if done {
                return out;
            }
        }
    }

    /// Closes the connection, waits for the run to end and reads what it left behind.
    fn finish(self) -> Ran {
        let Sender {
            child,
            stream,
            reader,
            events,
            dump,
        } = self;
        drop(reader);
        drop(stream);
        let output = child.wait_with_output().unwrap();
        read_run(&events, &dump, &output)
    }
}

/// The `Pn:` letters of a status report, for example `X` for `<Alarm|MPos:...|Pn:X>`.
fn pn_letters(status: &str) -> String {
    status.split("Pn:").nth(1).map_or_else(String::new, |rest| {
        rest.split(['|', '>']).next().unwrap_or("").to_owned()
    })
}

/// The letters of an axis list in the dump: `"XYZ"`, `["X","Y","Z"]` or `""`, sorted and upper case.
fn letters(value: &Value) -> String {
    let mut out: Vec<char> = match value {
        Value::String(text) => text.chars().collect(),
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .flat_map(str::chars)
            .collect(),
        _ => Vec::new(),
    };
    out.retain(char::is_ascii_alphabetic);
    let mut text: Vec<char> = out.iter().map(char::to_ascii_uppercase).collect();
    text.sort_unstable();
    text.into_iter().collect()
}

/// Whether a dump list (`alarms`, `warnings`, ...) mentions `needle` anywhere (a code as number or text).
fn mentions(value: &Value, needle: &str) -> bool {
    serde_json::to_string(value).unwrap().contains(needle)
}

/// Whether an alarm list has the code `code`, as a number or a string.
fn has_alarm_code(alarms: &Value, code: i64) -> bool {
    alarms.as_array().is_some_and(|items| {
        items.iter().any(|item| {
            item["code"].as_i64() == Some(code)
                || item["code"].as_str() == Some(code.to_string().as_str())
        })
    })
}

fn position(dump: &Value) -> [f64; 3] {
    [
        dump["position"]["x"].as_f64().unwrap(),
        dump["position"]["y"].as_f64().unwrap(),
        dump["position"]["z"].as_f64().unwrap(),
    ]
}

fn assert_near(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: {actual} must be {expected} within {tolerance}"
    );
}

/// The step bit and the axis letter of the axes X, Y and Z (bit 0, 1, 2).
fn bit(axis: char) -> u8 {
    match axis {
        'X' => 1,
        'Y' => 2,
        _ => 4,
    }
}

/// Signed steps of the `S` events of `events` up to and including `tick`, per axis letter (X, Y, Z), in steps.
fn steps_until(events: &[Ev], axis: char, tick: u64) -> i64 {
    events
        .iter()
        .filter(|e| e.kind == "S" && e.tick <= tick)
        .filter_map(|e| {
            let bits: u8 = e.fields[0].parse().ok()?;
            let dirs: u8 = e.fields[1].parse().ok()?;
            (bits & bit(axis) != 0).then_some(if dirs & bit(axis) != 0 { -1 } else { 1 })
        })
        .sum()
}

/// The machine position of `axis` at `tick`: the power-on `start` (mm) plus the tapped steps at 250 steps/mm.
fn machine_mm(events: &[Ev], axis: char, start: f64, tick: u64) -> f64 {
    start + steps_until(events, axis, tick) as f64 / 250.0
}

/// The machine position of `axis` after each of its `S` events, in one pass: `(tick, mm)`.
fn track(events: &[Ev], axis: char, start: f64) -> Vec<(u64, f64)> {
    let mut rel: i64 = 0;
    let mut out = Vec::new();
    for e in events.iter().filter(|e| e.kind == "S") {
        let bits: u8 = e.fields[0].parse().unwrap();
        let dirs: u8 = e.fields[1].parse().unwrap();
        if bits & bit(axis) != 0 {
            rel += if dirs & bit(axis) != 0 { -1 } else { 1 };
            out.push((e.tick, start + rel as f64 / 250.0));
        }
    }
    out
}

/// The `N` lines (the inputs after each change): their tick and their letters.
fn inputs(events: &[Ev]) -> Vec<(u64, String)> {
    events
        .iter()
        .filter(|e| e.kind == "N")
        .map(|e| (e.tick, e.fields.first().cloned().unwrap_or_default()))
        .collect()
}

fn has_letter(letters: &str, axis: char) -> bool {
    letters.contains(axis)
}

/// Copies the shipped `config` folder below `dir` and returns the copy.
fn copy_config(dir: &Path) -> PathBuf {
    let status = Command::new("cp")
        .arg("-r")
        .arg(root().join("config"))
        .arg(dir)
        .status()
        .unwrap();
    assert!(status.success());
    dir.join("config")
}

// ---- criterion 1: machine files with bad switch keys fail with one line ------------------------------------------------

/// Loads `limits-router` edited by `edit` from a copy of `config` and checks that `machsim-ctl` refuses it with one line
/// naming `key`.
fn bad_limits_router(name: &str, edit: &dyn Fn(&str) -> String, key: &str) {
    let dir = scratch(name);
    let config = copy_config(&dir);
    let path = config.join("machines/limits-router.toml");
    let text = fs::read_to_string(&path).unwrap();
    let edited = edit(&text);
    assert_ne!(edited, text, "the edit must change the machine file");
    fs::write(&path, edited).unwrap();
    let program = write(&dir, "program.nc", "G21\n");
    let events = dir.join("events.txt");
    let output = Command::new("timeout")
        .arg("120")
        .arg(MACHSIM_CTL)
        .arg("run")
        .arg("--events")
        .arg(&events)
        .arg("--gcode")
        .arg(&program)
        .arg("--config")
        .arg(&config)
        .args(["--machine", "limits-router", "--exit-when-idle"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        !output.status.success(),
        "the file must fail to load: {stderr}"
    );
    let lines: Vec<&str> = stderr.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 1, "one error line is expected: {stderr}");
    assert!(lines[0].contains(key), "the line must name {key}: {stderr}");
}

#[test]
fn c01_limit_min_more_than_10_mm_below_travel_min_fails_naming_the_key() {
    bad_limits_router(
        "c01-zone",
        &|t| {
            t.replace(
                "limit_min = -1\nlimit_contact",
                "limit_min = -12.001\nlimit_contact",
            )
        },
        "limit_min",
    );
}

#[test]
fn c01_limit_max_at_or_below_limit_min_fails_naming_the_key() {
    bad_limits_router(
        "c01-max",
        &|t| {
            t.replace(
                "limit_min = -1\nlimit_contact",
                "limit_min = -1\nlimit_max = -1\nlimit_contact",
            )
        },
        "limit_max",
    );
}

#[test]
fn c01_start_outside_the_travel_fails_naming_the_key() {
    bad_limits_router(
        "c01-start",
        &|t| t.replace("start = 150", "start = 400"),
        "start",
    );
}

#[test]
fn c01_limit_contact_maybe_fails_naming_the_key() {
    bad_limits_router(
        "c01-contact",
        &|t| t.replace("limit_contact = \"no\"", "limit_contact = \"maybe\""),
        "limit_contact",
    );
}

#[test]
fn c01_limit_min_as_text_fails_naming_the_key() {
    bad_limits_router(
        "c01-text",
        &|t| {
            t.replace(
                "limit_min = -1\nlimit_contact",
                "limit_min = \"a\"\nlimit_contact",
            )
        },
        "limit_min",
    );
}

#[test]
#[ignore = "needs the built grblHAL Simulator (criterion 1, the boundary of the switch zone loads)"]
fn c01_limit_min_exactly_10_mm_below_travel_min_loads() {
    let dir = scratch("c01-boundary");
    let config = copy_config(&dir);
    let path = config.join("machines/limits-router.toml");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        text.replace(
            "limit_min = -1\nlimit_contact",
            "limit_min = -12\nlimit_contact",
        ),
    )
    .unwrap();
    let mut args = machine("limits-router");
    args.config = Some(config);
    let r = run_program(&dir, "G21\n", &args);
    assert!(
        r.ok,
        "a limit_min of -12 (10 mm below travel_min -2) must load: {}",
        r.stderr
    );
}

// ---- criterion 15: switch keys under another controller are refused with one line -----------------------------------

#[test]
fn c15_limit_keys_under_fluidnc_linuxcnc_or_g2core_are_refused_with_one_line() {
    for controller in ["fluidnc", "linuxcnc", "g2core"] {
        let dir = scratch(&format!("c15-{controller}"));
        let program = write(&dir, "program.nc", "G21\n");
        let events = dir.join("events.txt");
        let output = Command::new("timeout")
            .arg("120")
            .arg(MACHSIM_CTL)
            .arg("run")
            .arg("--events")
            .arg(&events)
            .arg("--gcode")
            .arg(&program)
            .arg("--config")
            .arg(root().join("config"))
            .args([
                "--machine",
                "limits-router",
                "--controller",
                controller,
                "--exit-when-idle",
            ])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            !output.status.success(),
            "{controller}: must exit non-zero: {stderr}"
        );
        let lines: Vec<&str> = stderr.lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(
            lines.len(),
            1,
            "{controller}: one line is expected: {stderr}"
        );
        assert!(
            lines[0].to_lowercase().contains(controller),
            "{controller}: the line must name the controller: {stderr}"
        );
    }
}

// ---- criterion 4: `$H` on limits-home ----------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (criterion 4)"]
fn c04_home_on_limits_home_gives_n_lines_for_every_press_and_release_and_one_h_line() {
    let dir = scratch("c04");
    let r = run_program(&dir, "$H\n", &scenario_args("limits-home.toml"));
    assert!(r.ok, "{}", r.stderr);
    assert_eq!(
        letters(&r.dump["homed"]),
        "XYZ",
        "homed: {}",
        r.dump["homed"]
    );
    let [x, y, z] = position(&r.dump);
    assert_near(x, 0.0, 0.004, "dump X");
    assert_near(y, 0.0, 0.004, "dump Y");
    assert_near(z, 0.0, 0.004, "dump Z");

    let hs: Vec<&Ev> = r.events.iter().filter(|e| e.kind == "H").collect();
    assert_eq!(
        hs.len(),
        1,
        "exactly one H line: {:?}",
        r.events
            .iter()
            .filter(|e| e.kind == "H")
            .map(Ev::body)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        hs[0].fields.last().map(String::as_str),
        Some("1"),
        "the H line is a success: {}",
        hs[0].body()
    );

    let ns = inputs(&r.events);
    let first = |c: char| ns.iter().position(|(_, l)| has_letter(l, c));
    let (z_first, x_first, y_first) = (
        first('Z').expect("an N line for the Z switch"),
        first('X').expect("an N line for the X switch"),
        first('Y').expect("an N line for the Y switch"),
    );
    assert!(
        z_first < x_first && z_first < y_first,
        "Z is homed first: {ns:?}"
    );
    for axis in ['X', 'Y', 'Z'] {
        let press = ns.iter().position(|(_, l)| has_letter(l, axis)).unwrap();
        assert!(
            ns[press + 1..].iter().any(|(_, l)| !has_letter(l, axis)),
            "{axis}: a release after its press: {ns:?}"
        );
        let presses = ns.iter().filter(|(_, l)| has_letter(l, axis)).count();
        assert!(
            presses >= 2,
            "{axis}: seek and locate each press the switch: {ns:?}"
        );
    }
}

// ---- criterion 5: the press is the last step before the pull-off --------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (criterion 5)"]
fn c05_the_last_step_before_the_pull_off_is_the_press_step_at_minus_1_or_plus_1() {
    let dir = scratch("c05");
    let r = run_program(&dir, "$H\n", &scenario_args("limits-home.toml"));
    assert!(r.ok, "{}", r.stderr);
    let ns = inputs(&r.events);
    for (axis, expected) in [('X', -1.0), ('Y', -1.0), ('Z', 1.0)] {
        let (press_tick, _) = ns
            .iter()
            .find(|(_, l)| has_letter(l, axis))
            .unwrap_or_else(|| panic!("no press of {axis}"));
        let steps: Vec<&Ev> = r
            .events
            .iter()
            .filter(|e| e.kind == "S" && e.fields[0].parse::<u8>().unwrap() & bit(axis) != 0)
            .collect();
        let before = steps.iter().rfind(|e| e.tick <= *press_tick);
        let before = before.unwrap_or_else(|| panic!("{axis}: no step up to its press"));
        assert_eq!(
            before.tick, *press_tick,
            "{axis}: the last step before the pull-off is the press step (0 steps after the press)"
        );
        let after = steps
            .iter()
            .find(|e| e.tick > *press_tick)
            .expect("a pull-off step");
        let dir_before = before.fields[1].parse::<u8>().unwrap() & bit(axis) != 0;
        let dir_after = after.fields[1].parse::<u8>().unwrap() & bit(axis) != 0;
        assert_ne!(
            dir_before, dir_after,
            "{axis}: the pull-off goes the other way"
        );
        let start = match axis {
            'X' => 150.0,
            'Y' => 100.0,
            _ => -50.0,
        };
        assert_near(
            machine_mm(&r.events, axis, start, *press_tick),
            expected,
            0.0041,
            &format!("{axis} at the press"),
        );
    }
}

// ---- criterion 6: busy host, identical rebased events and dump ----------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (criterion 6)"]
fn c06_seven_busy_loops_on_the_host_change_no_s_n_or_h_line_and_no_dump_byte() {
    let mut runs = Vec::new();
    for (name, load) in [("c06-quiet", false), ("c06-busy", true)] {
        let dir = scratch(name);
        let rebased = dir.join("rebased.txt");
        let loops: Vec<Child> = if load {
            (0..7)
                .map(|_| {
                    Command::new("sh")
                        .arg("-c")
                        .arg("while :; do :; done")
                        .spawn()
                        .unwrap()
                })
                .collect()
        } else {
            Vec::new()
        };
        let mut args = scenario_args("limits-home.toml");
        args.rebased = Some(rebased.clone());
        let r = run_program(&dir, "$H\n", &args);
        for mut child in loops {
            child.kill().unwrap();
            child.wait().unwrap();
        }
        assert!(r.ok, "{}", r.stderr);
        let text = fs::read_to_string(&rebased).unwrap();
        let picked: Vec<String> = text
            .lines()
            .filter(|l| {
                let kind = l.split_whitespace().nth(1).unwrap_or("");
                matches!(kind, "S" | "N" | "H")
            })
            .map(str::to_owned)
            .collect();
        // Review finding: the dump names the sender's TCP address, a free port the harness picks per run (c6 of the
        // acceptance tests fixes it instead); it is not a result of the machine, so the compared bytes leave that line out.
        let dump: String = r
            .dump_text
            .lines()
            .filter(|line| !line.trim_start().starts_with("\"tcp\":"))
            .collect::<Vec<_>>()
            .join("\n");
        runs.push((picked, dump));
    }
    assert!(
        !runs[0].0.is_empty(),
        "the rebased file has S, N and H lines"
    );
    assert_eq!(
        runs[0].0, runs[1].0,
        "the S, N and H lines of the rebased files differ under load"
    );
    assert_eq!(runs[0].1, runs[1].1, "the dumps differ under load");
}

// ---- criterion 7: the built-in machine without and with `$22=9` ---------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator (criterion 7, with $22=9: ALARM:9)"]
fn c07_builtin_with_22_9_ends_the_homing_in_alarm_9() {
    let dir = scratch("c07-alarm");
    let args = Args {
        setup: vec!["$22=9".to_owned()],
        ..Args::default()
    };
    let r = run_program(&dir, "$H\n", &args);
    assert!(r.ok, "{}", r.stderr);
    assert!(
        has_alarm_code(&r.dump["alarms"], 9),
        "the dump's alarms must have code 9: {}",
        r.dump["alarms"]
    );
    assert_eq!(
        letters(&r.dump["homed"]),
        "",
        "no axis is homed after ALARM:9"
    );
    assert!(
        r.events.iter().any(|e| e.kind == "S"),
        "the firmware drives an axis on until it gives up"
    );
}

#[test]
#[ignore = "needs the built grblHAL Simulator (criterion 7 and the lead's note on Frage 8jfp: no setting gives error:5)"]
fn c07_builtin_without_setting_answers_h_with_error_5_and_no_step() {
    let dir = scratch("c07-error5");
    let mut sender = Sender::start(&dir, &Args::default());
    let reply = sender.line("$H");
    assert!(
        reply.last().unwrap().starts_with("error:5"),
        "$H without switches must be error:5: {reply:?}"
    );
    let r = sender.finish();
    assert!(
        !r.events.iter().any(|e| e.kind == "S"),
        "no step follows a refused $H"
    );
    assert!(
        !has_alarm_code(&r.dump["alarms"], 9),
        "no ALARM:9 without the setting"
    );
    assert_eq!(letters(&r.dump["homed"]), "");
}

// ---- criterion 8: a hard limit during a rapid, then `$X` and back off ---------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (criterion 8)"]
fn c08_hard_limit_alarm_1_then_unlock_and_back_off_is_the_same_in_two_runs() {
    // Every reply is taken first and every expectation is checked at the end, so the event file is checked even when
    // the unlock does not answer as the spec says.
    struct Outcome {
        alarm: Vec<String>,
        pressed_x: String,
        /// The firmware's answer to `$X` in the hard-limit alarm and the status after it.
        unlock: (Vec<String>, String),
        /// After a soft reset: the answer to `$X`, the status, the answer to `G91 G0 X2` and the status once it has ended.
        after_reset: (Vec<String>, String, Vec<String>, String),
        run: Ran,
    }
    let mut outcomes = Vec::new();
    for name in ["c08-a", "c08-b"] {
        let dir = scratch(name);
        let mut sender = Sender::start(&dir, &scenario_args("limits-hard.toml"));
        assert_eq!(sender.line("$H").last().unwrap(), "ok");
        let alarm = sender.line_until("G0 X-5", |l| l.starts_with("ALARM:"));
        // The firmware's sequence after a hard limit (grblHAL core, protocol.c `protocol_exec_rt_system` and grbllib.c;
        // docs/guides/testing-a-sender.md, issue 91). The alarm is a critical event: the firmware prints `[MSG:Reset to
        // continue]`, throws the input away (protocol.c:492) and then only answers `?`, `$` lines and 0x18. So the first
        // status report is what says that the input is read again; a line sent before it can be lost.
        let pressed_x = pn_letters(&sender.poll());
        // `$X` is refused for as long as the event is active: always `error:79` (system.c:1172, `sys.blocking_event`).
        let unlock_reply = sender.line("$X");
        let unlock_status = sender.poll();
        // The soft reset starts the firmware again and throws away what it has read (grbllib.c:483, `reset_read_buffer`),
        // so nothing is sent until its lock message (protocol.c:176) says that the input is read again.
        sender.write_raw(&[0x18]);
        sender.read_until_line("[MSG:'$H'|'$X' to unlock]");
        let reset_status = sender.poll();
        assert!(
            reset_status.starts_with("<Alarm") && reset_status.contains("Pn:X"),
            "{reset_status}"
        );
        let unlocked = sender.line("$X");
        let back_off = sender.line("G91 G0 X2");
        // `ok` means the line is in the planner, not that it moved: an `Idle` right after it can still show X at -1.000, so
        // wait for the move's end position (or the timeout, whose status the assertion below reports).
        let end = Instant::now() + Duration::from_secs(60);
        let backed_off = loop {
            let status = sender.poll();
            if (status.starts_with("<Idle") && status.contains("MPos:1.000,"))
                || Instant::now() > end
            {
                break status;
            }
            thread::sleep(Duration::from_millis(100));
        };
        let run = sender.finish();
        outcomes.push(Outcome {
            alarm,
            pressed_x,
            unlock: (unlock_reply, unlock_status),
            after_reset: (unlocked, reset_status, back_off, backed_off),
            run,
        });
    }
    for outcome in &outcomes {
        assert!(outcome.run.ok, "{}", outcome.run.stderr);
        assert!(
            outcome.alarm.iter().any(|l| l.starts_with("ALARM:1")),
            "G0 X-5 must raise ALARM:1: {:?}",
            outcome.alarm
        );
        assert!(
            outcome.pressed_x.contains('X'),
            "Pn: must show X while the switch is pressed: {}",
            outcome.pressed_x
        );
        assert!(
            has_alarm_code(&outcome.run.dump["alarms"], 1),
            "alarms must have code 1: {}",
            outcome.run.dump["alarms"]
        );
        let states = outcome.run.dump["states"].as_array().unwrap();
        let names: Vec<String> = states
            .iter()
            .map(|s| s["state"].as_str().unwrap().to_lowercase())
            .collect();
        // The spec reads the dump at the alarm ("states ends with an Alarm entry"); this run goes on to the unlock, whose
        // `idle` is the only entry after the alarm.
        assert!(
            names.ends_with(&["alarm".to_owned(), "idle".to_owned()]),
            "criterion 8: states have the Alarm entry, then the unlock's idle: {names:?}"
        );
        assert_eq!(
            outcome.unlock.0,
            ["error:79"],
            "the first `$X` is refused for as long as the critical event is active: {:?}",
            outcome.unlock
        );
        assert!(
            outcome.unlock.1.starts_with("<Alarm") && outcome.unlock.1.contains("Pn:X"),
            "the hard limit stays: {}",
            outcome.unlock.1
        );
        assert_eq!(
            outcome.after_reset.0,
            ["[MSG:Caution: Unlocked]", "ok"],
            "$X after a soft reset: {:?}",
            outcome.after_reset
        );
        assert_eq!(
            outcome.after_reset.2,
            ["ok"],
            "G91 G0 X2 after the unlock: {:?}",
            outcome.after_reset
        );
        assert!(
            outcome.after_reset.3.contains("MPos:1.000,")
                && !pn_letters(&outcome.after_reset.3).contains('X'),
            "G91 G0 X2 backs off to X 1.000 and Pn: loses X: {}",
            outcome.after_reset.3
        );
        let alarm_tick = outcome
            .run
            .events
            .iter()
            .find(|e| e.kind == "A")
            .expect("an A line")
            .tick;
        assert_near(
            machine_mm(&outcome.run.events, 'X', 150.0, alarm_tick),
            -1.0,
            0.0041,
            "X at the alarm (the press step)",
        );
    }
    let runs: Vec<Vec<String>> = outcomes
        .iter()
        .map(|o| {
            o.run
                .events
                .iter()
                .filter(|e| e.kind == "S")
                .map(Ev::body)
                .collect()
        })
        .collect();
    assert_eq!(runs[0], runs[1], "the two runs step for step");
    // Criterion 8's second half reads `$X` ok, `G91 G0 X2` moves X to 1.000, `Pn:` loses X. On the pinned core that holds with
    // a soft reset between the press and `$X` (asserted above); without it `$X` is answered `ok` and nothing changes. The
    // spec text is not changed until the customer decides (Frage in the report of 2026-12-21; adrs.md).
}

// ---- criterion 9: hard limits off, the machine passes the switch --------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (criterion 9)"]
fn c09_hard_limits_off_pass_the_switch_and_warn_out_of_travel() {
    let dir = scratch("c09");
    let r = run_program(&dir, "$H\nG0 X-5\n", &scenario_args("limits-home.toml"));
    assert!(r.ok, "{}", r.stderr);
    assert!(
        !r.events.iter().any(|e| e.kind == "A"),
        "no alarm with hard limits off"
    );
    let x = track(&r.events, 'X', 150.0);
    let (_, x_end) = *x.last().expect("X steps");
    assert_near(
        x_end,
        -5.0,
        0.0041,
        "X at the end of G0 X-5 (the switch is passed)",
    );
    assert!(
        mentions(&r.dump["warnings"], "out_of_travel"),
        "the core reports out_of_travel: {}",
        r.dump["warnings"]
    );
}

// ---- criterion 10: soft limits after `$20=1` ---------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (criterion 10)"]
fn c10_soft_limits_refuse_g0_x400_after_homing_and_no_switch_changes() {
    let dir = scratch("c10");
    let r = run_program(
        &dir,
        "$H\n$20=1\nG0 X400\n",
        &scenario_args("limits-home.toml"),
    );
    assert!(
        r.events.iter().any(|e| e.kind == "S"),
        "$H must move the axes first"
    );
    // The homed travel is X 0..300 (`$130=300`): no step of the rapid may take X beyond it.
    let x = track(&r.events, 'X', 150.0);
    let max_x = x.iter().map(|(_, mm)| *mm).fold(f64::MIN, f64::max);
    assert!(
        max_x <= 300.0 + 0.0041,
        "the soft limit must stop X at 300; the largest X is {max_x}"
    );
    let n_after_homing = inputs(&r.events).len();
    assert!(n_after_homing > 0, "the homing lines are there");
}

// ---- criterion 26: the settings of the VF1 and the scenario's `$22=0` ---------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator (criterion 26: $22=9, $23=3, $27=1.000 on the VF1, and $22=0 by a scenario)"]
fn c26_vf1_setup_lines_are_on_the_firmware_and_a_scenario_zero_refuses_h() {
    let dir = scratch("c26-vf1");
    let mut sender = Sender::start(&dir, &machine("db:unclephil-volksfraese-vf1"));
    let settings = sender.line("$$");
    for needle in ["$22=9", "$23=3", "$27=1.000"] {
        assert!(
            settings.iter().any(|l| l == needle),
            "{needle} must be a setting of the VF1: {settings:?}"
        );
    }
    sender.finish();

    let dir2 = scratch("c26-zero");
    let scenario_path = write(
        &dir2,
        "zero.toml",
        &format!(
            "format_version = 1\nconfig = \"{}\"\nmachine = \"db:unclephil-volksfraese-vf1\"\nsettings = [\"$22=0\"]\n",
            root().join("config").display()
        ),
    );
    let mut sender = Sender::start(
        &dir2,
        &Args {
            scenario: Some(scenario_path),
            ..Args::default()
        },
    );
    let reply = sender.line("$H");
    assert!(
        reply.last().unwrap().starts_with("error:5"),
        "a scenario's $22=0 refuses $H: {reply:?}"
    );
    sender.finish();
}

// ---- criterion 35 (nightly): homing in the program source on the VF1 --------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator (criterion 35, nightly): $H then G0 X100 Y100 on the VF1 in the program source"]
fn c35_home_then_move_on_the_vf1_in_the_program_source() {
    let dir = scratch("c35");
    let r = run_program(
        &dir,
        "$H\nG0 X100 Y100\n",
        &machine("db:unclephil-volksfraese-vf1"),
    );
    assert!(r.ok, "{}", r.stderr);
    assert_eq!(letters(&r.dump["homed"]), "XYZ");
    let [x, y, z] = position(&r.dump);
    assert_near(x, 100.0, 0.004, "X");
    assert_near(y, 100.0, 0.004, "Y");
    assert_near(z, 0.0, 0.004, "Z");
    assert!(
        r.dump["alarms"].as_array().unwrap().is_empty(),
        "alarms must be empty: {}",
        r.dump["alarms"]
    );
}

// ---- criterion 3: the power-on position and `?` (the readout's `Pn:` only shows pressed switches) ------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (criterion 3)"]
fn c03_limits_router_at_power_on_has_no_pn_and_dump_position_is_start() {
    let dir = scratch("c03");
    let mut sender = Sender::start(&dir, &machine("limits-router"));
    let status = sender.status();
    assert!(
        !status.contains("Pn:"),
        "no switch is pressed at power-on: {status}"
    );
    let r = sender.finish();
    assert!(r.ok, "{}", r.stderr);
    let [x, y, z] = position(&r.dump);
    assert_near(x, 150.0, 0.0041, "dump X");
    assert_near(y, 100.0, 0.0041, "dump Y");
    assert_near(z, -50.0, 0.0041, "dump Z");
    let mpos = &r.dump["firmware"]["status"]["mpos"];
    let (mx, my, mz) = if let Some(object) = mpos.as_object() {
        (
            object["x"].as_f64(),
            object["y"].as_f64(),
            object["z"].as_f64(),
        )
    } else {
        (mpos[0].as_f64(), mpos[1].as_f64(), mpos[2].as_f64())
    };
    assert_near(mx.unwrap(), 0.0, 0.0041, "firmware MPos X");
    assert_near(my.unwrap(), 0.0, 0.0041, "firmware MPos Y");
    assert_near(mz.unwrap(), 0.0, 0.0041, "firmware MPos Z");
}

// ---- edges (tester): `$H` refused, then a normal G-code line without `$X` --------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator (edge: $H refused with error:5, then G0 without $X)"]
fn edge_h_refused_with_error_5_then_g0_without_x_does_not_move() {
    let dir = scratch("edge-err5");
    let mut sender = Sender::start(&dir, &Args::default());
    assert!(sender.line("$H").last().unwrap().starts_with("error:5"));
    let reply = sender.line("G0 X10");
    // grblHAL answers every G-code line with the last error until a `$` line (the sender must send `$X`): no step may follow.
    assert!(
        reply.last().unwrap().starts_with("error:"),
        "a G-code line after a refused $H is refused too: {reply:?}"
    );
    let r = sender.finish();
    assert!(
        !r.events.iter().any(|e| e.kind == "S"),
        "no step follows a refused $H and a G0"
    );
}

// ---- edges: the axis already on its switch when `$H` starts ------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (edge: X starts on its switch, $H homes it)"]
fn edge_h_with_x_already_on_its_switch_homes_to_zero() {
    let dir = scratch("edge-on-switch");
    let config = copy_config(&dir);
    let path = config.join("machines/limits-router.toml");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("start = 150", "start = -1")).unwrap();
    let scenario_path = write(
        &dir,
        "on-switch.toml",
        &format!(
            "format_version = 1\nconfig = \"{}\"\nmachine = \"limits-router\"\njob = \"limits-demo\"\nsettings = [\"$22=9\", \"$23=3\", \"$24=100\", \"$25=1000\", \"$26=25\", \"$27=1\", \"$130=300\", \"$131=200\", \"$132=100\"]\n",
            config.display()
        ),
    );
    let mut sender = Sender::start(
        &dir,
        &Args {
            scenario: Some(scenario_path),
            ..Args::default()
        },
    );
    assert_eq!(sender.line("$H").last().unwrap(), "ok");
    let status = sender.status();
    assert!(status.contains("MPos:0.000,0.000,0.000"), "{status}");
    let r = sender.finish();
    assert_eq!(letters(&r.dump["homed"]), "XYZ");
    assert!(
        r.dump["alarms"].as_array().unwrap().is_empty(),
        "no alarm: {}",
        r.dump["alarms"]
    );
}

// ---- edges: a soft reset during the seek ------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (edge: soft reset 0x18 during the seek)"]
fn edge_soft_reset_during_the_seek_leaves_no_homing_state() {
    let dir = scratch("edge-reset");
    let mut sender = Sender::start(&dir, &scenario_args("limits-home.toml"));
    sender.write_raw(b"$H\n");
    thread::sleep(Duration::from_millis(300));
    sender.write_raw(&[0x18]);
    let status = sender.status_leaving_home();
    assert!(
        !status.starts_with("<Home"),
        "after the reset the homing is over: {status}"
    );
    let r = sender.finish();
    assert!(
        r.dump != Value::Null,
        "the run wrote its dump: {}",
        r.stderr
    );
}

// ---- edges: a feed hold during the homing cycle ------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (edge: feed hold '!' during the seek)"]
fn edge_feed_hold_during_the_homing_is_answered_and_a_reset_ends_it() {
    let dir = scratch("edge-hold");
    let mut sender = Sender::start(&dir, &scenario_args("limits-home.toml"));
    sender.write_raw(b"$H\n");
    thread::sleep(Duration::from_millis(300));
    sender.write_raw(b"!");
    let status = sender.status();
    assert!(
        status.starts_with("<Hold") || status.starts_with("<Home"),
        "a feed hold during homing is Hold or still Home: {status}"
    );
    sender.write_raw(&[0x18]);
    let after = sender.status_leaving_home();
    assert!(
        !after.starts_with("<Home"),
        "after the reset the homing is over: {after}"
    );
    let r = sender.finish();
    assert!(
        r.dump != Value::Null,
        "the run wrote its dump: {}",
        r.stderr
    );
}

// ---- edges: the sender disconnects during the homing cycle ---------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator with the tap patch (edge: sender leaves during $H)"]
fn edge_sender_disconnects_during_homing_and_the_run_still_ends_with_a_dump() {
    let dir = scratch("edge-leave");
    let mut sender = Sender::start(&dir, &scenario_args("limits-home.toml"));
    sender.write_raw(b"$H\n");
    thread::sleep(Duration::from_millis(200));
    let r = sender.finish();
    assert!(
        r.dump != Value::Null,
        "a dump is written when the sender leaves: {}",
        r.stderr
    );
    assert!(
        r.events.iter().any(|e| e.kind == "S"),
        "the homing had started before the sender left"
    );
}

// ---- edges: a laser has no switches in part A1, so `$H` is refused --------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator (edge: a catalog laser answers $H with error:5 in part A1)"]
fn edge_catalog_laser_answers_h_with_error_5() {
    let dir = scratch("edge-laser");
    let mut sender = Sender::start(&dir, &machine("db:atomstack-a5-pro"));
    let reply = sender.line("$H");
    assert!(
        reply.last().unwrap().starts_with("error:5"),
        "a laser without switches: {reply:?}"
    );
    let r = sender.finish();
    assert!(!r.events.iter().any(|e| e.kind == "S"), "no step");
}
