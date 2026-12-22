//! Acceptance tests of spec kthx part A (`specs/kthx-test-harness-scenario-dump-faults/specification.md`, criteria 1 to
//! 13) for `machsim-ctl`: the scenario file, the state dump, the control socket. The gate runs them against
//! `tests/stand-in/grblhal_stand_in.py`; the tests that need the built simulator are `#[ignore]` (run with
//! `--run-ignored only`) and name the criterion. Expected values are the spec's, written by hand.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_precision_loss,
    clippy::too_many_lines
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

#[path = "../../tests/support/reap.rs"]
mod reap;

const WITHIN: Duration = Duration::from_secs(90);
/// The port of the byte-for-byte dump: the dump names it, so it cannot be a free one.
const DUMP_PORT: u16 = 49_713;
const SCENARIO: &str = "tests/fixtures/scenarios/settings.toml";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

/// An empty directory below the target directory; the control socket in it must fit the 107 bytes of a socket path.
fn scratch(name: &str) -> PathBuf {
    assert!(
        name.len() <= 14,
        "{name} would make the socket path too long"
    );
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("kthx-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn arg(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

/// A running `machsim-ctl run`. Dropping it kills the command and any simulator left with its event file.
struct Ctl {
    child: Child,
    out: BufReader<ChildStdout>,
    events: PathBuf,
}

impl Ctl {
    /// `machsim-ctl run` in the repository root with the stand-in (or the built simulator) and `extra` appended.
    fn start(events: &Path, real: bool, extra: &[&str]) -> Ctl {
        Ctl::launch(events, real, extra, false)
    }

    /// As `start`, with the command and everything it starts on one core of the host (`taskset`), so that every hand-over
    /// between two of its threads is a thread switch, however many cores are free.
    fn start_on_one_core(events: &Path, extra: &[&str]) -> Ctl {
        Ctl::launch(events, true, extra, true)
    }

    fn launch(events: &Path, real: bool, extra: &[&str], one_core: bool) -> Ctl {
        let mut arguments = vec!["run".to_owned(), "--events".to_owned(), arg(events)];
        if !real {
            arguments.extend(["--firmware".to_owned(), arg(&stand_in())]);
        }
        arguments.extend(extra.iter().map(|a| (*a).to_owned()));
        let mut command = if one_core {
            let mut command = Command::new("taskset");
            command.args(["-c", "0", env!("CARGO_BIN_EXE_machsim-ctl")]);
            command
        } else {
            Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        };
        let mut child = command
            .args(&arguments)
            .current_dir(root())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Ctl {
            child,
            out,
            events: events.to_path_buf(),
        }
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        line.trim_end_matches(['\r', '\n']).to_owned()
    }

    fn tcp_address(&mut self) -> SocketAddr {
        let line = self.line();
        line.strip_prefix("tcp ")
            .unwrap_or_else(|| panic!("not a tcp line: {line:?}"))
            .parse()
            .unwrap()
    }

    fn exit(&mut self, within: Duration) -> (ExitStatus, String) {
        let end = Instant::now() + within;
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= end {
                reap::kill_tree(&mut self.child);
                panic!("machsim-ctl still running after {within:?}");
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let mut stderr = String::new();
        if let Some(mut pipe) = self.child.stderr.take() {
            pipe.read_to_string(&mut stderr).unwrap();
        }
        (status, stderr)
    }
}

impl Drop for Ctl {
    fn drop(&mut self) {
        reap::kill_tree(&mut self.child);
        drop(Command::new("pkill").arg("-f").arg(&self.events).status());
    }
}

/// True while a process with the event file of this test in its command line exists.
fn orphan(events: &Path) -> bool {
    Command::new("pgrep")
        .arg("-f")
        .arg(events)
        .output()
        .unwrap()
        .status
        .success()
}

/// A run that ends by itself at once: the stderr one-liner and the status, for the runs that must fail.
fn fails(name: &str, extra: &[&str]) -> (PathBuf, String) {
    let dir = scratch(name);
    let events = dir.join("e.txt");
    let mut ctl = Ctl::start(&events, false, extra);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(!status.success(), "{stderr}");
    assert_eq!(stderr.trim_end().lines().count(), 1, "{stderr:?}");
    (events, stderr)
}

/// A TCP sender, one line at a time, waiting for the reply.
struct Sender {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
    /// What went each way so far (`>` sent, `<` received), printed when a read fails.
    trace: Vec<String>,
    /// The control socket of the run, to ask for a dump when a read fails.
    control: Option<PathBuf>,
}

impl Sender {
    fn connect(address: SocketAddr) -> Sender {
        let writer = TcpStream::connect(address).unwrap();
        writer
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let reader = BufReader::new(writer.try_clone().unwrap());
        Sender {
            writer,
            reader,
            trace: Vec::new(),
            control: None,
        }
    }

    /// What the run knows when a read failed: whether it still answers `?`, and its dump (line counts).
    fn after_failed_read(&mut self) -> String {
        drop(self.writer.set_read_timeout(Some(Duration::from_secs(3))));
        let mut probe = String::new();
        for _ in 0..3 {
            self.raw(b"?");
            let mut line = String::new();
            let reply = match self.reader.read_line(&mut line) {
                Ok(_) => line.trim_end().to_owned(),
                Err(error) => format!("no reply to `?`: {error}"),
            };
            probe += &reply;
            probe += "\n";
            std::thread::sleep(Duration::from_secs(2));
        }
        let dump = self
            .control
            .as_deref()
            .map_or_else(String::new, |control| dump_command(control).1);
        format!("probe: {probe}\ndump: {dump}")
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.trace.push(format!("> {bytes:?}"));
        self.writer.write_all(bytes).unwrap();
    }

    fn read_line(&mut self) -> String {
        let mut line = String::new();
        let n = match self.reader.read_line(&mut line) {
            Ok(n) => n,
            Err(error) => {
                let after = self.after_failed_read();
                panic!(
                    "{error}: the sender's trace\n{}\n{after}",
                    self.trace.join("\n")
                )
            }
        };
        assert!(n > 0, "connection closed");
        self.trace.push(format!("< {}", line.trim_end()));
        line.trim_end_matches(['\r', '\n']).to_owned()
    }

    /// Sends one line and returns the reply up to and including the `ok` or `error:` line.
    fn send(&mut self, text: &str) -> Vec<String> {
        self.raw(format!("{text}\n").as_bytes());
        let mut reply = Vec::new();
        loop {
            let line = self.read_line();
            let last = line == "ok" || line.starts_with("error:");
            reply.push(line);
            if last {
                return reply;
            }
        }
    }

    fn status(&mut self) -> String {
        self.raw(b"?");
        loop {
            let line = self.read_line();
            if line.starts_with('<') {
                return line;
            }
        }
    }

    /// Sends a program with the `ok` handshake, `~` after an M6 once the state is Tool; returns every reply line.
    fn program(&mut self, text: &str) -> Vec<String> {
        let mut seen = Vec::new();
        for line in text.lines() {
            seen.extend(self.send(line));
            if line.contains("M6") {
                while !self.status().starts_with("<Tool") {}
                self.raw(b"~");
            }
        }
        seen
    }
}

/// `machsim-ctl dump --control <path>`: the status and the stdout and stderr.
fn dump_command(control: &Path) -> (ExitStatus, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["dump", "--control"])
        .arg(control)
        .current_dir(root())
        .output()
        .unwrap();
    (
        output.status,
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}: {text}"))
}

/// A short program the stand-in understands: tool 2, a move to X 10, Y 5, Z 5 and back to X 0.
const SMALL: &str = "G21 G90\nT2 M6\nM3 S8000\nG1 X10 Y5 Z5 F1000\nG1 X0\nM5";

// ---------------------------------------------------------------- criterion 1

#[test]
fn c01_the_settings_are_answered_before_tcp_and_control_are_printed_and_show_in_the_first_dump_of_settings()
 {
    let dir = scratch("c01");
    let events = dir.join("e.txt");
    let control = dir.join("c.sock");
    let mut ctl = Ctl::start(
        &events,
        false,
        &[
            "--scenario",
            SCENARIO,
            "--dump",
            &arg(&dir.join("d.json")),
            "--control",
            &arg(&control),
            "--tcp",
            "0",
        ],
    );
    let address = ctl.tcp_address();
    // By the time `tcp` is printed the firmware has answered all settings: the stand-in logged them in order.
    let received = received_lines(&events);
    // `$22=0` first: the built-in machine has no home switches (spec anjs part A1, Frage 8jfp).
    assert_eq!(
        &received[..5],
        ["$22=0", "$110=5000", "$111=4000", "$112=3000", "M61 Q1"],
        "{received:?}"
    );
    assert_eq!(ctl.line(), format!("control {}", control.display()));
    let mut sender = Sender::connect(address);
    let reply = sender.send("$$");
    assert!(
        reply[0].starts_with("$0="),
        "no setting reply may stand ahead of the list: {reply:?}"
    );
    for wanted in ["$110=5000.000", "$111=4000.000", "$112=3000.000"] {
        assert!(
            reply.iter().any(|line| line == wanted),
            "{wanted} in {reply:?}"
        );
    }
    sender.raw(&[0x06]);
    drop(sender);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
}

/// The file the stand-in logs the lines it received in.
fn arg_events(events: &Path) -> PathBuf {
    PathBuf::from(format!("{}.received", events.display()))
}

/// The non-blank lines the stand-in received, in order.
fn received_lines(events: &Path) -> Vec<String> {
    std::fs::read_to_string(arg_events(events))
        .unwrap()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

#[test]
#[ignore = "kthx criterion 1: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c01_the_built_simulator_prints_the_three_settings_with_three_decimals() {
    let dir = scratch("c01-real");
    let mut ctl = Ctl::start(
        &dir.join("e.txt"),
        true,
        &[
            "--scenario",
            SCENARIO,
            "--tcp",
            "0",
            "--control",
            &arg(&dir.join("c.sock")),
        ],
    );
    let address = ctl.tcp_address();
    let mut sender = Sender::connect(address);
    let reply = sender.send("$$");
    for wanted in ["$110=5000.000", "$111=4000.000", "$112=3000.000"] {
        assert!(
            reply.iter().any(|line| line == wanted),
            "{wanted} in {reply:?}"
        );
    }
    sender.raw(&[0x06]);
    drop(sender);
    assert!(ctl.exit(WITHIN).0.success());
}

// ---------------------------------------------------------------- criterion 2

/// One fixture of criterion 2: the run fails with one line `<file>:<line>:<column>: <message>`, no simulator started.
fn scenario_error(name: &str, fixture: &str, position: &str, message: &str) {
    let file = format!("tests/fixtures/scenarios/{fixture}");
    let (events, stderr) = fails(name, &["--scenario", &file, "--tcp", "0"]);
    let wanted = format!("{file}:{position}: {message}");
    assert!(stderr.contains(&wanted), "wanted `{wanted}` in {stderr:?}");
    assert!(
        !events.exists(),
        "a simulator was started: {}",
        events.display()
    );
    assert!(!orphan(&events));
}

#[test]
fn c02_an_unknown_key_is_named() {
    scenario_error(
        "c02-key",
        "bad-unknown-key.toml",
        "4:1",
        "unknown key `volume`",
    );
}

#[test]
fn c02_another_format_version_is_named() {
    scenario_error(
        "c02-version",
        "bad-format-version.toml",
        "1:18",
        "`format_version` 2 is not supported",
    );
}

#[test]
fn c02_a_setting_that_is_not_a_dollar_line_is_named() {
    scenario_error(
        "c02-form",
        "bad-setting-form.toml",
        "3:13",
        "`settings[0]` \"G0 X1\" is not of the form $<n>=<value>",
    );
}

#[test]
fn c02_a_setting_without_equals_is_named() {
    scenario_error(
        "c02-equals",
        "bad-setting-no-equals.toml",
        "3:26",
        "`settings[1]` \"$5\" is not of the form $<n>=<value>",
    );
}

#[test]
fn c02_a_number_used_twice_is_named() {
    scenario_error(
        "c02-twice",
        "bad-setting-duplicate.toml",
        "3:39",
        "`settings[2]` sets `$110` twice",
    );
}

#[test]
fn c02_a_job_that_is_not_in_the_config_folder_is_named() {
    scenario_error(
        "c02-nojob",
        "bad-job-missing.toml",
        "3:7",
        "`job`: job `no-such-job`: there is no no-such-job.toml in",
    );
}

#[test]
fn c02_a_job_that_is_not_a_string_is_named() {
    scenario_error(
        "c02-jobtype",
        "bad-job-type.toml",
        "3:7",
        "`job` must be a string",
    );
}

// ---------------------------------------------------------------- criterion 3

#[test]
fn c03_a_setting_the_firmware_rejects_is_named_at_its_place_and_nothing_stays_running() {
    let dir = scratch("c03");
    let events = dir.join("e.txt");
    let file = "tests/fixtures/scenarios/bad-setting-9999.toml";
    let mut ctl = Ctl::start(&events, false, &["--scenario", file, "--tcp", "0"]);
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(!status.success());
    assert_eq!(stderr.trim_end().lines().count(), 1, "{stderr:?}");
    assert!(
        stderr.contains(&format!(
            "{file}:3:26: the firmware rejected `$9999=1`: error:"
        )),
        "{stderr:?}"
    );
    std::thread::sleep(Duration::from_millis(200));
    assert!(!orphan(&events));
}

// ---------------------------------------------------------------- criteria 4 and 5

/// The rule file text the files of a job come to, computed with the core as the server does (hzak criterion 26).
fn rules_of(
    machine: &str,
    tools: &str,
    material: &str,
    pads: [Option<(f64, f64)>; 2],
    stock_top: Option<f64>,
) -> String {
    use machsim_core::Mm;
    use machsim_core::config::{parse_machine, parse_material, parse_tools, probes_of};
    use machsim_core::job::Point;
    use machsim_core::probe::ContactModel;
    let read = |folder: &str, name: &str| {
        let path = root()
            .join("config")
            .join(folder)
            .join(format!("{name}.toml"));
        (
            path.display().to_string(),
            std::fs::read_to_string(&path).unwrap(),
        )
    };
    let (file, text) = read("machines", machine);
    let mut config = parse_machine(&file, &text).unwrap();
    let point = |at: Option<(f64, f64)>| at.map(|(x, y)| Point { x: Mm(x), y: Mm(y) });
    config.place_pads(point(pads[0]), point(pads[1])).unwrap();
    let (file, text) = read("tools", tools);
    let tools = parse_tools(&file, &text).unwrap().tools;
    let (file, text) = read("materials", material);
    let top = stock_top.map_or_else(|| parse_material(&file, &text).unwrap().bounds.top_z, Mm);
    let (probes, _) = probes_of(&file, &config, Some(top));
    ContactModel::new(&config.machine, probes, &tools)
        .unwrap()
        .rules()
        .text()
}

fn rules_in(events: &Path) -> String {
    std::fs::read_to_string(format!("{}.rules", events.display())).unwrap()
}

#[test]
fn c04_a_setup_flag_comes_after_the_scenario_and_wins() {
    let dir = scratch("c04-setup");
    let events = dir.join("e.txt");
    let mut ctl = Ctl::start(
        &events,
        false,
        &["--scenario", SCENARIO, "--setup", "$110=4000", "--tcp", "0"],
    );
    let mut sender = Sender::connect(ctl.tcp_address());
    let reply = sender.send("$$");
    assert!(
        reply.iter().any(|line| line == "$110=4000.000"),
        "{reply:?}"
    );
    assert!(
        reply.iter().any(|line| line == "$111=4000.000"),
        "{reply:?}"
    );
    sender.raw(&[0x06]);
    drop(sender);
    assert!(ctl.exit(WITHIN).0.success());
    assert_eq!(
        received_lines(&events)[1..6],
        ["$110=5000", "$111=4000", "$112=3000", "M61 Q1", "$110=4000"]
    );
}

#[test]
fn c04_the_machine_flag_wins_over_the_machine_of_the_job() {
    let dir = scratch("c04-machine");
    let events = dir.join("e.txt");
    // The scenario's job is pine-sign (hobby-router); the flag names probe-router, which has a setter and a plate.
    let scenario = dir.join("s.toml");
    std::fs::write(&scenario, "format_version = 1\njob = \"pine-sign\"\n").unwrap();
    let mut ctl = Ctl::start(
        &events,
        false,
        &[
            "--scenario",
            &arg(&scenario),
            "--config",
            &arg(&root().join("config")),
            "--machine",
            "probe-router",
            "--tcp",
            "0",
        ],
    );
    let mut sender = Sender::connect(ctl.tcp_address());
    sender.send("$I");
    sender.raw(&[0x06]);
    drop(sender);
    assert!(ctl.exit(WITHIN).0.success());
    // Tools and material come from the job; the stock's top is the job's block's: 18 mm on the 20 mm blank, which lies on the
    // probe router's table (Z -100, spec mr92 part B), so -82 (it was -2 with the blank's top at Z 0).
    assert_eq!(
        rules_in(&events),
        rules_of(
            "probe-router",
            "hobby-tools",
            "pine",
            [None, None],
            Some(-82.0)
        )
    );
}

#[test]
fn c05_the_rule_file_of_a_job_is_the_one_of_the_server() {
    let dir = scratch("c05");
    let events = dir.join("e.txt");
    let scenario = dir.join("s.toml");
    std::fs::write(&scenario, "format_version = 1\njob = \"probe-demo\"\n").unwrap();
    let mut ctl = Ctl::start(
        &events,
        false,
        &[
            "--scenario",
            &arg(&scenario),
            "--config",
            &arg(&root().join("config")),
            "--tcp",
            "0",
        ],
    );
    let mut sender = Sender::connect(ctl.tcp_address());
    sender.send("$I");
    sender.raw(&[0x06]);
    drop(sender);
    assert!(ctl.exit(WITHIN).0.success());
    // probe-demo: the plate at X 80 Y 40, the setter at X 250 Y 150, no stock of its own.
    assert_eq!(
        rules_in(&events),
        rules_of(
            "probe-router",
            "probe-tools",
            "pine-probe",
            [Some((80.0, 40.0)), Some((250.0, 150.0))],
            None
        )
    );
}

// ---------------------------------------------------------------- criterion 6

#[test]
fn c06_the_start_tool_and_the_work_zero_of_the_job_go_to_the_firmware_after_the_settings() {
    let dir = scratch("c06");
    let config = dir.join("config");
    for folder in ["machines", "tools", "materials", "jobs"] {
        std::fs::create_dir_all(config.join(folder)).unwrap();
        for entry in std::fs::read_dir(root().join("config").join(folder)).unwrap() {
            let path = entry.unwrap().path();
            std::fs::copy(&path, config.join(folder).join(path.file_name().unwrap())).unwrap();
        }
    }
    std::fs::write(
        config.join("jobs/start2.toml"),
        "format_version = 1\nmachine = \"hobby-router\"\ntools = \"hobby-tools\"\nmaterial = \"pine\"\n\
         [stock]\nx = 50\ny = 40\nlength = 160\nwidth = 90\nthickness = 18\n[origin]\nanchor = \"front-left\"\n\
         [tool_change]\nstart_tool = 2\n",
    )
    .unwrap();
    let scenario = dir.join("s.toml");
    std::fs::write(
        &scenario,
        "format_version = 1\njob = \"start2\"\nsettings = [\"$110=5000\"]\n",
    )
    .unwrap();
    let events = dir.join("e.txt");
    let mut ctl = Ctl::start(
        &events,
        false,
        &[
            "--scenario",
            &arg(&scenario),
            "--config",
            &arg(&config),
            "--tcp",
            "0",
        ],
    );
    let mut sender = Sender::connect(ctl.tcp_address());
    assert!(sender.send("$G")[0].contains(" T2 "));
    let offsets = sender.send("$#");
    assert_eq!(offsets[0], "[G54:50.000,40.000,-42.000]", "{offsets:?}");
    sender.raw(&[0x06]);
    drop(sender);
    assert!(ctl.exit(WITHIN).0.success());
    assert_eq!(
        received_lines(&events)[1..4],
        ["$110=5000", "M61 Q2", "G10 L2 P1 X50.000 Y40.000 Z-42.000"]
    );
}

// ---------------------------------------------------------------- criterion 7

#[test]
fn c07_the_harness_flags_are_refused_with_other_controllers() {
    for controller in ["fluidnc", "linuxcnc", "g2core"] {
        for flag in ["--scenario", "--dump", "--control"] {
            let dir = scratch("c07");
            let events = dir.join("e.txt");
            let mut ctl = Ctl::start(&events, false, &["--controller", controller, flag, "x"]);
            let (status, stderr) = ctl.exit(WITHIN);
            assert!(!status.success(), "{controller} {flag}");
            assert_eq!(stderr.trim_end().lines().count(), 1, "{stderr:?}");
            assert!(
                stderr.contains(flag) && stderr.contains(controller),
                "{stderr:?}"
            );
        }
    }
}

// ---------------------------------------------------------------- criteria 8, 9, 10, 11 on the stand-in

/// Runs `SMALL` through the stand-in with the settings scenario; returns the dump file text and the rebased event file.
fn small_run(name: &str, load: bool) -> (String, String) {
    let dir = scratch(name);
    let (events, dump, rebased) = (dir.join("e.txt"), dir.join("d.json"), dir.join("r.txt"));
    let busy = Arc::new(AtomicBool::new(load));
    let workers: Vec<_> = (0..if load { 7 } else { 0 })
        .map(|_| {
            let busy = Arc::clone(&busy);
            std::thread::spawn(move || {
                while busy.load(Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            })
        })
        .collect();
    let mut ctl = Ctl::start(
        &events,
        false,
        &[
            "--scenario",
            SCENARIO,
            "--dump",
            &arg(&dump),
            "--rebased",
            &arg(&rebased),
            "--tcp",
            &DUMP_PORT.to_string(),
            "--exit-when-idle",
        ],
    );
    let mut sender = Sender::connect(ctl.tcp_address());
    sender.program(SMALL);
    drop(sender);
    let (status, stderr) = ctl.exit(WITHIN);
    busy.store(false, Ordering::Relaxed);
    for worker in workers {
        worker.join().unwrap();
    }
    assert!(status.success(), "{status} {stderr}");
    (
        std::fs::read_to_string(&dump).unwrap(),
        std::fs::read_to_string(&rebased).unwrap(),
    )
}

#[test]
fn c08_the_end_dump_of_a_run_has_the_state_of_the_machine() {
    let (text, _) = small_run("c08", false);
    let dump = json(&text);
    assert_eq!(dump["format"], "machsim-dump");
    assert_eq!(dump["format_version"], 1);
    assert_eq!(dump["reason"], "end");
    assert_eq!(dump["controller"], "grblhal");
    assert_eq!(dump["scenario"], SCENARIO);
    assert_eq!(dump["job"], "probe-demo");
    assert_eq!(
        dump["position"],
        serde_json::json!({ "x": 0.0, "y": 5.0, "z": 5.0 })
    );
    assert_eq!(dump["tool"], 2);
    assert_eq!(dump["spindle"]["on"], false);
    assert_eq!(
        dump["coolant"],
        serde_json::json!({ "flood": false, "mist": false })
    );
    assert_eq!(dump["firmware"]["status"]["state"], "Idle");
    assert_eq!(dump["firmware"]["settings"]["stale"], false);
    assert_eq!(dump["firmware"]["settings"]["values"]["110"], "5000.000");
    assert_eq!(dump["firmware"]["settings"]["values"]["112"], "3000.000");
    assert_eq!(dump["firmware"]["parser"]["tool"], 2);
    assert_eq!(dump["alarms"], serde_json::json!([]));
    assert_eq!(dump["faults"], serde_json::json!([]));
    assert_eq!(
        dump["lines"],
        serde_json::json!({ "started": 6, "forwarded": 6, "answered": 6 })
    );
    assert_eq!(
        dump["transport"],
        serde_json::json!({ "tcp": format!("127.0.0.1:{DUMP_PORT}"), "pty": null })
    );
}

#[test]
fn c09_steps_position_and_time_of_the_dump_are_what_the_core_computes_from_the_rebased_file() {
    use machsim_core::{ClockRate, Machine, MachineState, parse_events};
    let (text, rebased) = small_run("c09", false);
    let dump = json(&text);
    let events = parse_events(&rebased, ClockRate::GRBLHAL_SIM).unwrap();
    let mut state = MachineState::new(&Machine::generic_3axis());
    for event in &events {
        state.apply(event).unwrap();
    }
    let steps: Vec<i64> = state.steps().iter().map(|s| s.0).collect();
    assert_eq!(
        dump["steps"],
        serde_json::json!({ "x": steps[0], "y": steps[1], "z": steps[2] })
    );
    // The run time is the time of the last step: later spindle and coolant events carry the host's clock.
    let last_step = events
        .iter()
        .rev()
        .find(|event| matches!(event, machsim_core::FirmwareEvent::Step { .. }))
        .unwrap();
    assert_eq!(dump["time_ns"], last_step.at().0);
}

#[test]
fn c11_two_runs_one_of_them_under_load_write_the_same_dump_byte_for_byte() {
    let (quiet, _) = small_run("c11a", false);
    let (loaded, _) = small_run("c11b", true);
    assert_eq!(quiet, loaded);
}

// ---------------------------------------------------------------- criterion 10

/// The reply lines of `SMALL` without a dump in between, and with one dump taken between the lines.
#[test]
fn c10_a_dump_while_the_sender_streams_is_one_json_line_and_the_sender_sees_nothing_of_it() {
    streaming_dump(false);
}

#[test]
#[ignore = "kthx criterion 10: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c10_the_built_simulator_gives_the_sender_the_same_bytes_with_and_without_a_dump() {
    streaming_dump(true);
}

fn streaming_dump(real: bool) {
    let reference = {
        let dir = scratch(if real { "c10-real-ref" } else { "c10-ref" });
        let control = dir.join("c.sock");
        let mut ctl = Ctl::start(
            &dir.join("e.txt"),
            real,
            &[
                "--scenario",
                SCENARIO,
                "--tcp",
                "0",
                "--control",
                &arg(&control),
            ],
        );
        let mut sender = Sender::connect(ctl.tcp_address());
        sender.control = Some(control);
        let seen = sender.program(SMALL);
        sender.raw(&[0x06]);
        drop(sender);
        assert!(ctl.exit(WITHIN).0.success());
        seen
    };
    let dir = scratch(if real { "c10-real" } else { "c10" });
    let control = dir.join("c.sock");
    let mut ctl = Ctl::start(
        &dir.join("e.txt"),
        real,
        &[
            "--scenario",
            SCENARIO,
            "--tcp",
            "0",
            "--control",
            &arg(&control),
        ],
    );
    let address = ctl.tcp_address();
    assert!(ctl.line().starts_with("control "));
    let mut sender = Sender::connect(address);
    sender.control = Some(control.clone());
    let mut seen = Vec::new();
    let mut dumps = Vec::new();
    for (index, line) in SMALL.lines().enumerate() {
        seen.extend(sender.program(line));
        if index == 3 {
            let (status, stdout, stderr) = dump_command(&control);
            assert!(status.success(), "{stderr}");
            assert_eq!(stdout.trim_end().lines().count(), 1, "{stdout:?}");
            dumps.push(json(&stdout));
        }
    }
    sender.raw(&[0x06]);
    drop(sender);
    assert!(ctl.exit(WITHIN).0.success());
    // The firmware cycles the optional fields of its status reports (`WCO:`, `Ov:`, `A:`) by a counter that every report,
    // the dump's own included, advances: what a status reply to the sender holds after the position can differ.
    let plain = |lines: Vec<String>| -> Vec<String> {
        lines
            .into_iter()
            .map(|line| {
                // `Bf:` counts the bytes of the sender's next line that the firmware has not read yet: it depends on when the
                // report is written (a report the firmware writes by itself when a tool change ends is one of these).
                line.split('|')
                    .filter(|field| !field.starts_with("Bf:"))
                    .take(3)
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .collect()
    };
    assert_eq!(
        plain(seen),
        plain(reference),
        "the sender got other bytes with a dump in between"
    );
    assert_eq!(dumps[0]["reason"], "request");
    // The settings are read when the machine is idle (the stand-in always is) and shown stale while it runs.
    let state = dumps[0]["firmware"]["status"]["state"].as_str().unwrap();
    assert_eq!(
        dumps[0]["firmware"]["settings"]["stale"],
        !(state == "Idle" || state.starts_with("Alarm")),
        "{state}"
    );
    // Four lines had been sent when the dump was asked for.
    assert_eq!(dumps[0]["lines"]["started"], 4);
}

/// How often the threads of process `pid` gave up the CPU so far, voluntarily (a yield, a sleep) or not.
fn thread_switches(pid: &str) -> u64 {
    let mut total = 0;
    for task in std::fs::read_dir(format!("/proc/{pid}/task")).unwrap() {
        let status =
            std::fs::read_to_string(task.unwrap().path().join("status")).unwrap_or_default();
        total += status
            .lines()
            .filter_map(|line| {
                let (key, value) = line.split_once(':')?;
                matches!(
                    key,
                    "voluntary_ctxt_switches" | "nonvoluntary_ctxt_switches"
                )
                .then(|| value.trim().parse::<u64>().ok())?
            })
            .sum::<u64>();
    }
    total
}

/// Issue 89 (c10 got no reply for 20 s now and then on a busy host): a reply that waits for a move (`M5` after a feed move)
/// came after the stepper had run 1 ms of machine time per pass of the grbl thread, and every pass handed the CPU over to
/// the simulator thread and back; on a host with no free core each hand-over waited for a whole time slice of the other
/// programs (a move of 0.6 s took 10 s). The count of hand-overs, not the time they take, is what the test measures, so
/// that the load of the host does not matter; on one core (`taskset`) every hand-over is a switch, whatever the host does:
/// 31 700 with a pace of 1 ms of machine time, 16 900 with 10 ms (the rest are the simulator's own waits).
#[test]
#[ignore = "issue 89: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c10_a_reply_that_waits_for_a_move_costs_the_simulator_few_thread_switches() {
    let dir = scratch("c10-switches");
    let events = dir.join("e.txt");
    let mut ctl = Ctl::start_on_one_core(&events, &["--scenario", SCENARIO, "--tcp", "0"]);
    let mut sender = Sender::connect(ctl.tcp_address());
    sender.program("G21 G90\nM3 S8000\nG1 X50 F3000");
    let pgrep = Command::new("pgrep")
        .arg("-f")
        .arg(format!("grblHAL_sim.*{}", events.display()))
        .output()
        .unwrap();
    let pid = String::from_utf8(pgrep.stdout).unwrap();
    let pid = pid
        .lines()
        .next()
        .expect("the simulator runs")
        .trim()
        .to_owned();
    let before = thread_switches(&pid);
    // One second of machine time back to the origin, and the `ok` of `M5` that waits for it.
    sender.program("G1 X0\nM5");
    let switches = thread_switches(&pid) - before;
    sender.raw(&[0x06]);
    drop(sender);
    assert!(ctl.exit(WITHIN).0.success());
    assert!(
        switches < 24_000,
        "a move of one second of machine time took {switches} thread switches of the simulator"
    );
}

#[test]
fn c10_while_the_state_is_run_only_the_status_is_read_and_the_settings_are_stale() {
    let dir = scratch("c10-run");
    let control = dir.join("c.sock");
    let mut ctl = Ctl::start(
        &dir.join("e.txt"),
        false,
        &[
            "--scenario",
            SCENARIO,
            "--tcp",
            "0",
            "--control",
            &arg(&control),
        ],
    );
    let address = ctl.tcp_address();
    assert!(ctl.line().starts_with("control "));
    let mut sender = Sender::connect(address);
    sender.send("G1 X1 F1000");
    let (_, stdout, _) = dump_command(&control);
    let idle = json(&stdout);
    assert_eq!(idle["firmware"]["settings"]["stale"], false);
    let read_at = idle["firmware"]["settings"]["read_at_ns"].clone();
    // The stand-in reports Run for three seconds after this line's ok, like a planner buffer that is still executing.
    sender.send("G1 X2 (run 3)");
    let (status, stdout, stderr) = dump_command(&control);
    assert!(status.success(), "{stderr}");
    let running = json(&stdout);
    assert_eq!(running["firmware"]["status"]["state"], "Run");
    assert_eq!(running["firmware"]["settings"]["stale"], true);
    assert_eq!(running["firmware"]["settings"]["read_at_ns"], read_at);
    sender.raw(&[0x06]);
    drop(sender);
    assert!(ctl.exit(WITHIN).0.success());
}

// ---------------------------------------------------------------- criterion 12

#[test]
fn c12_an_alarm_the_firmware_raised_is_in_the_event_file_and_the_dump() {
    let mut texts = Vec::new();
    for name in ["c12a", "c12b"] {
        let dir = scratch(name);
        let (events, dump, rebased) = (dir.join("e.txt"), dir.join("d.json"), dir.join("r.txt"));
        let mut ctl = Ctl::start(
            &events,
            false,
            &[
                "--dump",
                &arg(&dump),
                "--rebased",
                &arg(&rebased),
                "--tcp",
                "0",
                "--exit-when-idle",
            ],
        );
        let mut sender = Sender::connect(ctl.tcp_address());
        for line in std::fs::read_to_string(root().join("tests/fixtures/probe.nc"))
            .unwrap()
            .lines()
        {
            // The line after the alarm gets error:9; a sender of a connector test goes on.
            sender.send(line);
        }
        drop(sender);
        let (status, stderr) = ctl.exit(WITHIN);
        assert!(status.success(), "{status} {stderr}");
        let raw = std::fs::read_to_string(&events).unwrap();
        assert_eq!(
            raw.lines().filter(|l| l.contains(" A ")).count(),
            1,
            "{raw}"
        );
        assert!(raw.lines().any(|l| l.ends_with(" A 5")));
        let dump = json(&std::fs::read_to_string(&dump).unwrap());
        assert_eq!(dump["alarms"].as_array().unwrap().len(), 1);
        assert_eq!(dump["alarms"][0]["code"], 5);
        assert!(
            dump["firmware"]["status"]["state"]
                .as_str()
                .unwrap()
                .starts_with("Alarm")
        );
        texts.push(dump["alarms"][0]["time_ns"].clone());
    }
    assert_eq!(
        texts[0], texts[1],
        "the alarm came at another time in the second run"
    );
}

// ---------------------------------------------------------------- criterion 13

#[test]
fn c13_the_control_socket_is_private_taken_paths_are_refused_and_the_path_is_gone_after_the_run() {
    let dir = scratch("c13");
    let control = dir.join("c.sock");
    let mut ctl = Ctl::start(
        &dir.join("e.txt"),
        false,
        &["--tcp", "0", "--control", &arg(&control)],
    );
    let address = ctl.tcp_address();
    assert!(ctl.line().starts_with("control "));
    let mode = std::fs::metadata(&control).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    // A second run on the same path is refused before it starts anything.
    let events = dir.join("e2.txt");
    let mut second = Ctl::start(&events, false, &["--tcp", "0", "--control", &arg(&control)]);
    let (status, stderr) = second.exit(WITHIN);
    assert!(!status.success());
    assert!(stderr.contains("exists already"), "{stderr:?}");
    assert!(!events.exists());
    let mut sender = Sender::connect(address);
    sender.send("$I");
    sender.raw(&[0x06]);
    drop(sender);
    assert!(ctl.exit(WITHIN).0.success());
    assert!(!control.exists(), "the socket is still there");
}

#[test]
fn c13_dump_without_a_socket_fails_with_one_line_naming_the_path() {
    let missing = scratch("c13-missing").join("missing.sock");
    let (status, stdout, stderr) = dump_command(&missing);
    assert!(!status.success());
    assert_eq!(stdout, "");
    assert_eq!(stderr.trim_end().lines().count(), 1, "{stderr:?}");
    assert!(stderr.contains("missing.sock"), "{stderr:?}");
}

// ---------------------------------------------------------------- the real simulator

/// The dump of the spike program on the real grblHAL, byte for byte as the fixture holds it.
#[test]
#[ignore = "kthx criterion 8: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c08_the_dump_of_the_spike_on_the_built_simulator_is_the_fixture() {
    let dir = scratch("c08-real");
    let dump = dir.join("d.json");
    let mut ctl = Ctl::start(
        &dir.join("e.txt"),
        true,
        &[
            "--scenario",
            SCENARIO,
            "--gcode",
            "tests/fixtures/grblhal-3axis.nc",
            "--dump",
            &arg(&dump),
            "--tcp",
            &DUMP_PORT.to_string(),
        ],
    );
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(status.success(), "{status} {stderr}");
    let text = std::fs::read_to_string(&dump).unwrap();
    if std::env::var_os("MACHSIM_WRITE_FIXTURES").is_some() {
        std::fs::write(root().join("tests/fixtures/dump-3axis.json"), &text).unwrap();
    }
    assert_eq!(
        text,
        std::fs::read_to_string(root().join("tests/fixtures/dump-3axis.json")).unwrap()
    );
    let dump = json(&text);
    assert_eq!(
        dump["position"],
        serde_json::json!({ "x": 0.0, "y": 0.0, "z": 5.0 })
    );
    assert_eq!(dump["tool"], 2);
    assert_eq!(dump["lines"]["started"], 37);
}

#[test]
#[ignore = "kthx criterion 12: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c12_a_probe_without_contact_raises_alarm_5_on_the_built_simulator() {
    let mut times = Vec::new();
    for name in ["c12-real-a", "c12-real-b"] {
        let dir = scratch(name);
        let (events, dump) = (dir.join("e.txt"), dir.join("d.json"));
        let mut ctl = Ctl::start(
            &events,
            true,
            &[
                "--dump",
                &arg(&dump),
                "--rebased",
                &arg(&dir.join("r.txt")),
                "--tcp",
                "0",
                "--exit-when-idle",
            ],
        );
        let mut sender = Sender::connect(ctl.tcp_address());
        for line in std::fs::read_to_string(root().join("tests/fixtures/probe.nc"))
            .unwrap()
            .lines()
        {
            sender.send(line);
        }
        drop(sender);
        let (status, stderr) = ctl.exit(WITHIN);
        assert!(status.success(), "{status} {stderr}");
        let raw = std::fs::read_to_string(&events).unwrap();
        assert_eq!(raw.lines().filter(|l| l.ends_with(" A 5")).count(), 1);
        let dump = json(&std::fs::read_to_string(&dump).unwrap());
        assert_eq!(dump["alarms"].as_array().unwrap().len(), 1);
        assert_eq!(dump["alarms"][0]["code"], 5);
        assert!(
            dump["firmware"]["status"]["state"]
                .as_str()
                .unwrap()
                .starts_with("Alarm")
        );
        times.push(dump["alarms"][0]["time_ns"].clone());
    }
    assert_eq!(times[0], times[1]);
}

/// The real firmware answers a setting it does not know with `error:<n>`; the scenario names it.
#[test]
#[ignore = "kthx criterion 3: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c03_the_built_simulator_rejects_setting_9999() {
    let dir = scratch("c03-real");
    let file = "tests/fixtures/scenarios/bad-setting-9999.toml";
    let mut ctl = Ctl::start(
        &dir.join("e.txt"),
        true,
        &["--scenario", file, "--tcp", "0"],
    );
    let (status, stderr) = ctl.exit(WITHIN);
    assert!(!status.success());
    assert!(
        stderr.contains(&format!(
            "{file}:3:26: the firmware rejected `$9999=1`: error:53"
        )),
        "{stderr:?}"
    );
}
