//! Tester's black-box acceptance tests of spec anjs part A2 for `machsim-ctl` (criteria 11, 36, 37, 39 and the edges the
//! tester adds): normally closed contacts, the machine file's `stop_min`/`stop_max` errors, the Volksfräse VF1's shut-off
//! switches in a program source, in a scenario file and on the catalog entry next to it, and the home switches of a catalog
//! laser. They start the binary and read its event file, its dump and its stderr. Those that need the built grblHAL
//! simulator are `#[ignore]` and named by criterion (`--run-ignored only`); the others need no firmware. Written from the
//! specification before the implementation was read; expected values are the spec's and the example files'.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::needless_pass_by_value,
    clippy::similar_names,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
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
const VF1_POWER_CUT: &str = "Power cut: the shut-off switch Y max at Y 911.000";

/// The settings of `tests/fixtures/scenarios/limits-home.toml`, as `--setup` lines.
const HOME_SETTINGS: [&str; 9] = [
    "$22=9", "$23=3", "$24=100", "$25=1000", "$26=25", "$27=1", "$130=300", "$131=200", "$132=100",
];

/// One event line: its tick, its letter and the rest of the line.
#[derive(Debug, Clone)]
struct Ev {
    tick: u64,
    kind: String,
    fields: Vec<String>,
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

/// An empty directory below the target temporary directory, named for the test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tester-anjs-a2-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

/// A copy of the shipped `config` folder below `dir`; returns the copy.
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

/// A copy of `config` with one file edited: `from` must occur exactly once in `relative`.
fn edited_config(dir: &Path, relative: &str, from: &str, to: &str) -> PathBuf {
    let config = copy_config(dir);
    let path = config.join(relative);
    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(
        text.matches(from).count(),
        1,
        "{from:?} must occur once in {relative}"
    );
    fs::write(&path, text.replacen(from, to, 1)).unwrap();
    config
}

/// The options of `machsim-ctl run` that are not its program: the config folder, the machine, `--setup` lines and the speed.
fn args(config: &Path, machine: Option<&str>, setup: &[&str]) -> Vec<String> {
    let mut out = vec!["--config".to_owned(), config.display().to_string()];
    if let Some(name) = machine {
        out.push("--machine".to_owned());
        out.push(name.to_owned());
    }
    for line in setup {
        out.push("--setup".to_owned());
        out.push((*line).to_owned());
    }
    out
}

/// What one run left behind: its exit status, its stderr, its event file and its dump.
struct Ran {
    ok: bool,
    stderr: String,
    events: Vec<Ev>,
    dump: Value,
}

fn read_ran(events: &Path, dump: &Path, output: &Output) -> Ran {
    let dump_text = fs::read_to_string(dump).unwrap_or_default();
    let dump = if dump_text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&dump_text).unwrap()
    };
    Ran {
        ok: output.status.success(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        events: parse(&fs::read_to_string(events).unwrap_or_default()),
        dump,
    }
}

/// `machsim-ctl run` on the program `program`, bounded by `timeout`, with the options `args` (the caller adds the speed).
fn run(dir: &Path, program: &str, args: &[String]) -> Ran {
    let program_path = write(dir, "program.nc", program);
    let events = dir.join("events.txt");
    let dump = dir.join("dump.json");
    let output = Command::new("timeout")
        .arg("900")
        .arg(MACHSIM_CTL)
        .arg("run")
        .arg("--events")
        .arg(&events)
        .arg("--gcode")
        .arg(&program_path)
        .arg("--dump")
        .arg(&dump)
        .args(args)
        .output()
        .unwrap();
    read_ran(&events, &dump, &output)
}

/// The options of a program run that is as fast as the simulator goes and ends when the program is done.
fn fast_args(config: &Path, machine: Option<&str>, setup: &[&str]) -> Vec<String> {
    let mut out = args(config, machine, setup);
    out.extend(["--speed", "0", "--exit-when-idle"].map(str::to_owned));
    out
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

/// A TCP sender of `machsim-ctl run --tcp`: the test writes lines and reads the replies.
struct Sender {
    child: Child,
    stream: TcpStream,
    reader: BufReader<TcpStream>,
    events: PathBuf,
    dump: PathBuf,
}

impl Sender {
    fn start(dir: &Path, options: &[String]) -> Sender {
        let port = free_port();
        let events = dir.join("events.txt");
        let dump = dir.join("dump.json");
        let child = Command::new("timeout")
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
            .args(options)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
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

    /// Sends one line and reads until its reply (`ok`, `error:n` or `ALARM:n`); every line read is returned.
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

    fn write_raw(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).unwrap();
    }

    /// Polls `?` until the machine says `Idle` (the simulator advances with the host's polls).
    fn wait_idle(&mut self) -> String {
        let end = Instant::now() + Duration::from_secs(120);
        loop {
            let status = self.status();
            if status.starts_with("<Idle") || Instant::now() > end {
                return status;
            }
            thread::sleep(Duration::from_millis(200));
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
        read_ran(&events, &dump, &output)
    }
}

/// The `Pn:` letters of a status report, for example `X` for `<Alarm|MPos:...|Pn:X>`.
fn pn_letters(status: &str) -> String {
    status.split("Pn:").nth(1).map_or_else(String::new, |rest| {
        rest.split(['|', '>']).next().unwrap_or("").to_owned()
    })
}

/// The letters of an axis list in the dump (`"XYZ"`, `["X","Y"]`, or nothing), upper case and sorted.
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

/// The text of a JSON string, lower case; empty for anything else.
fn lower(value: &Value) -> String {
    value.as_str().unwrap_or("").to_ascii_lowercase()
}

fn has_alarm_code(dump: &Value, code: i64) -> bool {
    dump["alarms"].as_array().is_some_and(|items| {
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

/// Signed steps of `axis` (X, Y or Z) in all `S` events: a set direction bit is a negative step.
fn net_steps(events: &[Ev], axis: char) -> i64 {
    let bit: u8 = match axis {
        'X' => 1,
        'Y' => 2,
        _ => 4,
    };
    events
        .iter()
        .filter(|e| e.kind == "S")
        .filter_map(|e| {
            let bits: u8 = e.fields[0].parse().ok()?;
            let dirs: u8 = e.fields[1].parse().ok()?;
            (bits & bit != 0).then_some(if dirs & bit != 0 { -1 } else { 1 })
        })
        .sum()
}

/// Whether a dump warning list mentions `needle`.
fn warns(dump: &Value, needle: &str) -> bool {
    serde_json::to_string(&dump["warnings"])
        .unwrap()
        .contains(needle)
}

/// Load on the host: seven busy loops until dropped (they are killed and reaped with the guard).
struct Load(Vec<Child>);

impl Load {
    fn start() -> Load {
        Load(
            (0..7)
                .map(|_| {
                    Command::new("sh")
                        .args(["-c", "while :; do :; done"])
                        .spawn()
                        .unwrap()
                })
                .collect(),
        )
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        for child in &mut self.0 {
            drop(child.kill());
            drop(child.wait());
        }
    }
}

// ---- criterion 11 (binary, no firmware): a normally closed contact needs an axis with a limit ----------------------------

/// The axis X of `limits-router` with its limit removed and `limit_contact = "nc"` kept: no switch, a contact.
#[test]
fn c11_normally_closed_contact_on_an_axis_without_a_limit_fails_naming_the_key() {
    let dir = scratch("c11-nc-no-limit");
    let config = edited_config(
        &dir,
        "machines/limits-router.toml",
        "limit_min = -1\nlimit_contact = \"no\"",
        "limit_contact = \"nc\"",
    );
    let program = "G21\n";
    let output = Command::new("timeout")
        .arg("120")
        .arg(MACHSIM_CTL)
        .arg("run")
        .arg("--events")
        .arg(dir.join("e.txt"))
        .arg("--gcode")
        .arg(write(&dir, "p.nc", program))
        .arg("--config")
        .arg(&config)
        .args(["--machine", "limits-router", "--exit-when-idle"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!output.status.success(), "the file must not load: {stderr}");
    let lines: Vec<&str> = stderr.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 1, "one line is expected: {stderr}");
    assert!(
        lines[0].contains("limit_contact"),
        "the line must name limit_contact: {stderr}"
    );
}

// ---- criterion 36 (binary, no firmware): the VF1 machine file's stop keys -----------------------------------------------

#[test]
fn c36_a_stop_min_as_text_in_the_vf1_file_fails_the_binary_with_one_line() {
    let dir = scratch("c36-stop-text");
    let config = edited_config(
        &dir,
        "machines/volksfraese-vf1.toml",
        "stop_min = -146",
        "stop_min = \"a\"",
    );
    let output = Command::new("timeout")
        .arg("120")
        .arg(MACHSIM_CTL)
        .arg("run")
        .arg("--events")
        .arg(dir.join("e.txt"))
        .arg("--gcode")
        .arg(write(&dir, "p.nc", "G21\n"))
        .arg("--config")
        .arg(&config)
        .args(["--machine", "volksfraese-vf1", "--exit-when-idle"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!output.status.success(), "the file must not load: {stderr}");
    let lines: Vec<&str> = stderr.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 1, "one error line is expected: {stderr}");
    assert!(
        lines[0].contains("stop_min"),
        "the line must name stop_min: {stderr}"
    );
}

// ---- criterion 11 (grblHAL simulator): normally closed X ------------------------------------------------------------------

/// The `?` status of `limits-router` with X normally closed, powered on with `$5` at `five`.
fn power_on_status(name: &str, five: &str) -> String {
    let dir = scratch(name);
    let config = edited_config(
        &dir,
        "machines/limits-router.toml",
        "limit_contact = \"no\"",
        "limit_contact = \"nc\"",
    );
    let options = args(&config, Some("limits-router"), &[five]);
    let mut sender = Sender::start(&dir, &options);
    let status = sender.status();
    drop(sender.finish());
    status
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 11: nc on X, $5=0 shows X in Pn at power-on)"]
fn c11_normally_closed_x_shows_x_in_pn_at_power_on_with_5_0() {
    let status = power_on_status("c11-nc-5-0", "$5=0");
    assert!(
        pn_letters(&status).contains('X'),
        "Pn must show X: {status}"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 11: nc on X, $5=1 shows no X in Pn at power-on)"]
fn c11_normally_closed_x_shows_no_x_in_pn_at_power_on_with_5_1() {
    let status = power_on_status("c11-nc-5-1", "$5=1");
    assert!(
        !pn_letters(&status).contains('X'),
        "Pn must not show X: {status}"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 11: with $5=1 the normally closed machine homes as in criterion 4)"]
fn c11_normally_closed_x_with_5_1_homes_to_zero() {
    let dir = scratch("c11-home");
    let config = edited_config(
        &dir,
        "machines/limits-router.toml",
        "limit_contact = \"no\"",
        "limit_contact = \"nc\"",
    );
    let mut setup: Vec<&str> = HOME_SETTINGS.to_vec();
    setup.push("$5=1");
    let mut sender = Sender::start(&dir, &args(&config, Some("limits-router"), &setup));
    let reply = sender.line("$H");
    assert_eq!(
        reply.last().map(String::as_str),
        Some("ok"),
        "$H must be ok: {reply:?}"
    );
    let status = sender.wait_idle();
    assert!(
        status.contains("MPos:0.000,0.000,0.000"),
        "homed to 0, 0, 0: {status}"
    );
    drop(sender.finish());
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a normally closed X next to a normally open Y and Z: $H homes all three)"]
fn edge_normally_closed_and_normally_open_on_one_machine_home_together() {
    let dir = scratch("edge-nc-no");
    let config = edited_config(
        &dir,
        "machines/limits-router.toml",
        "limit_contact = \"no\"",
        "limit_contact = \"nc\"",
    );
    let mut setup: Vec<&str> = HOME_SETTINGS.to_vec();
    setup.push("$5=1");
    let mut sender = Sender::start(&dir, &args(&config, Some("limits-router"), &setup));
    let reply = sender.line("$H");
    assert_eq!(reply.last().map(String::as_str), Some("ok"), "{reply:?}");
    let status = sender.wait_idle();
    assert!(status.contains("MPos:0.000,0.000,0.000"), "{status}");
    let ran = sender.finish();
    let homed: Vec<&Ev> = ran.events.iter().filter(|e| e.kind == "H").collect();
    assert_eq!(homed.len(), 1, "one H line: {:?}", ran.events);
    assert!(
        homed[0]
            .fields
            .first()
            .is_some_and(|f| f.contains('X') && f.contains('Y') && f.contains('Z'))
    );
}

// ---- criterion 37 (grblHAL simulator): the VF1's rear shut-off switch in a program source ----------------------------

/// The `G0 Y500` run on the VF1 machine file (no `$21`: the firmware raises no alarm) or with `setup`, at `feed` (`G0`, or `G1 F`).
fn vf1_power_cut(name: &str, setup: &[&str], motion: &str) -> Ran {
    let dir = scratch(name);
    let config = root().join("config");
    let program = format!("G21\nG90\n{motion}\n");
    run(
        &dir,
        &program,
        &fast_args(&config, Some("volksfraese-vf1"), setup),
    )
}

fn assert_power_cut_at_911(ran: &Ran) {
    assert!(
        !ran.ok,
        "a power cut ends the run with a non-zero status: {}",
        ran.stderr
    );
    assert!(
        ran.stderr.contains(VF1_POWER_CUT),
        "the reason must be named: {}",
        ran.stderr
    );
    let last_s = ran.events.iter().rfind(|e| e.kind == "S").expect("steps");
    let cut = ran
        .events
        .iter()
        .find(|e| e.kind == "O")
        .expect("an O line for the shut-off switch");
    assert_eq!(cut.fields, ["y", "max"], "{cut:?}");
    assert_eq!(cut.tick, last_s.tick, "O lies at the tick of the last step");
    assert_eq!(
        net_steps(&ran.events, 'Y'),
        114_000,
        "the last step is the one that reaches Y 911.000 (455 mm + 456 mm at 250 steps/mm)"
    );
    assert!(
        ran.events
            .iter()
            .all(|e| e.kind != "S" || e.tick <= cut.tick),
        "no step follows the cut"
    );
    let power_cut = &ran.dump["power_cut"];
    assert_eq!(lower(&power_cut["axis"]), "y", "{}", ran.dump);
    assert_eq!(lower(&power_cut["end"]), "max", "{}", ran.dump);
    assert!(power_cut["time_ns"].is_number(), "{}", ran.dump);
    let at = position(&ran.dump);
    assert!(
        (at[1] - 911.0).abs() <= 0.004,
        "the dump's position stays 911.000: {at:?}"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 37: G0 Y500 on the VF1 file cuts at Y 911 with the reason)"]
fn c37_a_rapid_into_the_rear_switch_cuts_the_motors_at_y_911() {
    let ran = vf1_power_cut("c37-rapid", &[], "G0 Y500");
    assert_power_cut_at_911(&ran);
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a feed move into the rear switch cuts the motors the same way)"]
fn edge_a_feed_move_into_the_rear_switch_cuts_the_motors_at_y_911() {
    let ran = vf1_power_cut("edge-feed", &[], "G1 Y500 F1000");
    assert_power_cut_at_911(&ran);
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 37, two runs, one under load: the same last step)"]
fn c37_two_runs_one_under_load_end_on_the_same_step() {
    let first = vf1_power_cut("c37-twice-a", &[], "G0 Y500");
    let load = Load::start();
    let second = vf1_power_cut("c37-twice-b", &[], "G0 Y500");
    drop(load);
    assert_power_cut_at_911(&first);
    assert_power_cut_at_911(&second);
    let last = |ran: &Ran| {
        ran.events
            .iter()
            .rfind(|e| e.kind == "S")
            .unwrap()
            .fields
            .clone()
    };
    assert_eq!(
        last(&first),
        last(&second),
        "the last S line is the same in both runs"
    );
    assert_eq!(
        first.events.len(),
        second.events.len(),
        "the event files have the same length"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 37 with $21=1: the firmware's own limit alarm 1 and R alarm follow)"]
fn c37_with_21_1_the_firmware_raises_alarm_1_and_the_run_reports_it() {
    let ran = vf1_power_cut("c37-alarm", &["$21=1"], "G0 Y500");
    assert_power_cut_at_911(&ran);
    assert!(
        has_alarm_code(&ran.dump, 1),
        "the dump's alarms must have code 1: {}",
        ran.dump
    );
    assert!(
        ran.events
            .iter()
            .any(|e| e.kind == "R" && e.fields.first().is_some_and(|f| f == "alarm")),
        "an R alarm line is expected"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: the VF1 file in a scenario file: its $21=1 gives the alarm and the cut)"]
fn edge_the_vf1_scenario_file_cuts_and_alarms_like_the_machine_file() {
    let dir = scratch("edge-scenario");
    let text = fs::read_to_string(root().join("config/scenarios/vf1-file-sender.toml")).unwrap();
    let without_sender = text.split("[sender]").next().unwrap().to_owned();
    let absolute = without_sender.replace(
        "config = \"..\"",
        &format!("config = \"{}\"", root().join("config").display()),
    );
    assert_ne!(
        absolute, without_sender,
        "the scenario's config path must be replaced"
    );
    let scenario = write(&dir, "vf1-scenario.toml", &absolute);
    let program_path = write(&dir, "program.nc", "G21\nG90\nG0 Y500\n");
    let output = Command::new("timeout")
        .arg("900")
        .arg(MACHSIM_CTL)
        .arg("run")
        .arg("--events")
        .arg(dir.join("events.txt"))
        .arg("--gcode")
        .arg(&program_path)
        .arg("--dump")
        .arg(dir.join("dump.json"))
        .arg("--scenario")
        .arg(&scenario)
        .arg("--exit-when-idle")
        .output()
        .unwrap();
    let ran = read_ran(&dir.join("events.txt"), &dir.join("dump.json"), &output);
    assert_power_cut_at_911(&ran);
    assert!(
        has_alarm_code(&ran.dump, 1),
        "the scenario's $21=1 gives the alarm: {}",
        ran.dump
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: the catalog VF1 next to the VF1 file has no shut-off switch: G0 Y500 runs on)"]
fn edge_the_catalog_vf1_has_no_shut_off_switch_and_runs_past_y_500_to_500() {
    let dir = scratch("edge-catalog");
    let ran = run(
        &dir,
        "G21\nG90\nG0 Y500\n",
        &fast_args(
            &root().join("config"),
            Some("db:unclephil-volksfraese-vf1"),
            &[],
        ),
    );
    assert!(ran.ok, "the catalog run must finish: {}", ran.stderr);
    assert!(!ran.stderr.contains("Power cut"), "{}", ran.stderr);
    assert!(
        ran.events.iter().all(|e| e.kind != "O"),
        "no O line on the catalog machine"
    );
    assert!(
        ran.dump.get("power_cut").is_none(),
        "no power_cut key: {}",
        ran.dump
    );
    assert_eq!(
        net_steps(&ran.events, 'Y'),
        500 * 250,
        "Y 0 to 500 at 250 steps/mm"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: a shut-off switch pressed while homing cuts the motors and ends the homing)"]
fn edge_a_shut_off_switch_pressed_while_homing_cuts_the_motors() {
    // The Y shut-off switch sits at -0.5 mm, between the start (455) and the travel's low end. A shut-off and a limit may not
    // share an end of an axis, so this copy has no Y home switch: the seek toward the low end presses the shut-off first.
    let dir = scratch("edge-homing");
    let config = edited_config(
        &dir,
        "machines/volksfraese-vf1.toml",
        "limit_min = -1\nstop_max = 911",
        "stop_max = 911\nstop_min = -0.5",
    );
    let setup = [
        "$22=9", "$23=3", "$27=1", "$130=560", "$131=910", "$132=145",
    ];
    let ran = run(
        &dir,
        "$H\n",
        &fast_args(&config, Some("volksfraese-vf1"), &setup),
    );
    assert!(!ran.ok, "the cut ends the run: {}", ran.stderr);
    assert!(
        ran.stderr
            .contains("Power cut: the shut-off switch Y min at Y -0.500"),
        "the reason must name the switch: {}",
        ran.stderr
    );
    assert!(
        ran.events
            .iter()
            .any(|e| e.kind == "O" && e.fields == ["y", "min"]),
        "{:?}",
        ran.events
    );
    assert!(
        ran.events
            .iter()
            .all(|e| e.kind != "H" || e.fields.get(1).map(String::as_str) != Some("1")),
        "the homing must not succeed after the cut: {:?}",
        ran.events
    );
    let last_s = ran.events.iter().rfind(|e| e.kind == "S").unwrap();
    assert!(
        ran.events
            .iter()
            .all(|e| e.kind != "S" || e.tick <= last_s.tick)
    );
}

// ---- criterion 39 (grblHAL simulator): catalog lasers -------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 39: a catalog laser with homing homes X and Y, not Z)"]
fn c39_a_catalog_laser_with_homing_homes_x_and_y_and_not_z() {
    let dir = scratch("c39-laser");
    let ran = run(
        &dir,
        "$H\n",
        &fast_args(&root().join("config"), Some("db:longer-ray5-20w"), &[]),
    );
    assert!(ran.ok, "{}", ran.stderr);
    let homed: Vec<&Ev> = ran.events.iter().filter(|e| e.kind == "H").collect();
    assert_eq!(homed.len(), 1, "one H line: {:?}", ran.events);
    assert_eq!(
        homed[0].fields.first().map(String::as_str),
        Some("XY"),
        "{:?}",
        homed[0]
    );
    assert_eq!(
        homed[0].fields.get(1).map(String::as_str),
        Some("1"),
        "H XY 1: {:?}",
        homed[0]
    );
    assert_eq!(net_steps(&ran.events, 'Z'), 0, "no Z step");
    assert!(!warns(&ran.dump, "homing_without_switch"), "{}", ran.dump);
    let at = position(&ran.dump);
    assert!(
        at[0].abs() <= 0.004 && at[1].abs() <= 0.004,
        "X and Y at 0, 0: {at:?}"
    );
}

#[test]
#[ignore = "needs the built grblHAL simulator (criterion 39: a catalog laser with homing = false has no switch and no homing)"]
fn c39_a_catalog_laser_without_homing_has_no_switch_and_homes_nothing() {
    let dir = scratch("c39-laser-off");
    let ran = run(
        &dir,
        "$H\n",
        &fast_args(&root().join("config"), Some("db:longer-ray5-10w"), &[]),
    );
    assert!(
        ran.events.iter().all(|e| e.kind != "N"),
        "no input lines: {:?}",
        ran.events
    );
    assert!(
        ran.events
            .iter()
            .all(|e| e.kind != "H" || e.fields.first().map(String::as_str) != Some("XY"))
    );
    assert_eq!(letters(&ran.dump["homed"]), "", "{}", ran.dump);
}

#[test]
#[ignore = "needs the built grblHAL simulator (edge: after the cut a soft reset, $X and a move give no further step)"]
fn edge_after_the_cut_a_soft_reset_and_a_move_give_no_further_step() {
    let dir = scratch("edge-reset");
    let mut sender = Sender::start(
        &dir,
        &args(&root().join("config"), Some("volksfraese-vf1"), &["$21=1"]),
    );
    sender.write_raw(b"G21\nG90\nG0 Y500\n");
    let end = Instant::now() + Duration::from_secs(120);
    loop {
        let status = sender.status();
        if status.starts_with("<Alarm") || Instant::now() > end {
            break;
        }
    }
    sender.stream.write_all(&[0x18]).unwrap();
    thread::sleep(Duration::from_secs(1));
    sender.write_raw(b"$X\nG91 G0 Y-5\n");
    thread::sleep(Duration::from_secs(2));
    drop(sender.status());
    let ran = sender.finish();
    let cut = ran
        .events
        .iter()
        .find(|e| e.kind == "O")
        .expect("the cut is recorded");
    assert_eq!(cut.fields, ["y", "max"], "{cut:?}");
    assert!(
        ran.events
            .iter()
            .all(|e| e.kind != "S" || e.tick <= cut.tick),
        "no step after the cut, reset or not"
    );
    assert_eq!(
        net_steps(&ran.events, 'Y'),
        114_000,
        "the machine stays at Y 911"
    );
}
