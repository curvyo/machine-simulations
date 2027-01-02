//! Tester's black-box acceptance tests of spec a9j7 parts B and C for the binary: criteria 26 to 32, 34 to 36 and 38, 39.
//! They talk raw JSON lines, take every field name from the spec, `Hello` or the ADR notes, and work on their own copy of
//! `config/`, so that saving and remembering never touch the repository. Written before the implementation was read.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value,
    clippy::cast_precision_loss
)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use machsim_core::config::parse_machine_tools;
use serde_json::{Value, json};

use crate::support::{Server, fixture, root, scratch, stand_in};

/// A raw line client: sends JSON values, reads JSON values; `Catalog` is skipped.
pub(super) struct Raw {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
}

pub(super) fn connect(server: &mut Server) -> Raw {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(stream) = UnixStream::connect(&server.socket) {
            stream
                .set_read_timeout(Some(Duration::from_secs(30)))
                .unwrap();
            return Raw {
                reader: BufReader::new(stream.try_clone().unwrap()),
                writer: stream,
            };
        }
        assert!(
            server.child.try_wait().unwrap().is_none(),
            "the server exited before it listened"
        );
        assert!(Instant::now() < end, "the server never listened");
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(super) fn kind(message: &Value) -> &str {
    message["t"].as_str().unwrap_or("")
}

impl Raw {
    pub(super) fn send(&mut self, value: &Value) {
        self.writer
            .write_all(format!("{value}\n").as_bytes())
            .unwrap();
    }

    pub(super) fn try_read(&mut self, wait: Duration) -> Option<Value> {
        self.writer.set_read_timeout(Some(wait)).unwrap();
        let mut line = String::new();
        let result = self.reader.read_line(&mut line);
        self.writer
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        match result {
            Ok(0) | Err(_) => None,
            Ok(_) => {
                let value: Value = serde_json::from_str(&line)
                    .unwrap_or_else(|e| panic!("a server line is not JSON ({e}): {line}"));
                if kind(&value) == "Catalog" {
                    return self.try_read(wait);
                }
                Some(value)
            }
        }
    }

    pub(super) fn read(&mut self) -> Value {
        self.try_read(Duration::from_secs(30))
            .expect("no message within 30 s, or the server closed the connection")
    }

    /// The next message of kind `wanted`; an `Error` on the way fails the test.
    pub(super) fn until(&mut self, wanted: &str) -> Value {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let message = self.read();
            if kind(&message) == wanted {
                return message;
            }
            assert!(
                kind(&message) != "Error",
                "waiting for {wanted}, the server answered {message}"
            );
            assert!(Instant::now() < end, "no {wanted} within 60 s");
        }
    }

    /// Every message up to and including the first of a kind in `wanted`, or an `Error`.
    pub(super) fn until_any(&mut self, wanted: &[&str]) -> Vec<Value> {
        let end = Instant::now() + Duration::from_secs(60);
        let mut out = Vec::new();
        loop {
            let message = self.read();
            let done = kind(&message) == "Error" || wanted.contains(&kind(&message));
            out.push(message);
            if done {
                return out;
            }
            assert!(Instant::now() < end, "no reply within 60 s");
        }
    }

    /// Every message that arrives within `wait`.
    pub(super) fn quiet(&mut self, wait: Duration) -> Vec<Value> {
        let mut out = Vec::new();
        while let Some(message) = self.try_read(wait) {
            out.push(message);
        }
        out
    }

    /// Sends `message`; returns the messages up to the first of `wanted` or an `Error` (inclusive).
    pub(super) fn exchange(&mut self, message: Value, wanted: &[&str]) -> Vec<Value> {
        self.send(&message);
        self.until_any(wanted)
    }
}

pub(super) fn of<'a>(messages: &'a [Value], t: &str) -> Vec<&'a Value> {
    messages.iter().filter(|m| kind(m) == t).collect()
}

/// Makes a scratch folder with its own copy of `config/`: `(folder, config)`.
pub(super) fn setup(name: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    crate::support::overlay_ed3f_atc(&config);
    (dir, config)
}

pub(super) fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

/// Writes a memory file of the copy: `rel` is the path below `machine-tools/`.
pub(super) fn remember(config: &Path, rel: &str, text: &str) {
    let path = config.join("machine-tools").join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

pub(super) fn memory_of(tools: &str) -> String {
    format!("format_version = 1\ntools = \"{tools}\"\n")
}

pub(super) fn snapshot(base: &Path) -> BTreeMap<String, Vec<u8>> {
    pub(super) fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                out.insert(
                    path.strip_prefix(base).unwrap().display().to_string(),
                    std::fs::read(&path).unwrap(),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(base, base, &mut out);
    out
}

/// A server on a recorded run (`3axis-lines`) with the given extra flags.
pub(super) fn recorded(dir: &Path, config: &Path, extra: &[&str]) -> Server {
    let events = fixture("3axis-lines.events.txt.gz");
    let mut args: Vec<String> = vec![
        "--config".into(),
        config.display().to_string(),
        "--events".into(),
        events.display().to_string(),
    ];
    args.extend(extra.iter().map(ToString::to_string));
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    Server::start(dir, &refs)
}

/// A server with no run: the idle server of the start screen, on the copy of `config/`.
pub(super) fn idle(dir: &Path, config: &Path) -> Server {
    let firmware = stand_in().display().to_string();
    let config = config.display().to_string();
    Server::start(dir, &["--config", &config, "--firmware", &firmware])
}

pub(super) fn hello_of(raw: &mut Raw) -> Value {
    raw.until("Hello")
}

pub(super) fn hello_tools(hello: &Value) -> Vec<Value> {
    hello["tools"].as_array().unwrap().clone()
}

pub(super) fn set_tools(title: &str, tools: &[Value]) -> Value {
    json!({"t": "SetTools", "library": {"name": title, "tools": tools}})
}

/// Restores the write bit of a folder when dropped, so a scratch folder can be removed.
pub(super) struct Writable(PathBuf);

impl Drop for Writable {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

pub(super) fn read_only(path: &Path) -> Writable {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o555)).unwrap();
    Writable(path.to_path_buf())
}

/// The `Hello` of a fresh recorded run on `atc-router` with the library `atc-tools`, and the connection.
pub(super) fn atc_run(name: &str, extra: &[&str]) -> (Server, Raw, Value, PathBuf) {
    let (dir, config) = setup(name);
    let mut args = vec!["--machine", "atc-router", "--tools", "atc-tools"];
    args.extend_from_slice(extra);
    let mut server = recorded(&dir, &config, &args);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    (server, raw, hello, config)
}

/// The slot entries of `Hello.changer.slots` as `(slot, tool)` pairs.
pub(super) fn slots_of(hello: &Value) -> Vec<(i64, i64)> {
    let mut out: Vec<(i64, i64)> = hello["changer"]["slots"]
        .as_array()
        .unwrap_or_else(|| panic!("no changer.slots in {hello}"))
        .iter()
        .map(|s| (s["slot"].as_i64().unwrap(), s["tool"].as_i64().unwrap()))
        .collect();
    out.sort_unstable();
    out
}

/// The machine file's magazine of `atc-router` as `(slot, tool)` pairs (the stock the tests start from).
pub(super) fn atc_machine_slots() -> Vec<(i64, i64)> {
    (1..=6).map(|n| (n, n)).collect()
}

// ---- criterion 26: the precedence through the server --------------------------------------------------------------

#[test]
pub(super) fn c26_a_machine_with_a_memory_file_uses_its_library_without_flags() {
    let (dir, config) = setup("bc-c26-mem");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert_eq!(hello["config"]["tools"], json!("hobby-tools"), "{hello}");
    assert_eq!(hello["library"]["name"], json!("hobby-tools"), "{hello}");
}

#[test]
pub(super) fn c26_the_tools_flag_wins_over_the_memory() {
    let (dir, config) = setup("bc-c26-flag");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "probe-tools"],
    );
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert_eq!(hello["config"]["tools"], json!("probe-tools"), "{hello}");
}

#[test]
pub(super) fn c26_a_job_that_names_a_library_wins_over_the_memory() {
    let (dir, config) = setup("bc-c26-job");
    // A copy of the probe job that names `atc-tools`; the machine `probe-router` remembers `hobby-tools`.
    let job = std::fs::read_to_string(config.join("jobs/probe-demo.toml"))
        .unwrap()
        .replace("tools = \"probe-tools\"", "tools = \"atc-tools\"");
    assert!(job.contains("tools = \"atc-tools\""));
    std::fs::write(config.join("jobs/bc-atc-job.toml"), job).unwrap();
    remember(&config, "probe-router.toml", &memory_of("hobby-tools"));
    let mut server = idle(&dir, &config);
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let reply = raw.exchange(
        json!({"t": "Open", "machine": "probe-router", "recording": "3axis-lines.events.txt.gz", "job": "bc-atc-job"}),
        &["Hello"],
    );
    let hello = reply.last().unwrap();
    assert_eq!(kind(hello), "Hello", "{reply:?}");
    assert_eq!(hello["config"]["tools"], json!("atc-tools"), "{hello}");
}

#[test]
pub(super) fn c26_configure_brings_the_remembered_library_and_keeps_the_chosen_one_for_a_machine_without_memory()
 {
    let (dir, config) = setup("bc-c26-conf");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    remember(&config, "probe-router.toml", &memory_of("probe-tools"));
    let mut server = recorded(&dir, &config, &["--machine", "atc-router"]);
    let mut raw = connect(&mut server);
    let hello0 = hello_of(&mut raw);
    assert!(hello0["config"]["tools"].is_null(), "{hello0}");

    let reply = raw.exchange(
        json!({"t": "Configure", "machine": "hobby-router"}),
        &["Hello"],
    );
    assert_eq!(kind(reply.last().unwrap()), "Hello", "{reply:?}");
    assert_eq!(
        reply.last().unwrap()["config"]["tools"],
        json!("hobby-tools"),
        "{reply:?}"
    );

    let reply = raw.exchange(
        json!({"t": "Configure", "machine": "hobby-router", "tools": "probe-tools"}),
        &["Hello"],
    );
    assert_eq!(
        reply.last().unwrap()["config"]["tools"],
        json!("probe-tools"),
        "{reply:?}"
    );

    // atc-router has no memory file: the library chosen so far stays.
    let reply = raw.exchange(
        json!({"t": "Configure", "machine": "atc-router"}),
        &["Hello"],
    );
    assert_eq!(kind(reply.last().unwrap()), "Hello", "{reply:?}");
    assert_eq!(
        reply.last().unwrap()["config"]["tools"],
        json!("probe-tools"),
        "a machine without memory keeps the library chosen so far: {reply:?}"
    );
}

#[test]
pub(super) fn c26_configure_with_a_probe_router_memory_after_another_machine_brings_probe_tools() {
    let (dir, config) = setup("bc-c26-conf2");
    remember(&config, "probe-router.toml", &memory_of("probe-tools"));
    let mut server = idle(&dir, &config);
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let reply = raw.exchange(
        json!({"t": "Configure", "machine": "probe-router"}),
        &["Hello"],
    );
    assert_eq!(
        reply.last().unwrap()["config"]["tools"],
        json!("probe-tools"),
        "{reply:?}"
    );
}

// ---- criterion 27: the memory never stops a machine ---------------------------------------------------------------

#[test]
pub(super) fn c27_a_remembered_library_that_does_not_exist_is_a_warning_and_the_machine_opens() {
    let (dir, config) = setup("bc-c27-gone");
    remember(&config, "hobby-router.toml", &memory_of("gone"));
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert!(
        hello["library"].is_null(),
        "no library from a missing one: {hello}"
    );
    let warnings = hello["warnings"].to_string();
    assert!(warnings.contains("remembered_tools_missing"), "{warnings}");
    assert!(warnings.contains("gone"), "{warnings}");
    assert!(
        warnings.contains("hobby-router.toml"),
        "the memory file is not named: {warnings}"
    );
    // The machine still starts a run: the stream carries setup messages after Hello.
    let rest = raw.quiet(Duration::from_millis(500));
    assert!(
        rest.iter()
            .any(|m| kind(m) == "State" || kind(m) == "Position"),
        "the run did not start: {rest:?}"
    );
}

#[test]
pub(super) fn c27_a_broken_memory_file_is_ignored_with_its_one_line_error() {
    let (dir, config) = setup("bc-c27-broken");
    std::fs::create_dir_all(config.join("machine-tools")).unwrap();
    std::fs::copy(
        fixture("machine-tools/syntax.toml"),
        config.join("machine-tools/hobby-router.toml"),
    )
    .unwrap();
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert!(
        hello["library"].is_null(),
        "a broken memory is ignored: {hello}"
    );
    let warnings = hello["warnings"].to_string();
    assert!(warnings.contains("remembered_file_invalid"), "{warnings}");
    assert!(
        warnings.contains("hobby-router.toml:2:"),
        "the one-line error is missing: {warnings}"
    );
    // Configure and Open still answer Hello, not Error.
    let reply = raw.exchange(
        json!({"t": "Configure", "machine": "hobby-router"}),
        &["Hello"],
    );
    assert_eq!(kind(reply.last().unwrap()), "Hello", "{reply:?}");
}

// ---- criterion 28: UseTools ----------------------------------------------------------------------------------------

#[test]
pub(super) fn c28_use_tools_writes_the_memory_file_and_a_fresh_server_remembers_the_library() {
    let db = "db:sienci-longmill-mk2-30x30";
    let (dir, config) = setup("bc-c28-use");
    let mut server = recorded(&dir, &config, &["--machine", db, "--tools", "hobby-tools"]);
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let saved = raw.exchange(
        json!({"t": "SaveTools", "name": "my-tools", "replace": false, "use_for_machine": false}),
        &["Library"],
    );
    assert_eq!(kind(saved.last().unwrap()), "Library", "{saved:?}");
    assert!(config.join("tools/my-tools.toml").is_file());

    let messages = raw.exchange(json!({"t": "UseTools"}), &["MachineTools"]);
    assert_eq!(
        kind(messages.last().unwrap()),
        "MachineTools",
        "{messages:?}"
    );
    assert!(
        of(&messages, "Reset").is_empty(),
        "UseTools restarts nothing: {messages:?}"
    );
    let file = config.join("machine-tools/db/sienci-longmill-mk2-30x30.toml");
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let memory = parse_machine_tools("written", &text).unwrap();
    assert_eq!(memory.tools, "my-tools", "{text}");
    drop(server);

    let mut fresh = idle(&scratch("bc-c28-fresh"), &config);
    let mut raw2 = connect(&mut fresh);
    let _ = hello_of(&mut raw2);
    let reply = raw2.exchange(
        json!({"t": "Open", "machine": db, "recording": "3axis-lines.events.txt.gz"}),
        &["Hello"],
    );
    assert_eq!(kind(reply.last().unwrap()), "Hello", "{reply:?}");
    assert_eq!(
        reply.last().unwrap()["config"]["tools"],
        json!("my-tools"),
        "{reply:?}"
    );
}

#[test]
pub(super) fn c28_a_dirty_or_never_saved_library_and_no_library_are_refused_with_their_texts() {
    // A dirty library.
    let (dir, config) = setup("bc-c28-dirty");
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    let mut tools = hello_tools(&hello);
    tools[0]["diameter"] = json!(9);
    let _ = raw.exchange(set_tools("Hobby tools", &tools), &["Hello", "Library"]);
    let refused = raw.exchange(json!({"t": "UseTools"}), &["MachineTools"]);
    let error = refused.last().unwrap();
    assert_eq!(kind(error), "Error", "{refused:?}");
    assert_eq!(error["code"], json!("save"), "{error}");
    assert!(
        error["text"]
            .as_str()
            .unwrap()
            .contains("save the tool library first"),
        "{error}"
    );
    assert!(!config.join("machine-tools/hobby-router.toml").exists());
    drop(server);

    // A library never saved (a new one).
    let (dir, config) = setup("bc-c28-never");
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let _ = raw.exchange(json!({"t": "NewTools"}), &["Hello", "Library"]);
    let refused = raw.exchange(json!({"t": "UseTools"}), &["MachineTools"]);
    let error = refused.last().unwrap();
    assert_eq!(error["code"], json!("save"), "{error}");
    assert!(
        error["text"]
            .as_str()
            .unwrap()
            .contains("save the tool library first"),
        "{error}"
    );
    drop(server);

    // No library at all.
    let (dir, config) = setup("bc-c28-none");
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    assert!(hello["library"].is_null(), "{hello}");
    let refused = raw.exchange(json!({"t": "UseTools"}), &["MachineTools"]);
    let error = refused.last().unwrap();
    assert_eq!(error["code"], json!("save"), "{error}");
    assert!(
        error["text"]
            .as_str()
            .unwrap()
            .contains("no tool library to remember"),
        "{error}"
    );
}

#[test]
pub(super) fn c28_an_unwritable_folder_answers_error_save_with_the_system_reason() {
    let (dir, config) = setup("bc-c28-ro");
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let _ = raw.exchange(
        json!({"t": "SaveTools", "name": "my-tools", "replace": false, "use_for_machine": false}),
        &["Library"],
    );
    let _guard = read_only(&config);
    let refused = raw.exchange(json!({"t": "UseTools"}), &["MachineTools"]);
    let error = refused.last().unwrap();
    assert_eq!(error["code"], json!("save"), "{error}");
    assert!(
        error["text"].as_str().is_some_and(|t| t.len() > 10),
        "a system reason is expected: {error}"
    );
    assert!(!config.join("machine-tools").exists());
}

// ---- criterion 29: ForgetTools ------------------------------------------------------------------------------------

#[test]
pub(super) fn c29_forget_tools_deletes_only_the_memory_file_and_answers_null() {
    let (dir, config) = setup("bc-c29");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    let before = snapshot(&config);
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let messages = raw.exchange(json!({"t": "ForgetTools"}), &["MachineTools"]);
    let reply = messages.last().unwrap();
    assert_eq!(kind(reply), "MachineTools", "{messages:?}");
    assert!(
        reply["machine_tools"]["tools"].is_null(),
        "MachineTools carries null: {reply}"
    );
    assert!(!config.join("machine-tools/hobby-router.toml").exists());
    drop(server);
    let mut expected = before;
    expected.remove("machine-tools/hobby-router.toml");
    assert_eq!(snapshot(&config), expected, "no other file is touched");
}

#[test]
pub(super) fn c29_forget_tools_without_a_file_answers_the_same_and_no_error() {
    let (dir, config) = setup("bc-c29-none");
    let before = snapshot(&config);
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "atc-router", "--tools", "atc-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let messages = raw.exchange(json!({"t": "ForgetTools"}), &["MachineTools"]);
    let reply = messages.last().unwrap();
    assert_eq!(kind(reply), "MachineTools", "{messages:?}");
    assert!(reply["machine_tools"]["tools"].is_null(), "{reply}");
    assert!(of(&messages, "Error").is_empty(), "{messages:?}");
    drop(server);
    assert_eq!(snapshot(&config), before, "nothing is written");
}

// ---- criterion 30: SaveTools with use_for_machine -------------------------------------------------------------------

#[test]
pub(super) fn c30_save_tools_with_use_for_machine_writes_the_library_then_the_memory() {
    let (dir, config) = setup("bc-c30");
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let messages = raw.exchange(
        json!({"t": "SaveTools", "name": "my-tools", "replace": false, "use_for_machine": true}),
        &["MachineTools"],
    );
    assert_eq!(
        kind(messages.last().unwrap()),
        "MachineTools",
        "{messages:?}"
    );
    let library_at = messages
        .iter()
        .position(|m| kind(m) == "Library")
        .expect("a Library message");
    let machine_at = messages.len() - 1;
    assert!(library_at < machine_at, "{messages:?}");
    assert!(config.join("tools/my-tools.toml").is_file());
    let text = std::fs::read_to_string(config.join("machine-tools/hobby-router.toml")).unwrap();
    assert_eq!(
        parse_machine_tools("written", &text).unwrap().tools,
        "my-tools",
        "{text}"
    );
}

#[test]
pub(super) fn c30_a_failed_library_write_writes_no_memory_file() {
    let (dir, config) = setup("bc-c30-lib");
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let _guard = read_only(&config.join("tools"));
    let refused = raw.exchange(
        json!({"t": "SaveTools", "name": "my-tools", "replace": false, "use_for_machine": true}),
        &["MachineTools"],
    );
    assert_eq!(kind(refused.last().unwrap()), "Error", "{refused:?}");
    assert!(!config.join("machine-tools/hobby-router.toml").exists());
    assert!(!config.join("tools/my-tools.toml").exists());
}

#[test]
pub(super) fn c30_a_failed_memory_write_keeps_the_library_and_says_so() {
    let (dir, config) = setup("bc-c30-mem");
    // `machine-tools` is a file, so the memory folder cannot be made.
    std::fs::write(config.join("machine-tools"), "not a folder\n").unwrap();
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let messages = raw.exchange(
        json!({"t": "SaveTools", "name": "my-tools", "replace": false, "use_for_machine": true}),
        &["MachineTools"],
    );
    let error = messages.last().unwrap();
    assert_eq!(kind(error), "Error", "{messages:?}");
    assert_eq!(error["code"], json!("save"), "{error}");
    let text = error["text"].as_str().unwrap();
    assert!(
        text.starts_with("the library was saved; remembering it failed:"),
        "{text}"
    );
    assert!(
        config.join("tools/my-tools.toml").is_file(),
        "the library is saved"
    );
}

// ---- criterion 31: Available.machine_tools -----------------------------------------------------------------------

#[test]
pub(super) fn c31_available_lists_the_memory_files_sorted_by_machine_and_leaves_out_a_broken_one() {
    let (dir, config) = setup("bc-c31");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    remember(
        &config,
        "db/sienci-longmill-mk2-30x30.toml",
        &memory_of("my-tools"),
    );
    remember(
        &config,
        "broken-one.toml",
        "format_version = 1\ntools = \"oops\n",
    );
    let mut server = idle(&dir, &config);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    let listed = hello["available"]["machine_tools"]
        .as_array()
        .expect("available.machine_tools")
        .clone();
    assert_eq!(
        listed,
        vec![
            json!({"machine": "db:sienci-longmill-mk2-30x30", "tools": "my-tools"}),
            json!({"machine": "hobby-router", "tools": "hobby-tools"}),
        ],
        "{hello}"
    );
}

// ---- criterion 32: Open with tools -------------------------------------------------------------------------------

#[test]
pub(super) fn c32_open_with_an_unknown_library_answers_error_config_and_with_a_known_one_uses_it() {
    let (dir, config) = setup("bc-c32");
    remember(&config, "hobby-router.toml", &memory_of("hobby-tools"));
    let mut server = idle(&dir, &config);
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let refused = raw.exchange(
        json!({"t": "Open", "machine": "hobby-router", "recording": "3axis-lines.events.txt.gz", "tools": "nope"}),
        &["Hello"],
    );
    let error = refused.last().unwrap();
    assert_eq!(kind(error), "Error", "{refused:?}");
    assert_eq!(error["code"], json!("config"), "{error}");
    let quiet = raw.quiet(Duration::from_millis(300));
    assert!(
        of(&quiet, "Hello").is_empty(),
        "a refused Open starts nothing: {quiet:?}"
    );

    // Open without a library carries none: the server applies the memory.
    let reply = raw.exchange(
        json!({"t": "Open", "machine": "hobby-router", "recording": "3axis-lines.events.txt.gz"}),
        &["Hello"],
    );
    assert_eq!(
        reply.last().unwrap()["config"]["tools"],
        json!("hobby-tools"),
        "{reply:?}"
    );

    // Open with a library picked for this Open only.
    let reply = raw.exchange(
        json!({"t": "Open", "machine": "hobby-router", "recording": "3axis-lines.events.txt.gz", "tools": "probe-tools"}),
        &["Hello"],
    );
    assert_eq!(
        reply.last().unwrap()["config"]["tools"],
        json!("probe-tools"),
        "{reply:?}"
    );
}

// ---- criterion 34: the slots of the memory -----------------------------------------------------------------------

#[test]
pub(super) fn c34_a_memory_slot_is_laid_over_the_magazine_and_a_tool_change_goes_to_it() {
    let (dir, config) = setup("bc-c34");
    remember(
        &config,
        "atc-router.toml",
        &format!(
            "{}\n[[slot]]\nslot = 3\ntool = 5\n",
            memory_of("atc-tools").trim_end()
        ),
    );
    // T 5 at 10 s on a synthetic recording: 16 MHz ticks, 160 000 000 = 10 s.
    let events = dir.join("bc-c34.events.txt");
    std::fs::write(&events, "160000000 T 5\n").unwrap();
    let mut server = Server::start(
        &dir,
        &[
            "--config",
            &config.display().to_string(),
            "--events",
            &events.display().to_string(),
            "--machine",
            "atc-router",
        ],
    );
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    let mut expected = atc_machine_slots();
    expected[2] = (3, 5);
    assert_eq!(slots_of(&hello), expected, "{hello}");
    raw.send(&json!({"t": "Speed", "factor": "max"}));
    raw.send(&json!({"t": "Play"}));
    let messages = raw.quiet(Duration::from_secs(3));
    let change = of(&messages, "ToolChange");
    let first = change.first().expect("a ToolChange for T 5");
    assert_eq!(first["slot"], json!(3), "{first}");
    assert!(
        first["not_in_magazine"].is_null() || first["not_in_magazine"] == json!(false),
        "{first}"
    );
}

// ---- criterion 35: bad slots of the memory are file errors or warnings -------------------------------------------

#[test]
pub(super) fn c35_a_slot_of_the_machine_magazine_that_does_not_exist_is_a_warning_and_is_ignored() {
    let (dir, config) = setup("bc-c35-unknown");
    remember(
        &config,
        "atc-router.toml",
        &format!(
            "{}\n[[slot]]\nslot = 9\ntool = 5\n",
            memory_of("atc-tools").trim_end()
        ),
    );
    let mut server = recorded(&dir, &config, &["--machine", "atc-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    let warnings = hello["warnings"].to_string();
    assert!(warnings.contains("remembered_slot_unknown"), "{warnings}");
    assert!(warnings.contains("atc-router.toml"), "{warnings}");
    assert!(warnings.contains('9'), "{warnings}");
    assert_eq!(
        slots_of(&hello),
        atc_machine_slots(),
        "the entry is ignored: {hello}"
    );
}

#[test]
pub(super) fn c35_any_slot_on_a_manual_machine_is_unknown_to_its_magazine() {
    let (dir, config) = setup("bc-c35-manual");
    remember(
        &config,
        "hobby-router.toml",
        &format!(
            "{}\n[[slot]]\nslot = 1\ntool = 2\n",
            memory_of("hobby-tools").trim_end()
        ),
    );
    let mut server = recorded(&dir, &config, &["--machine", "hobby-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    let warnings = hello["warnings"].to_string();
    assert!(warnings.contains("remembered_slot_unknown"), "{warnings}");
    assert_eq!(
        hello["library"]["name"],
        json!("hobby-tools"),
        "the machine opens: {hello}"
    );
}

#[test]
pub(super) fn c35_a_file_with_a_repeated_slot_is_one_invalid_warning_and_the_machine_opens() {
    let (dir, config) = setup("bc-c35-twice");
    std::fs::create_dir_all(config.join("machine-tools")).unwrap();
    std::fs::copy(
        fixture("machine-tools/slot-twice.toml"),
        config.join("machine-tools/atc-router.toml"),
    )
    .unwrap();
    let mut server = recorded(&dir, &config, &["--machine", "atc-router"]);
    let mut raw = connect(&mut server);
    let hello = hello_of(&mut raw);
    let warnings = hello["warnings"].to_string();
    assert!(warnings.contains("remembered_file_invalid"), "{warnings}");
    assert!(warnings.contains("atc-router.toml:9:"), "{warnings}");
    assert_eq!(slots_of(&hello), atc_machine_slots(), "{hello}");
}

// ---- criterion 36: SetSlots -----------------------------------------------------------------------------------------

pub(super) fn set_slots(pairs: &[(i64, i64)]) -> Value {
    let slots: Vec<Value> = pairs
        .iter()
        .map(|(slot, tool)| json!({"slot": slot, "tool": tool}))
        .collect();
    json!({"t": "SetSlots", "slots": slots})
}

#[test]
pub(super) fn c36_set_slots_changes_the_assignment_restarts_and_marks_it_dirty() {
    let (_server, mut raw, _hello, _config) = atc_run("bc-c36", &[]);
    let mut pairs = atc_machine_slots();
    pairs[2] = (3, 5);
    let messages = raw.exchange(set_slots(&pairs), &["Hello", "Error"]);
    let hello = messages.last().unwrap();
    assert_eq!(kind(hello), "Hello", "{messages:?}");
    assert_eq!(slots_of(hello), pairs, "{hello}");
    assert_eq!(
        hello["machine_tools"]["slots_dirty"],
        json!(true),
        "{hello}"
    );
}

#[test]
pub(super) fn c36_a_slot_the_magazine_lacks_a_tool_outside_one_to_ninety_nine_and_a_repeated_slot_are_refused()
 {
    let (_server, mut raw, _hello, _config) = atc_run("bc-c36-bad", &[]);
    let refusals = [
        ("slot 9 is not in the magazine", set_slots(&[(9, 1)]), "9"),
        ("tool 0", set_slots(&[(3, 0)]), "3"),
        ("tool 100", set_slots(&[(3, 100)]), "3"),
        ("slot 2 twice", set_slots(&[(2, 2), (2, 4)]), "2"),
    ];
    for (label, message, named) in refusals {
        let reply = raw.exchange(message, &["Hello"]);
        let error = reply.last().unwrap();
        assert_eq!(kind(error), "Error", "{label}: {reply:?}");
        assert_eq!(error["code"], json!("tools"), "{label}: {error}");
        assert!(
            error["text"].as_str().unwrap().contains(named),
            "{label}: {error}"
        );
    }
}

#[test]
pub(super) fn c36_a_tool_the_library_lacks_is_accepted_and_warned() {
    let (_server, mut raw, _hello, _config) = atc_run("bc-c36-lacks", &[]);
    let mut pairs = atc_machine_slots();
    pairs[1] = (2, 98);
    let messages = raw.exchange(set_slots(&pairs), &["Hello", "Error"]);
    let hello = messages.last().unwrap();
    assert_eq!(kind(hello), "Hello", "{messages:?}");
    assert!(
        hello["warnings"].to_string().contains("unknown_slot_tool"),
        "{hello}"
    );
}

#[test]
pub(super) fn c36_an_equal_assignment_is_not_an_edit() {
    let (_server, mut raw, _hello, _config) = atc_run("bc-c36-eq", &[]);
    raw.send(&set_slots(&atc_machine_slots()));
    let quiet = raw.quiet(Duration::from_millis(500));
    assert!(
        quiet
            .iter()
            .all(|m| kind(m) != "Hello" && kind(m) != "Error"),
        "an equal assignment sends nothing: {quiet:?}"
    );
}

#[test]
pub(super) fn c36_set_slots_on_a_running_live_run_answers_error_running() {
    let (dir, config) = setup("bc-c36-run");
    let gcode = fixture("grblhal-3axis.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--config",
            &config.display().to_string(),
            "--live",
            "--gcode",
            &gcode.display().to_string(),
            "--firmware",
            &stand_in().display().to_string(),
            "--machine",
            "atc-router",
            "--tools",
            "atc-tools",
        ],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    raw.send(&json!({"t": "Start"}));
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let message = raw.read();
        if kind(&message) == "LiveState" && message["state"] == json!("running") {
            break;
        }
        assert!(Instant::now() < end, "the run never started");
    }
    let mut pairs = atc_machine_slots();
    pairs[2] = (3, 5);
    let refused = raw.exchange(set_slots(&pairs), &["Hello", "Error"]);
    let error = refused.last().unwrap();
    assert_eq!(error["code"], json!("running"), "{refused:?}");
}

// ---- criterion 38: the memory keeps only the changed slots --------------------------------------------------------

#[test]
pub(super) fn c38_use_tools_writes_only_the_changed_slots_and_forget_removes_them_with_the_library()
{
    let (dir, config) = setup("bc-c38");
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "atc-router", "--tools", "atc-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let _ = raw.exchange(
        json!({"t": "SaveTools", "name": "my-tools", "replace": false, "use_for_machine": false}),
        &["Library"],
    );
    let mut pairs = atc_machine_slots();
    pairs[2] = (3, 5);
    let _ = raw.exchange(set_slots(&pairs), &["Hello", "Error"]);
    let used = raw.exchange(json!({"t": "UseTools"}), &["MachineTools"]);
    let reply = used.last().unwrap();
    assert_eq!(kind(reply), "MachineTools", "{used:?}");
    assert_eq!(
        reply["machine_tools"]["slots_dirty"],
        json!(false),
        "{reply}"
    );
    let text = std::fs::read_to_string(config.join("machine-tools/atc-router.toml")).unwrap();
    let memory = parse_machine_tools("written", &text).unwrap();
    assert_eq!(memory.tools, "my-tools", "{text}");
    let changed: Vec<(u32, u32)> = memory.slots.iter().map(|s| (s.slot, s.tool.0)).collect();
    assert_eq!(
        changed,
        vec![(3, 5)],
        "only the changed slot is written: {text}"
    );

    let forgot = raw.exchange(json!({"t": "ForgetTools"}), &["MachineTools"]);
    assert!(forgot.last().unwrap()["machine_tools"]["tools"].is_null());
    assert!(
        !config.join("machine-tools/atc-router.toml").exists(),
        "the memory and its slots are gone"
    );
}

#[test]
pub(super) fn c38_an_assignment_equal_to_the_machine_file_writes_no_slot_entry() {
    let (dir, config) = setup("bc-c38-eq");
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "atc-router", "--tools", "atc-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let _ = raw.exchange(
        json!({"t": "SaveTools", "name": "my-tools", "replace": false, "use_for_machine": false}),
        &["Library"],
    );
    let mut pairs = atc_machine_slots();
    pairs[2] = (3, 5);
    let _ = raw.exchange(set_slots(&pairs), &["Hello", "Error"]);
    let _ = raw.exchange(set_slots(&atc_machine_slots()), &["Hello", "Error"]);
    let _ = raw.exchange(json!({"t": "UseTools"}), &["MachineTools"]);
    let text = std::fs::read_to_string(config.join("machine-tools/atc-router.toml")).unwrap();
    let memory = parse_machine_tools("written", &text).unwrap();
    assert!(
        memory.slots.is_empty(),
        "no [[slot]] for an assignment equal to the machine file: {text}"
    );
    assert!(!text.contains("[[slot]]"), "{text}");
}

#[test]
pub(super) fn c38_reload_drops_an_unsaved_assignment() {
    let (dir, config) = setup("bc-c38-reload");
    let mut server = recorded(
        &dir,
        &config,
        &["--machine", "atc-router", "--tools", "atc-tools"],
    );
    let mut raw = connect(&mut server);
    let _ = hello_of(&mut raw);
    let mut pairs = atc_machine_slots();
    pairs[2] = (3, 5);
    let _ = raw.exchange(set_slots(&pairs), &["Hello", "Error"]);
    let reloaded = raw.exchange(json!({"t": "Reload"}), &["Hello", "Error"]);
    let hello = reloaded.last().unwrap();
    assert_eq!(kind(hello), "Hello", "{reloaded:?}");
    assert_eq!(slots_of(hello), atc_machine_slots(), "{hello}");
    assert_eq!(
        hello["machine_tools"]["slots_dirty"],
        json!(false),
        "{hello}"
    );
}

// ---- criterion 39: the documents ----------------------------------------------------------------------------------

#[test]
pub(super) fn c39_the_config_formats_document_has_the_machine_tools_section_with_its_keys_and_warnings()
 {
    let text = std::fs::read_to_string(root().join("docs/config-formats.md")).unwrap();
    let start = text
        .find("## Machine tools")
        .expect("a Machine tools section");
    let section = &text[start..];
    let end = section[3..].find("\n## ").map_or(section.len(), |i| i + 3);
    let section = &section[..end];
    for word in [
        "machine-tools/",
        "format_version",
        "tools",
        "[[slot]]",
        "generic-3axis",
        "db/",
        "remembered_tools_missing",
        "remembered_file_invalid",
        "remembered_slot_unknown",
    ] {
        assert!(section.contains(word), "the section lacks {word}");
    }
    let readme = std::fs::read_to_string(root().join("README.md")).unwrap();
    assert!(readme.contains("Tools"), "README names the Tools tab");
}
