//! Spec 2vw2 part C, criteria 36 and 39 for setups that are not the plain example: `SaveSetup` writes what
//! `--print-scenario` prints for the same flags when they hold `--setup` lines that are no settings, a speed other than
//! 0 or 1, or a program given relative to the current folder; and the `Hello` of flags and of their printed file agree
//! for a relative program. Every server runs in its own scratch folder as the current folder.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

use super::support::{root, scratch, stand_in, stop_child};
use super::tester_2vw2_support::Stream;

/// A scratch folder with a copy of `config` in it and the program `job.nc` next to it.
fn folder(name: &str) -> PathBuf {
    let dir = scratch(name);
    let status = Command::new("cp")
        .arg("-r")
        .arg(root().join("config"))
        .arg(dir.join("config"))
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::copy(
        root().join("tests/fixtures/grblhal-3axis.nc"),
        dir.join("job.nc"),
    )
    .unwrap();
    dir
}

/// The text `machsim-server <args> --print-scenario` prints with `dir` as the current folder.
fn printed(dir: &Path, args: &[&str]) -> String {
    let out: Output = Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .args(args)
        .arg("--print-scenario")
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// A running server with `dir` as the current folder; stopped when dropped.
struct Running {
    child: Child,
    stream: Stream,
}

impl Drop for Running {
    fn drop(&mut self) {
        stop_child(&mut self.child);
    }
}

fn start(dir: &Path, tag: &str, args: &[&str]) -> Running {
    let socket = dir.join(format!("{tag}.sock"));
    let child = Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .args(args)
        .arg("--firmware")
        .arg(stand_in())
        .arg("--socket")
        .arg(&socket)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stream = Stream::connect(&socket);
    Running { child, stream }
}

/// `SaveSetup` as `name`: the path the server answers.
fn save(running: &mut Running, name: &str) -> PathBuf {
    running.stream.hello();
    running
        .stream
        .send_raw(&json!({"t": "SaveSetup", "name": name}).to_string());
    let saved = running
        .stream
        .find(Duration::from_secs(30), |v| {
            v["t"] == "SetupSaved" || v["t"] == "Error"
        })
        .expect("no answer to SaveSetup");
    assert_eq!(saved["t"], "SetupSaved", "{saved}");
    PathBuf::from(saved["path"].as_str().unwrap())
}

/// `SaveSetup` of `name` with `replace` on a stream that has had its `Hello`: the first `SetupSaved` or `Error`.
fn save_again(running: &mut Running, name: &str, replace: bool) -> Value {
    running
        .stream
        .send_raw(&json!({"t": "SaveSetup", "name": name, "replace": replace}).to_string());
    running
        .stream
        .find(Duration::from_secs(30), |v| {
            v["t"] == "SetupSaved" || v["t"] == "Error"
        })
        .expect("no answer to SaveSetup")
}

/// Saves the setup of `args` and checks that the file is the print text and that the printed file reads back.
fn assert_save_is_print(name: &str, args: &[&str]) -> String {
    let dir = folder(name);
    let mut all = vec!["--config", "config"];
    all.extend_from_slice(args);
    let want = printed(&dir, &all);
    let mut running = start(&dir, "s", &all);
    let path = save(&mut running, "mine");
    let got = std::fs::read_to_string(&path).unwrap();
    assert_eq!(got, want);
    assert_eq!(printed(&dir, &["--scenario", path.to_str().unwrap()]), want);
    got
}

#[test]
fn a_setup_line_that_is_no_setting_is_not_saved() {
    let text = assert_save_is_print(
        "c39-other-setup",
        &[
            "--live",
            "--sender",
            "--setup",
            // No setting; `$H` would be refused: this machine has no home switches (spec anjs part A1, Frage 8jfp).
            "$X",
            "--setup",
            "$110=5000",
            "--setup",
            "$N0=G54",
        ],
    );
    assert!(text.contains("$110=5000"), "{text}");
    assert!(!text.contains("$X"), "{text}");
}

#[test]
fn the_speed_the_server_runs_with_is_saved() {
    let text = assert_save_is_print("c39-speed", &["--live", "--sender", "--speed", "2.5"]);
    assert!(text.contains("speed = 2.5"), "{text}");
}

#[test]
fn a_program_given_relative_to_the_current_folder_is_saved_as_its_absolute_path() {
    let text = assert_save_is_print("c39-relative", &["--live", "--gcode", "job.nc"]);
    assert!(
        text.contains("job.nc\"") && text.contains("program = \"/"),
        "{text}"
    );
}

/// The `Hello` of a server, without the controller list (it depends on which firmware is built).
fn hello(running: &mut Running) -> Value {
    let mut hello = running.stream.hello();
    hello.as_object_mut().unwrap().remove("controllers");
    hello
}

#[test]
fn hello_of_a_relative_program_and_recording_is_the_same_from_flags_and_from_the_printed_file() {
    let dir = folder("c36-hello");
    std::fs::copy(
        root().join("tests/fixtures/3axis-fast-a.events.txt.gz"),
        dir.join("rec.gz"),
    )
    .unwrap();
    for flags in [["--live", "--gcode", "job.nc"], ["--events", "rec.gz", ""]] {
        let flags: Vec<&str> = flags.iter().copied().filter(|f| !f.is_empty()).collect();
        let mut all = vec!["--config", "config"];
        all.extend_from_slice(&flags);
        let file = dir.join("p.toml");
        std::fs::write(&file, printed(&dir, &all)).unwrap();
        let from_flags = hello(&mut start(&dir, "a", &all));
        let from_file = hello(&mut start(
            &dir,
            "b",
            &["--scenario", file.to_str().unwrap()],
        ));
        assert_eq!(from_flags, from_file, "{flags:?}");
    }
}

#[test]
fn c39_a_file_created_after_hello_is_refused_without_replace_and_overwritten_with_it() {
    let dir = folder("c39-late-file");
    let all = ["--config", "config", "--live", "--sender"];
    let want = printed(&dir, &all);
    let mut running = start(&dir, "s", &all);
    running.stream.hello();
    let path = dir.join("config/scenarios/late.toml");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "SENTINEL\n").unwrap();
    let refused = save_again(&mut running, "late", false);
    assert_eq!(refused["t"], "Error", "{refused}");
    assert_eq!(refused["code"], "save", "{refused}");
    assert!(
        refused["text"]
            .as_str()
            .unwrap()
            .ends_with(machsim_core::stream::SETUP_EXISTS),
        "{refused}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"SENTINEL\n");
    let saved = save_again(&mut running, "late", true);
    assert_eq!(saved["t"], "SetupSaved", "{saved}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), want);
}

/// Spec mr92 part A, Names: a saved setup carries the full combination name of an entry with variants, also when the
/// server was started with the short `db:<entry>` (criterion 4; the file would otherwise open another machine once the
/// database orders its variants differently).
#[test]
fn a_saved_setup_of_an_entry_with_variants_names_the_combination() {
    let dir = folder("mr92a-save-combination");
    let mut running = start(
        &dir,
        "s",
        &[
            "--config",
            "config",
            "--machine",
            "db:ortur-laser-master-3",
            "--live",
            "--sender",
        ],
    );
    let path = save(&mut running, "mine");
    let text = std::fs::read_to_string(path).unwrap();
    assert!(
        text.contains("machine = \"db:ortur-laser-master-3--lu2-10a--none\""),
        "{text}"
    );
}
