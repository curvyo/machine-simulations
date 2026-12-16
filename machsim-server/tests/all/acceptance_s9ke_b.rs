//! Black-box acceptance tests of spec s9ke part B (criteria 13 to 23) and edge tests of the idle server: a `machsim-server`
//! started without a run, driven by `Open`, `Configure`, `SetJob` and friends over its socket as JSON lines. Written from
//! the spec before the implementation was read. The helpers here are shared with `acceptance_2vw2_b.rs`.

use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::support::{fixture, root, scratch, stand_in};
use super::tester_2vw2_support::{Stream, of_type};
use crate::reap;

/// The recording of the shipped examples used by most runs here.
pub const LINES: &str = "3axis-lines.events.txt.gz";

/// How long one answer may take; the firmware tests start real processes, so this is generous.
const WAIT: Duration = Duration::from_secs(30);

/// A copy of the repository's `config` folder below `dir`, which the server may write into.
pub fn config_copy(dir: &Path) -> PathBuf {
    let config = dir.join("config");
    let status = Command::new("cp")
        .arg("-r")
        .arg(root().join("config"))
        .arg(&config)
        .status()
        .unwrap();
    assert!(status.success(), "copying config failed");
    config
}

/// The direct children of `pid` (the firmware of a live run), read from the kernel.
pub fn children_of(pid: u32) -> Vec<u32> {
    let mut out = Vec::new();
    let Ok(tasks) = fs::read_dir(format!("/proc/{pid}/task")) else {
        return out;
    };
    for task in tasks.flatten() {
        out.extend(
            fs::read_to_string(task.path().join("children"))
                .unwrap_or_default()
                .split_whitespace()
                .filter_map(|word| word.parse::<u32>().ok()),
        );
    }
    out
}

/// A `machsim-server` process with the given flags, its config a copy, its firmware the grblHAL stand-in (strict feed),
/// killed and reaped when dropped.
pub struct Idle {
    pub child: Child,
    pub dir: PathBuf,
    pub socket: PathBuf,
}

impl Idle {
    /// Starts `machsim-server` with `flags` (none: the idle server) in the scratch folder `name` (at most 27 bytes).
    pub fn start(name: &str, flags: &[&str]) -> Idle {
        let dir = scratch(name);
        let config = config_copy(&dir);
        Idle::spawn(&dir, &config, flags)
    }

    /// Starts `machsim-server` with `flags`, `--config config` set to `config`, in `dir`.
    pub fn spawn(dir: &Path, config: &Path, flags: &[&str]) -> Idle {
        let socket = dir.join("s.sock");
        let child = Command::new(env!("CARGO_BIN_EXE_machsim-server"))
            .arg("--config")
            .arg(config)
            .arg("--firmware")
            .arg(stand_in())
            .args(flags)
            .arg("--socket")
            .arg(&socket)
            .env("STAND_IN_STRICT_FEED", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(dir.join("stderr.txt")).unwrap())
            .spawn()
            .unwrap();
        Idle {
            child,
            dir: dir.to_path_buf(),
            socket,
        }
    }

    pub fn stream(&self) -> Stream {
        Stream::connect(&self.socket)
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn children(&self) -> Vec<u32> {
        children_of(self.pid())
    }

    pub fn stderr(&self) -> String {
        fs::read_to_string(self.dir.join("stderr.txt")).unwrap_or_default()
    }

    /// True while the server process runs.
    pub fn alive(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    /// The exit status once the server has ended, or `None` after `wait`.
    pub fn exit_within(&mut self, wait: Duration) -> Option<ExitStatus> {
        let end = Instant::now() + wait;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return Some(status);
            }
            if Instant::now() > end {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Idle {
    fn drop(&mut self) {
        reap::stop_tree(&mut self.child, Duration::from_secs(10));
    }
}

/// Reads `Hello` and then the `Catalog` that follows it, as every client does.
pub fn connect_hello(s: &mut Stream) -> Value {
    let hello = s.hello();
    s.of("Catalog", WAIT).expect("no Catalog after Hello");
    hello
}

/// The first message of type `t`, or a test failure.
pub fn expect_msg(s: &mut Stream, t: &str) -> Value {
    s.of(t, WAIT)
        .unwrap_or_else(|| panic!("no {t} message from the server"))
}

/// The first answer that is a `Hello` or an `Error`, or a test failure.
pub fn hello_or_error(s: &mut Stream) -> Value {
    s.find(WAIT, |v| v["t"] == "Hello" || v["t"] == "Error")
        .expect("neither Hello nor Error answered")
}

/// Sends one message given as JSON.
pub fn send(s: &mut Stream, message: &Value) {
    s.send_raw(&message.to_string());
}

/// The messages from the current point to the first `State` (inclusive): the setup of a recorded run, paused at 0.
pub fn to_state(s: &mut Stream) -> Vec<Value> {
    let messages = s.until(WAIT, |v| v["t"] == "State");
    assert!(
        messages.iter().any(|v| v["t"] == "State"),
        "no State within 30 s: {messages:?}"
    );
    messages
}

/// The first `n` `Position` messages after maximum speed and `Play`.
pub fn play_positions(s: &mut Stream, n: usize) -> Vec<Value> {
    send(s, &json!({"t": "Speed", "factor": "max"}));
    send(s, &json!({"t": "Play"}));
    let mut out = Vec::new();
    while out.len() < n {
        let v = s
            .next(WAIT)
            .expect("no message within 30 s while the run plays");
        if v["t"] == "Position" && v["at_ns"] != 0 {
            out.push(v);
        }
    }
    out
}

/// What a run of `--machine atc-router --events config/programs/3axis-lines.events.txt.gz` sends: its setup messages
/// (from `Hello` to the first `State`, Catalog left out) and the positions at maximum speed.
pub struct Trace {
    pub setup: Vec<Value>,
    pub positions: Vec<Value>,
}

/// The [`Trace`] of the reference server (a server started with the run's flags), a fresh one named `name`.
pub fn reference_trace(name: &str, n: usize) -> Trace {
    let events = root().join("config/programs").join(LINES);
    let server = Idle::start(
        name,
        &[
            "--machine",
            "atc-router",
            "--events",
            events.to_str().unwrap(),
        ],
    );
    let mut s = server.stream();
    let hello = s.hello();
    let mut setup = vec![hello];
    // Catalog follows Hello on every connection; the setup messages are those of the run.
    setup.extend(to_state(&mut s).into_iter().filter(|v| v["t"] != "Catalog"));
    let positions = play_positions(&mut s, n);
    Trace { setup, positions }
}

/// The `Open` of the recording `LINES` on `atc-router`, as JSON.
pub fn open_atc() -> Value {
    json!({"t": "Open", "machine": "atc-router", "recording": LINES})
}

/// Writes `text` to a file of the copied config folder, creating folders.
pub fn write_config_file(config: &Path, rel: &str, text: &str) -> PathBuf {
    let path = config.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 13: the idle server.

/// Criterion 13: `--config` without a run binds the socket, Hello has source none, run null and no controls, then the
/// `Catalog`; Play, Seek and Start answer `Error unsupported`; `Configure`, `SetJob` and `SaveJob` work without a run restart.
#[test]
fn c13_idle_server_hello_catalog_and_unsupported_run_messages() {
    let idle = Idle::start("s9b-c13", &[]);
    let mut s = idle.stream();
    let hello = s.hello();
    assert_eq!(hello["t"], "Hello");
    assert_eq!(hello["source"], "none", "{hello}");
    assert!(hello["run"].is_null(), "run must be null: {hello}");
    assert_eq!(hello["controls"], json!([]), "controls must be empty");
    assert!(hello["controllers"].is_array(), "controllers: {hello}");
    assert!(hello["programs"].is_object(), "programs: {hello}");
    let catalog = expect_msg(&mut s, "Catalog");
    assert_eq!(catalog["entries"].as_array().unwrap().len(), 23);

    for message in [
        json!({"t": "Play"}),
        json!({"t": "Seek", "at_ns": 0}),
        json!({"t": "Start"}),
    ] {
        send(&mut s, &message);
        let error = expect_msg(&mut s, "Error");
        assert_eq!(error["code"], "unsupported", "{message} answered {error}");
    }

    send(&mut s, &json!({"t": "Configure", "machine": "atc-router"}));
    let answer = hello_or_error(&mut s);
    assert_eq!(
        answer["t"], "Hello",
        "Configure on an idle server: {answer}"
    );
    assert_eq!(answer["config"]["machine"], "atc-router");
    assert!(answer["run"].is_null(), "Configure must not start a run");

    send(
        &mut s,
        &json!({"t": "SetJob", "job": {"anchor": "front-left"}}),
    );
    let answer = hello_or_error(&mut s);
    assert_eq!(answer["t"], "Hello", "SetJob on an idle server: {answer}");
    assert_eq!(answer["job"]["dirty"], true);
    assert_eq!(answer["job"]["values"]["anchor"], "front-left");

    send(&mut s, &json!({"t": "SaveJob", "name": "s9b-c13"}));
    assert!(
        s.find(Duration::from_secs(2), |v| v["t"] == "Error")
            .is_none(),
        "SaveJob on an idle server answered an Error"
    );
    assert!(
        idle.dir.join("config/jobs/s9b-c13.toml").exists(),
        "SaveJob did not write config/jobs/s9b-c13.toml"
    );
}

/// Criterion 14 (format number as the scope of the spec says: 9, see the spec's dated note): the Hello of the idle
/// server carries the stream format of this build. The byte comparison with format 7 needs format 7 golden bytes, which
/// the repository does not hold; that part is reported as not covered.
#[test]
fn c14_hello_of_the_idle_server_is_format_10() {
    let idle = Idle::start("s9b-c14", &[]);
    let hello = idle.stream().hello();
    assert_eq!(hello["format_version"], 10, "{hello}");
}

/// Criterion 15 (the part a built lookup shows): each controller of `Hello.controllers` has the pace and the setup flag the
/// spec gives: grblhal `free` and setup true, linuxcnc `real_time_only`, fluidnc and g2core `fast_only`, setup false.
#[test]
fn c15_controllers_pace_and_setup_values() {
    let idle = Idle::start("s9b-c15", &[]);
    let hello = idle.stream().hello();
    let controllers = hello["controllers"]
        .as_array()
        .expect("controllers")
        .clone();
    let names: Vec<&str> = controllers
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["grblhal", "linuxcnc", "fluidnc", "g2core"]);
    for (name, pace, setup) in [
        ("grblhal", "free", true),
        ("linuxcnc", "real_time_only", false),
        ("fluidnc", "fast_only", false),
        ("g2core", "fast_only", false),
    ] {
        let controller = controllers.iter().find(|c| c["name"] == name).unwrap();
        assert_eq!(controller["pace"], pace, "{name}: {controller}");
        assert_eq!(controller["setup"], setup, "{name}: {controller}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 16: the programs folder.

/// Criterion 16: the shipped `config/programs/` lists the three G-code files and two recordings, sorted.
#[test]
fn c16_programs_lists_the_shipped_examples_sorted() {
    let idle = Idle::start("s9b-c16", &[]);
    let hello = idle.stream().hello();
    assert_eq!(
        hello["programs"]["gcode"],
        json!(["grblhal-3axis.nc", "m0-change.nc", "plate-at-job.nc"])
    );
    assert_eq!(
        hello["programs"]["recordings"],
        json!(["3axis-fast-a.events.txt.gz", "3axis-lines.events.txt.gz"])
    );
}

/// Criterion 16: a file in a subfolder and a `notes.txt` are not listed.
#[test]
fn c16_subfolders_and_other_files_are_not_listed() {
    let dir = scratch("s9b-c16b");
    let config = config_copy(&dir);
    write_config_file(&config, "programs/sub/extra.nc", "G21\n");
    write_config_file(&config, "programs/notes.txt", "hello\n");
    let idle = Idle::spawn(&dir, &config, &[]);
    let hello = idle.stream().hello();
    assert_eq!(
        hello["programs"]["gcode"],
        json!(["grblhal-3axis.nc", "m0-change.nc", "plate-at-job.nc"]),
        "{hello}"
    );
    assert_eq!(
        hello["programs"]["recordings"],
        json!(["3axis-fast-a.events.txt.gz", "3axis-lines.events.txt.gz"])
    );
}

/// Criterion 16 with the edge "no config folder": both lists are empty, the server starts and sends Catalog.
#[test]
fn c16_without_a_config_folder_both_lists_are_empty_and_nothing_fails() {
    let dir = scratch("s9b-c16c");
    let missing = dir.join("no-config-here");
    let idle = Idle::spawn(&dir, &missing, &[]);
    let mut s = idle.stream();
    let hello = s.hello();
    assert_eq!(hello["programs"]["gcode"], json!([]), "{hello}");
    assert_eq!(hello["programs"]["recordings"], json!([]));
    expect_msg(&mut s, "Catalog");
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 17: a recorded Open is the same as a started recorded server.

/// Criterion 17: `Open` of a recording on an idle server gives the messages of a server started with the same machine and
/// recording: Hello (source recorded, run.recording as given, config.machine atc-router), Reset, the grid, State paused at
/// 0, and then the same positions at maximum speed.
#[test]
fn c17_open_of_a_recording_gives_the_messages_of_a_started_recorded_server() {
    let reference = reference_trace("s9b-r17", 60);

    let idle = Idle::start("s9b-c17", &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    send(&mut s, &open_atc());
    let setup = to_state(&mut s);

    // The started server names the recording by its path; Open names it as given (the spec: run.recording as given).
    let mut reference_setup = reference.setup.clone();
    reference_setup[0]["run"]["recording"] = json!(LINES);
    let first = &setup[0];
    assert_eq!(first["t"], "Hello", "{first}");
    assert_eq!(first["source"], "recorded");
    assert_eq!(first["run"]["recording"], LINES);
    assert_eq!(first["config"]["machine"], "atc-router");

    assert_eq!(setup.len(), reference_setup.len(), "setup lengths differ");
    for (index, (got, want)) in setup.iter().zip(reference_setup.iter()).enumerate() {
        assert_eq!(
            got, want,
            "setup message {index} differs from a started recorded server"
        );
    }
    let positions = play_positions(&mut s, 60);
    assert_eq!(positions, reference.positions, "the positions differ");
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 18: a live Open waits for Start.

/// Criterion 18: `Open` of a live setup on an idle server: Hello has source live, run.controller grblhal, run.pace
/// `real_time`; `LiveState setup` follows; no firmware runs until Start; Start runs it.
#[test]
fn c18_live_open_runs_no_firmware_until_start() {
    let idle = Idle::start("s9b-c18", &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    send(
        &mut s,
        &json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "program": "plate-at-job.nc", "job": "probe-demo"}),
    );
    let hello = s.find(WAIT, |v| v["t"] == "Hello").expect("no Hello");
    assert_eq!(hello["source"], "live", "{hello}");
    assert_eq!(hello["run"]["controller"], "grblhal");
    assert_eq!(hello["run"]["pace"], "real_time");
    let state = s
        .find(WAIT, |v| v["t"] == "LiveState")
        .expect("no LiveState after Hello");
    assert_eq!(state["state"], "setup", "{state}");
    assert!(
        idle.children().is_empty(),
        "a firmware runs before Start: {:?}",
        idle.children()
    );

    send(&mut s, &json!({"t": "Start"}));
    let running = s
        .find(WAIT, |v| v["t"] == "LiveState")
        .expect("no LiveState after Start");
    assert_eq!(running["state"], "running", "{running}");
    assert!(!idle.children().is_empty(), "no firmware child after Start");
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 19: every refused Open answers one Error open and changes nothing.

/// The refused `Open`s of criterion 19 (plus the edges), each with the words the `Error` text must name.
fn refused_opens() -> Vec<(&'static str, Value, &'static [&'static str])> {
    vec![
        (
            "unknown machine",
            json!({"t": "Open", "machine": "nope", "recording": LINES}),
            &["machine"],
        ),
        (
            "unknown db id",
            json!({"t": "Open", "machine": "db:nothing-here", "recording": LINES}),
            &["machine"],
        ),
        (
            "laser entry before qrdr",
            json!({"t": "Open", "machine": "db:xtool-d1-pro", "recording": LINES}),
            &["machine", "laser"],
        ),
        (
            "missing program",
            json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "program": "nope.nc"}),
            &["program"],
        ),
        (
            "program and recording",
            json!({"t": "Open", "machine": "atc-router", "controller": "grblhal", "program": "plate-at-job.nc", "recording": LINES}),
            &["program", "recording"],
        ),
        (
            "neither program nor recording",
            json!({"t": "Open", "machine": "atc-router"}),
            &["program", "recording"],
        ),
        (
            "program without controller",
            json!({"t": "Open", "machine": "probe-router", "program": "plate-at-job.nc"}),
            &["controller"],
        ),
        (
            "controller with recording",
            json!({"t": "Open", "machine": "atc-router", "controller": "grblhal", "recording": LINES}),
            &["controller"],
        ),
        (
            "fluidnc with probe-router",
            json!({"t": "Open", "machine": "probe-router", "controller": "fluidnc", "program": "plate-at-job.nc"}),
            &["controller", "fluidnc"],
        ),
        (
            "relative path outside programs",
            json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "program": "../plate-at-job.nc"}),
            &["program"],
        ),
    ]
}

/// Criterion 19: each refusal is one `Error` with code `open` that names the field, no Hello follows, and the run before
/// is unchanged: the next Play gives the same positions as the run before would.
#[test]
fn c19_each_refused_open_is_one_error_and_the_run_before_is_unchanged() {
    let reference = reference_trace("s9b-r19", 40);
    for (index, (label, bad, fields)) in refused_opens().into_iter().enumerate() {
        let idle = Idle::start(&format!("s9b-c19-{index}"), &[]);
        let mut s = idle.stream();
        connect_hello(&mut s);
        send(&mut s, &open_atc());
        to_state(&mut s);

        send(&mut s, &bad);
        let answer = hello_or_error(&mut s);
        assert_eq!(answer["t"], "Error", "{label}: {bad} answered {answer}");
        assert_eq!(answer["code"], "open", "{label}: {answer}");
        let text = answer["text"].as_str().unwrap_or_default().to_lowercase();
        assert!(
            fields.iter().any(|f| text.contains(f)),
            "{label}: the Error text names none of {fields:?}: {answer}"
        );
        assert!(
            of_type(&s.collect(Duration::from_secs(1)), "Hello").is_empty(),
            "{label}: a Hello followed the refused Open"
        );
        let positions = play_positions(&mut s, 40);
        assert_eq!(
            positions, reference.positions,
            "{label}: the run before changed"
        );
    }
}

/// Criterion 19 edge: a program file that is missing on disk (not only unknown) is refused with `Error open` too, and the
/// server stays up for the next Open.
#[test]
fn c19_unreadable_program_is_refused_and_the_server_stays_up() {
    let dir = scratch("s9b-c19u");
    let config = config_copy(&dir);
    let locked = write_config_file(&config, "programs/locked.nc", "G21\nG0 X1\n");
    fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let mut idle = Idle::spawn(&dir, &config, &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    send(
        &mut s,
        &json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "program": "locked.nc"}),
    );
    let answer = hello_or_error(&mut s);
    assert_eq!(
        answer["t"], "Error",
        "an unreadable program was accepted: {answer}"
    );
    assert_eq!(answer["code"], "open");
    assert!(idle.alive(), "the server stopped on an unreadable program");
    send(&mut s, &open_atc());
    let hello = s
        .find(WAIT, |v| v["t"] == "Hello")
        .expect("no Hello for the next Open");
    assert_eq!(hello["config"]["machine"], "atc-router");
}

/// Edge: a recording of another format (a G-code file, a file that is not gzip under a `.gz` name) is refused with
/// `Error open`, and the server stays up.
#[test]
fn c19_recording_of_another_format_is_refused() {
    let dir = scratch("s9b-c19f");
    let config = config_copy(&dir);
    write_config_file(
        &config,
        "programs/broken.events.txt.gz",
        "this is not gzip\n",
    );
    let idle = Idle::spawn(&dir, &config, &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    for bad in [
        json!({"t": "Open", "machine": "atc-router", "recording": "m0-change.nc"}),
        json!({"t": "Open", "machine": "atc-router", "recording": "broken.events.txt.gz"}),
    ] {
        send(&mut s, &bad);
        let answer = hello_or_error(&mut s);
        assert_eq!(answer["t"], "Error", "{bad} was accepted: {answer}");
        assert_eq!(answer["code"], "open", "{answer}");
    }
    send(&mut s, &open_atc());
    let hello = s
        .find(WAIT, |v| v["t"] == "Hello")
        .expect("no Hello after the refusals");
    assert_eq!(hello["run"]["recording"], LINES);
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 20: running refuses, a setup or ended run is replaced.

/// Criterion 20: a live run that runs answers `Error running` with "stop the run"; after Stop (ended) a valid Open
/// replaces the run, its firmware is gone within 5 s and the new Hello follows.
#[test]
fn c20_open_during_a_running_live_run_is_refused_then_ended_run_is_replaced() {
    let idle = Idle::start("s9b-c20", &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    send(
        &mut s,
        &json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "program": "plate-at-job.nc", "job": "probe-demo"}),
    );
    s.find(WAIT, |v| v["t"] == "LiveState" && v["state"] == "setup")
        .expect("no LiveState setup");
    send(&mut s, &json!({"t": "Start"}));
    s.find(WAIT, |v| v["t"] == "LiveState" && v["state"] == "running")
        .expect("no LiveState running");
    let old = idle.children();
    assert!(!old.is_empty(), "no firmware after Start");

    send(
        &mut s,
        &json!({"t": "Open", "machine": "hobby-router", "controller": "grblhal", "program": "grblhal-3axis.nc"}),
    );
    let refused = hello_or_error(&mut s);
    assert_eq!(refused["t"], "Error", "{refused}");
    assert_eq!(refused["code"], "running", "{refused}");
    assert!(
        refused["text"]
            .as_str()
            .unwrap_or("")
            .contains("stop the run"),
        "the text does not say 'stop the run': {refused}"
    );
    assert!(
        of_type(&s.collect(Duration::from_secs(1)), "Hello").is_empty(),
        "a Hello followed the refused Open of a running run"
    );

    send(&mut s, &json!({"t": "Stop"}));
    s.find(WAIT, |v| v["t"] == "LiveState" && v["state"] == "ended")
        .expect("no LiveState ended after Stop");
    send(
        &mut s,
        &json!({"t": "Open", "machine": "hobby-router", "controller": "grblhal", "program": "grblhal-3axis.nc"}),
    );
    let hello = s
        .find(WAIT, |v| v["t"] == "Hello")
        .expect("no Hello after Open of an ended run");
    assert_eq!(hello["config"]["machine"], "hobby-router", "{hello}");
    let end = Instant::now() + Duration::from_secs(5);
    while old
        .iter()
        .any(|pid| Path::new(&format!("/proc/{pid}")).exists())
    {
        assert!(
            Instant::now() < end,
            "the old firmware {old:?} still runs 5 s after the Open"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 21: an idle server survives a failed run.

/// Criterion 21: a run opened on an idle server whose firmware exits early (`dies-late.nc`) sends its Error, then Hello
/// with source none, and the server process keeps running.
#[test]
fn c21_idle_server_survives_a_failed_run_and_says_so() {
    let mut idle = Idle::start("s9b-c21", &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    let dies = fixture("dies-late.nc");
    send(
        &mut s,
        &json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "program": dies.to_str().unwrap()}),
    );
    s.find(WAIT, |v| v["t"] == "Hello" && v["source"] == "live")
        .expect("no live Hello for the dies-late run");
    send(&mut s, &json!({"t": "Start"}));
    let messages = s.until(Duration::from_secs(60), |v| {
        v["t"] == "Hello" && v["source"] == "none"
    });
    assert!(
        !of_type(&messages, "Error").is_empty(),
        "the failed run sent no Error: {messages:?}"
    );
    assert!(idle.alive(), "the idle server exited after its run failed");
    assert!(
        idle.exit_within(Duration::from_secs(3)).is_none(),
        "the idle server exited within 3 s after its run failed"
    );
}

/// Criterion 21, the other half: a server started with `--live` exits as today when its live run fails.
#[test]
fn c21_live_server_still_exits_when_its_run_fails() {
    let dir = scratch("s9b-c21l");
    let config = config_copy(&dir);
    let dies = fixture("dies-late.nc");
    let mut idle = Idle::spawn(
        &dir,
        &config,
        &["--live", "--gcode", dies.to_str().unwrap()],
    );
    let mut s = idle.stream();
    connect_hello(&mut s);
    send(&mut s, &json!({"t": "Start"}));
    let status = idle
        .exit_within(Duration::from_secs(60))
        .expect("the --live server did not exit when its run failed");
    assert!(!status.success(), "exit status {status}");
    assert!(
        idle.stderr().contains("firmware exited early"),
        "stderr: {}",
        idle.stderr()
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 22: the job on Open.

/// Criterion 22: an `Open` without job after `SetJob` made the job dirty carries the edited values; an `Open` with a job
/// loads that job.
#[test]
fn c22_open_without_job_keeps_the_dirty_job_and_open_with_job_loads_it() {
    let idle = Idle::start("s9b-c22", &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    send(&mut s, &open_atc());
    to_state(&mut s);
    send(
        &mut s,
        &json!({"t": "SetJob", "job": {"anchor": "front-left"}}),
    );
    let edited = hello_or_error(&mut s);
    assert_eq!(edited["t"], "Hello", "{edited}");

    send(
        &mut s,
        &json!({"t": "Open", "machine": "hobby-router", "recording": LINES}),
    );
    let hello = s.find(WAIT, |v| v["t"] == "Hello").expect("no Hello");
    assert_eq!(hello["config"]["machine"], "hobby-router");
    assert_eq!(hello["job"]["dirty"], true, "{hello}");
    assert_eq!(hello["job"]["values"]["anchor"], "front-left", "{hello}");

    send(
        &mut s,
        &json!({"t": "Open", "machine": "hobby-router", "recording": LINES, "job": "pine-sign"}),
    );
    let loaded = s
        .find(WAIT, |v| v["t"] == "Hello")
        .expect("no Hello for Open with job");
    assert_eq!(loaded["job"]["name"], "pine-sign", "{loaded}");
    assert_eq!(loaded["job"]["dirty"], false);
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 23: a catalog machine.

/// Criterion 23: `Open` of `db:sienci-longmill-mk2-30x30` gives config.machine with that id and the travel of 95sn
/// criterion 4 (X 0..810, Y 0..855, Z -120..0).
#[test]
fn c23_catalog_machine_open_gives_its_id_and_its_travel() {
    let idle = Idle::start("s9b-c23", &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    send(
        &mut s,
        &json!({"t": "Open", "machine": "db:sienci-longmill-mk2-30x30", "recording": LINES}),
    );
    let hello = hello_or_error(&mut s);
    assert_eq!(hello["t"], "Hello", "{hello}");
    assert_eq!(hello["config"]["machine"], "db:sienci-longmill-mk2-30x30");
    let axes = hello["machine"]["axes"].as_array().expect("axes");
    assert_eq!(axes[0]["min"], 0.0);
    assert_eq!(axes[0]["max"], 810.0);
    assert_eq!(axes[1]["min"], 0.0);
    assert_eq!(axes[1]["max"], 855.0);
    assert_eq!(axes[2]["min"], -120.0);
    assert_eq!(axes[2]["max"], 0.0);
}

// ---------------------------------------------------------------------------------------------------------------------
// Edge tests (beyond the criteria), listed in the tester's brief.

/// Edge: every CNC entry of the catalog opens as a recording with its id (its travel present); every laser entry is
/// refused with `Error open`; a catalog CNC machine given a program without a controller is refused.
#[test]
fn edge_every_catalog_entry_opens_or_is_refused_without_a_crash() {
    let idle = Idle::start("s9b-edge-cat", &[]);
    let mut s = idle.stream();
    let _ = s.hello();
    let catalog = expect_msg(&mut s, "Catalog");
    let entries = catalog["entries"].as_array().unwrap().clone();
    assert_eq!(entries.len(), 23);
    for entry in entries {
        let id = entry["id"].as_str().unwrap().to_owned();
        let kind = entry["kind"].as_str().unwrap().to_owned();
        if kind == "laser" {
            send(
                &mut s,
                &json!({"t": "Open", "machine": id, "recording": LINES}),
            );
            let answer = hello_or_error(&mut s);
            assert_eq!(answer["t"], "Error", "laser {id} was accepted: {answer}");
            assert_eq!(answer["code"], "open");
            continue;
        }
        send(
            &mut s,
            &json!({"t": "Open", "machine": id, "recording": LINES}),
        );
        let answer = hello_or_error(&mut s);
        assert_eq!(answer["t"], "Hello", "cnc {id}: {answer}");
        assert_eq!(answer["config"]["machine"], id);
        let axes = answer["machine"]["axes"].as_array().expect("axes");
        assert_eq!(axes.len(), 3, "cnc {id} has no three axes: {answer}");

        send(
            &mut s,
            &json!({"t": "Open", "machine": id, "program": "plate-at-job.nc"}),
        );
        let refused = hello_or_error(&mut s);
        assert_eq!(
            refused["t"], "Error",
            "cnc {id} with a program and no controller: {refused}"
        );
        assert_eq!(refused["code"], "open");
    }
}

/// Edge: a job name that the machine does not have is refused with an Error (open or config) that names it, and the
/// server accepts the next valid Open.
#[test]
fn edge_unknown_job_is_refused_and_the_server_stays_up() {
    let idle = Idle::start("s9b-edge-job", &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    send(
        &mut s,
        &json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "program": "plate-at-job.nc", "job": "nope"}),
    );
    let answer = hello_or_error(&mut s);
    assert_eq!(
        answer["t"], "Error",
        "an unknown job was accepted: {answer}"
    );
    assert!(
        answer["code"] == "open" || answer["code"] == "config",
        "{answer}"
    );
    assert!(
        answer["text"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("nope"),
        "the text does not name the job: {answer}"
    );
    send(&mut s, &open_atc());
    let hello = s
        .find(WAIT, |v| v["t"] == "Hello")
        .expect("no Hello after the refusal");
    assert_eq!(hello["config"]["machine"], "atc-router");
}

/// Edge: two Opens sent back to back on a recorded setup: both are answered in order, no Error appears, and the second
/// setup is the one the server runs.
#[test]
fn edge_open_twice_quickly_runs_the_second_setup() {
    let idle = Idle::start("s9b-edge-2x", &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    send(&mut s, &open_atc());
    send(
        &mut s,
        &json!({"t": "Open", "machine": "hobby-router", "recording": LINES}),
    );
    let messages = s.until(WAIT, |v| {
        v["t"] == "Hello" && v["config"]["machine"] == "hobby-router"
    });
    assert!(
        of_type(&messages, "Error").is_empty(),
        "an Error between two valid Opens: {messages:?}"
    );
    assert!(idle.children().is_empty(), "a recording starts a process");
}

/// Edge: two live Opens back to back leave one firmware process after Start, not two.
#[test]
fn edge_two_live_opens_quickly_leave_one_firmware() {
    let idle = Idle::start("s9b-edge-2l", &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    let first = json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "program": "plate-at-job.nc", "job": "probe-demo"});
    let second = json!({"t": "Open", "machine": "hobby-router", "controller": "grblhal", "program": "grblhal-3axis.nc"});
    send(&mut s, &first);
    send(&mut s, &second);
    let messages = s.until(WAIT, |v| {
        v["t"] == "Hello" && v["config"]["machine"] == "hobby-router"
    });
    assert!(
        of_type(&messages, "Error").is_empty(),
        "an Error between two valid Opens: {messages:?}"
    );
    s.find(WAIT, |v| v["t"] == "LiveState" && v["state"] == "setup")
        .expect("no LiveState setup for the second Open");
    send(&mut s, &json!({"t": "Start"}));
    s.find(WAIT, |v| v["t"] == "LiveState" && v["state"] == "running")
        .expect("no LiveState running");
    let firmware = idle.children();
    assert_eq!(
        firmware.len(),
        1,
        "firmware processes after Start: {firmware:?}"
    );
}

/// Edge: the server is killed during an Open: the client sees the end of the connection within 10 s and does not hang.
#[test]
fn edge_server_killed_during_open_ends_the_connection() {
    let idle = Idle::start("s9b-edge-kill", &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    send(
        &mut s,
        &json!({"t": "Open", "machine": "probe-router", "controller": "grblhal", "program": "plate-at-job.nc", "job": "probe-demo"}),
    );
    Command::new("kill")
        .arg("-9")
        .arg(idle.pid().to_string())
        .status()
        .unwrap();
    let start = Instant::now();
    while s.next(Duration::from_secs(10)).is_some() {}
    assert!(
        start.elapsed() < Duration::from_secs(9),
        "the client waited {:?} for the end of a killed server",
        start.elapsed()
    );
}

/// Edge: a server started without a config folder that exists but holds no machines still answers Hello and an Open of
/// an unknown machine with the Error that names the machine.
#[test]
fn edge_no_config_folder_refuses_an_open_with_the_machine_named() {
    let dir = scratch("s9b-edge-nocfg");
    let missing = dir.join("no-config-here");
    let idle = Idle::spawn(&dir, &missing, &[]);
    let mut s = idle.stream();
    connect_hello(&mut s);
    send(
        &mut s,
        &json!({"t": "Open", "machine": "atc-router", "recording": LINES}),
    );
    let answer = hello_or_error(&mut s);
    assert_eq!(answer["t"], "Error", "{answer}");
    assert_eq!(answer["code"], "open", "{answer}");
    assert!(
        answer["text"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("recording")
            || answer["text"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("machine"),
        "{answer}"
    );
}
