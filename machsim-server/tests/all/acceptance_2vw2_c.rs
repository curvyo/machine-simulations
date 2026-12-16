//! Acceptance tests of spec 2vw2 part C for `machsim-server` (criteria 34 to 36, 38 to 40), written from the specification
//! before the implementation was read. Black box: the binary with its flags and standard output, the stream as JSON lines,
//! the docs as text. The firmware is the grblHAL stand-in. Criterion 39's app half is not tested here.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use machsim_core::config::parse_scenario;
use serde_json::{Value, json};

use super::support::{fixture, root, scratch, stand_in, stop_child};
use super::tester_2vw2_support::Stream;

/// The `config` folder of the repository.
pub fn config_dir() -> PathBuf {
    root().join("config")
}

/// The flags that spell out the example file of the Scope (criterion 34), with `config` as the given folder.
pub fn flags(config: &Path) -> Vec<String> {
    [
        "--config",
        config.to_str().unwrap(),
        "--machine",
        "probe-router",
        "--tools",
        "probe-tools",
        "--material",
        "pine-probe",
        "--job",
        "probe-demo",
        "--controller",
        "grblhal",
        "--setup",
        "$110=5000",
        "--tcp",
        "127.0.0.1:0",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect()
}

/// The owned flags as the borrowed list the helpers take.
pub fn refs(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

/// Copies the repository's `config` folder to `dir/config` and returns it (the server may write into it).
pub fn copy_config(dir: &Path) -> PathBuf {
    let to = dir.join("config");
    let status = Command::new("cp")
        .arg("-r")
        .arg(config_dir())
        .arg(&to)
        .status()
        .unwrap();
    assert!(status.success(), "copying config failed");
    to
}

/// Writes `text` to `path`, creating its folder.
pub fn write(path: &Path, text: &str) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    path.to_path_buf()
}

/// A run that is expected to end by itself: its status and output.
pub struct Out {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
    pub socket: PathBuf,
}

/// Runs `machsim-server` with `args` (its socket `<tag>.sock` in `dir`), waits at most 20 s for it to end; a run that does
/// not end is stopped and the test fails.
pub fn run(dir: &Path, tag: &str, args: &[&str]) -> Out {
    let socket = dir.join(format!("{tag}.sock"));
    let stdout_path = dir.join(format!("{tag}-stdout.txt"));
    let stderr_path = dir.join(format!("{tag}-stderr.txt"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .args(args)
        .arg("--socket")
        .arg(&socket)
        .env("STAND_IN_STRICT_FEED", "1")
        .stdin(Stdio::null())
        .stdout(File::create(&stdout_path).unwrap())
        .stderr(File::create(&stderr_path).unwrap())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= end {
            stop_child(&mut child);
            panic!("{tag}: machsim-server did not end within 20 s");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    Out {
        status,
        stdout: fs::read_to_string(stdout_path).unwrap(),
        stderr: fs::read_to_string(stderr_path).unwrap(),
        socket,
    }
}

/// `--print-scenario` with `args`: the text, after checking that the run succeeded.
pub fn print(dir: &Path, tag: &str, args: &[&str]) -> String {
    let mut all = args.to_vec();
    all.push("--print-scenario");
    let out = run(dir, tag, &all);
    assert!(
        out.status.success(),
        "{tag}: exit {:?}, stderr {}",
        out.status,
        out.stderr
    );
    out.stdout
}

/// A `machsim-server` that stays up with the stand-in firmware; stopped when dropped.
pub struct Proc {
    child: Child,
    pub socket: PathBuf,
    lines: Receiver<String>,
    stderr: PathBuf,
}

/// Starts `machsim-server <args>` on the stand-in, socket `<tag>.sock` in `dir`, stderr in `<tag>-stderr.txt`.
pub fn start(dir: &Path, tag: &str, args: &[&str]) -> Proc {
    let socket = dir.join(format!("{tag}.sock"));
    let stderr = dir.join(format!("{tag}-stderr.txt"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .args(args)
        .arg("--firmware")
        .arg(stand_in())
        .arg("--socket")
        .arg(&socket)
        .env("STAND_IN_STRICT_FEED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(File::create(&stderr).unwrap())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (sender, lines) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    Proc {
        child,
        socket,
        lines,
        stderr,
    }
}

impl Proc {
    /// The standard output line `tcp <addr>`, without the prefix.
    pub fn tcp(&self) -> String {
        self.prefixed("tcp ")
    }

    fn prefixed(&self, prefix: &str) -> String {
        loop {
            let line = self
                .lines
                .recv_timeout(Duration::from_secs(60))
                .unwrap_or_else(|_| panic!("no line starting with {prefix:?} on standard output"));
            if let Some(rest) = line.strip_prefix(prefix) {
                return rest.to_owned();
            }
        }
    }

    pub fn stream(&self) -> Stream {
        Stream::connect(&self.socket)
    }

    pub fn stderr_text(&self) -> String {
        fs::read_to_string(&self.stderr).unwrap_or_default()
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        stop_child(&mut self.child);
    }
}

/// The `Hello` of a client with the sender's port blanked, as criterion 34 compares two of them.
pub fn hello_without_port(stream: &mut Stream) -> Value {
    let mut hello = stream.hello();
    let tcp = hello["sender"]["tcp"]
        .as_str()
        .unwrap_or_else(|| panic!("no sender address in {hello}"))
        .to_owned();
    assert!(tcp.starts_with("127.0.0.1:"), "{tcp}");
    hello["sender"]["tcp"] = json!("127.0.0.1:0");
    hello
}

// ---- criterion 34

#[test]
fn c34_the_file_gives_the_same_hello_as_the_flags() {
    let dir = scratch("c2c-34");
    let fl = flags(&config_dir());
    let flag_srv = start(&dir, "flags", &refs(&fl));
    assert!(flag_srv.tcp().starts_with("127.0.0.1:"));
    let file = fixture("scenarios/sender.toml");
    let file_srv = start(&dir, "file", &["--scenario", file.to_str().unwrap()]);
    assert!(file_srv.tcp().starts_with("127.0.0.1:"));
    let from_flags = hello_without_port(&mut flag_srv.stream());
    let from_file = hello_without_port(&mut file_srv.stream());
    assert_eq!(from_file, from_flags);
}

// ---- criterion 35

#[test]
fn c35_flags_win_over_the_file() {
    let dir = scratch("c2c-35-flags");
    let file = fixture("scenarios/sender.toml");
    let out = print(
        &dir,
        "p",
        &[
            "--scenario",
            file.to_str().unwrap(),
            "--machine",
            "hobby-router",
            "--tcp",
            "127.0.0.1:0",
            "--pty",
        ],
    );
    assert!(out.contains("machine = \"hobby-router\""), "{out}");
    assert!(!out.contains("probe-router"), "{out}");
    assert!(out.contains("pty = true"), "{out}");
    assert!(out.contains("tcp = \"127.0.0.1:0\""), "{out}");
}

#[test]
fn c35_a_program_flag_replaces_the_files_sender() {
    let dir = scratch("c2c-35-gcode");
    let file = fixture("scenarios/sender.toml");
    let gcode = fixture("grblhal-3axis.nc");
    let gcode = fs::canonicalize(&gcode).unwrap();
    let out = print(
        &dir,
        "p",
        &[
            "--scenario",
            file.to_str().unwrap(),
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
        ],
    );
    assert!(out.contains("program = "), "{out}");
    assert!(out.contains(gcode.to_str().unwrap()), "{out}");
    assert!(
        !out.contains("[sender]"),
        "the file's sender must be ignored: {out}"
    );
}

/// `machsim-server` has no fault script; `machsim-ctl run` stays on the unknown-key error until kthx part B.
#[test]
fn c35_a_fault_table_is_refused_by_the_server_with_the_fault_message() {
    let dir = scratch("c2c-35-fault");
    let text = fs::read_to_string(fixture("scenarios/sender.toml")).unwrap();
    let file = write(
        &dir.join("fault.toml"),
        &format!("{text}\n[[fault]]\nkind = \"stall\"\n"),
    );
    let out = run(&dir, "f", &["--scenario", file.to_str().unwrap()]);
    assert!(!out.status.success(), "a fault table was accepted");
    assert!(
        out.stderr.contains("faults are for machsim-ctl run"),
        "stderr {:?}",
        out.stderr
    );
}

// ---- criterion 36

#[test]
fn c36_print_scenario_lists_every_key_with_absolute_paths_and_starts_nothing() {
    let dir = scratch("c2c-36-print");
    let fl = flags(&config_dir());
    let mut args = refs(&fl);
    args.push("--print-scenario");
    let out = run(&dir, "p", &args);
    assert!(
        out.status.success(),
        "exit {:?}: {}",
        out.status,
        out.stderr
    );
    let text = out.stdout;
    parse_scenario("printed.toml", &text).unwrap();
    for key in [
        "format_version",
        "config = ",
        "machine = \"probe-router\"",
        "tools = \"probe-tools\"",
        "material = \"pine-probe\"",
        "job = \"probe-demo\"",
        "controller = \"grblhal\"",
        "speed = ",
        "settings = [\"$110=5000\"]",
        "[sender]",
        "tcp = \"127.0.0.1:0\"",
        "pty = false",
        "open_to_network = false",
    ] {
        assert!(text.contains(key), "{key} is not printed: {text}");
    }
    assert!(!out.socket.exists(), "a socket was bound");
    let line = text.lines().find(|l| l.starts_with("config = ")).unwrap();
    let value = line.trim_start_matches("config = ").trim_matches('"');
    assert!(
        Path::new(value).is_absolute(),
        "config is not absolute: {value}"
    );
    assert_eq!(
        fs::canonicalize(value).unwrap(),
        fs::canonicalize(config_dir()).unwrap()
    );
}

#[test]
fn c36_printing_the_printed_file_gives_the_same_text() {
    let dir = scratch("c2c-36-again");
    let fl = flags(&config_dir());
    let first = print(&dir, "a", &refs(&fl));
    let printed = write(&dir.join("printed.toml"), &first);
    let second = print(&dir, "b", &["--scenario", printed.to_str().unwrap()]);
    assert_eq!(second, first);
}

#[test]
fn c36_a_server_started_from_the_printed_file_says_hello_as_the_flags_do() {
    let dir = scratch("c2c-36-hello");
    let fl = flags(&config_dir());
    let text = print(&dir, "a", &refs(&fl));
    let printed = write(&dir.join("printed.toml"), &text);
    let from_flags_srv = start(&dir, "flags", &refs(&fl));
    from_flags_srv.tcp();
    let from_printed_srv = start(&dir, "printed", &["--scenario", printed.to_str().unwrap()]);
    from_printed_srv.tcp();
    let from_flags = hello_without_port(&mut from_flags_srv.stream());
    let from_printed = hello_without_port(&mut from_printed_srv.stream());
    assert_eq!(from_printed, from_flags);
}

#[test]
fn c36_stock_and_cell_and_tool_flags_are_named_on_stderr_and_not_printed() {
    let dir = scratch("c2c-36-stock");
    let out = run(
        &dir,
        "s",
        &[
            "--machine",
            "probe-router",
            "--tools",
            "probe-tools",
            "--material",
            "pine-probe",
            "--stock",
            "0,0,100,100,10",
            "--cell",
            "5",
            "--tool",
            "1=flat:3",
            "--print-scenario",
        ],
    );
    assert!(
        out.status.success(),
        "exit {:?}: {}",
        out.status,
        out.stderr
    );
    assert!(out.stderr.contains("--stock"), "{}", out.stderr);
    assert!(out.stderr.contains("--cell"), "{}", out.stderr);
    assert!(out.stderr.contains("--tool"), "{}", out.stderr);
    assert!(!out.stdout.contains("stock"), "{}", out.stdout);
    assert!(!out.stdout.contains("cell"), "{}", out.stdout);
}

// ---- criterion 38

#[test]
fn c38_a_bare_program_name_resolves_to_config_programs() {
    let dir = scratch("c2c-38-bare");
    let config = copy_config(&dir);
    let file = write(
        &config.join("scenarios").join("x.toml"),
        "format_version = 1\nconfig = \"..\"\nprogram = \"plate-at-job.nc\"\n",
    );
    // A bare name is a name, not a path: criterion 36 makes file paths absolute, criterion 38 resolves the name when the
    // setup starts. So the printed text keeps the name (and reads back to itself), and the server runs the file of
    // `config/programs/` (lead decision, adrs.md, 2026-12-16).
    let out = print(&dir, "p", &["--scenario", file.to_str().unwrap()]);
    assert!(out.contains("program = \"plate-at-job.nc\"\n"), "{out}");
    // Make the file recognisable: only `config/programs/plate-at-job.nc` can have this many lines, so the count tells
    // the resolved file apart from any other program of the config.
    let want = 7;
    fs::write(
        config.join("programs").join("plate-at-job.nc"),
        "G21\nG90\nG0 X1\nG1 X2 F100\nG1 X3\nG0 X0\nM30\n",
    )
    .unwrap();
    let srv = start(&dir, "s", &["--scenario", file.to_str().unwrap()]);
    let mut stream = srv.stream();
    let hello = stream.hello();
    assert_eq!(hello["run"]["program"], "plate-at-job.nc", "{hello}");
    assert_eq!(hello["program"]["lines"], want, "{hello}");
}

#[test]
fn c38_another_path_is_relative_to_the_scenario_file() {
    let dir = scratch("c2c-38-rel");
    let sub = dir.join("a").join("b");
    fs::create_dir_all(&sub).unwrap();
    let target = fs::canonicalize(fixture("m0-change.nc")).unwrap();
    let depth = sub.components().count();
    let relative = format!(
        "{}{}",
        "../".repeat(depth),
        target.to_str().unwrap().trim_start_matches('/')
    );
    let file = write(
        &sub.join("x.toml"),
        &format!("format_version = 1\nprogram = \"{relative}\"\n"),
    );
    let out = print(&dir, "p", &["--scenario", file.to_str().unwrap()]);
    assert!(
        out.contains(target.to_str().unwrap()),
        "expected {} in {out}",
        target.display()
    );
}

// ---- criterion 39 (the server's half)

#[test]
fn c39_save_setup_writes_the_print_text_and_answers_setup_saved() {
    let dir = scratch("c2c-39-save");
    let config = copy_config(&dir);
    drop(fs::remove_file(
        config.join("scenarios").join("longmill-sender.toml"),
    ));
    let fl = flags(&config);
    let printed = print(&dir, "p", &refs(&fl));
    let srv = start(&dir, "s", &refs(&fl));
    srv.tcp();
    let mut stream = srv.stream();
    stream.hello();
    stream.send_raw(r#"{"t":"SaveSetup","name":"longmill-sender"}"#);
    let saved = stream
        .find(Duration::from_secs(20), |v| v["t"] == "SetupSaved")
        .unwrap_or_else(|| panic!("no SetupSaved within 20 s"));
    let path = PathBuf::from(saved["path"].as_str().unwrap());
    assert!(
        path.ends_with("scenarios/longmill-sender.toml"),
        "{}",
        path.display()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), printed);
}

#[test]
fn c39_a_second_save_of_a_name_replaces_the_file_once_the_app_asked() {
    let dir = scratch("c2c-39-replace");
    let config = copy_config(&dir);
    let existing = config.join("scenarios").join("longmill-sender.toml");
    write(&existing, "SENTINEL\n");
    let fl = flags(&config);
    let printed = print(&dir, "p", &refs(&fl));
    let srv = start(&dir, "s", &refs(&fl));
    srv.tcp();
    let mut stream = srv.stream();
    stream.hello();
    stream.send_raw(r#"{"t":"SaveSetup","name":"longmill-sender","replace":true}"#);
    let saved = stream.find(Duration::from_secs(20), |v| {
        v["t"] == "SetupSaved" || v["t"] == "Error"
    });
    assert_eq!(
        saved.as_ref().map(|v| v["t"].clone()),
        Some(json!("SetupSaved")),
        "{saved:?}"
    );
    assert_eq!(fs::read_to_string(&existing).unwrap(), printed);
}

#[test]
fn c39_a_name_with_a_slash_answers_error_save_and_writes_nothing_outside() {
    let dir = scratch("c2c-39-slash");
    let config = copy_config(&dir);
    let fl = flags(&config);
    let srv = start(&dir, "s", &refs(&fl));
    srv.tcp();
    let mut stream = srv.stream();
    stream.hello();
    for name in ["a/b", "../escape"] {
        stream.send_raw(&json!({"t": "SaveSetup", "name": name}).to_string());
        let reply = stream
            .find(Duration::from_secs(20), |v| v["t"] == "Error")
            .unwrap_or_else(|| panic!("no Error for {name:?}"));
        assert_eq!(reply["code"], "save", "{name:?}: {reply}");
    }
    assert!(!config.join("escape.toml").exists());
    assert!(!config.join("scenarios").join("escape.toml").exists());
}

// ---- criterion 40 (docs)

#[test]
fn c40_check_docs_reports_no_findings() {
    let out = Command::new("python3")
        .args(["-I", "scripts/check_docs.py"])
        .current_dir(fs::canonicalize(root()).unwrap())
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    assert!(text.contains("0 finding"), "{text}");
}

#[test]
fn c40_config_formats_names_every_key_and_flag_of_the_example() {
    let text = fs::read_to_string(root().join("docs/config-formats.md")).unwrap();
    for name in [
        "format_version",
        "config",
        "machine",
        "tools",
        "material",
        "job",
        "controller",
        "speed",
        "settings",
        "program",
        "recording",
        "[sender]",
        "tcp",
        "pty",
        "open_to_network",
        "--scenario",
        "--print-scenario",
        "--open-to-network",
        "--setup",
    ] {
        assert!(
            text.contains(name),
            "docs/config-formats.md does not name {name}"
        );
    }
}

#[test]
fn c40_readme_names_both_ways_to_start_a_sender_setup() {
    let text = fs::read_to_string(root().join("README.md")).unwrap();
    assert!(
        text.contains("--scenario"),
        "README does not name --scenario"
    );
    assert!(
        text.contains("--print-scenario"),
        "README does not name --print-scenario"
    );
}
