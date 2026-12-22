//! Tester's black-box acceptance tests of spec a9j7 part A for the binary: criteria 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 19 and
//! 23, plus the edges of the tester playbook the wire can show. Written from the specification before the implementation
//! was read: they talk raw JSON lines, take every field name from the spec or from `Hello`, and work on their own copy of
//! `config/` so that saving never touches the repository.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value,
    clippy::cast_precision_loss
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use machsim_core::config::parse_tools;
use serde_json::{Value, json};

use crate::support::{Server, fixture, root, scratch, stand_in};

/// A raw line client: sends JSON values, reads JSON values, skips `Catalog`.
struct Raw {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
}

fn connect(server: &mut Server) -> Raw {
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

fn kind(message: &Value) -> &str {
    message["t"].as_str().unwrap_or("")
}

impl Raw {
    fn send(&mut self, value: &Value) {
        self.writer
            .write_all(format!("{value}\n").as_bytes())
            .unwrap();
    }

    fn try_read(&mut self, wait: Duration) -> Option<Value> {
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

    fn read(&mut self) -> Value {
        self.try_read(Duration::from_secs(30))
            .expect("no message within 30 s, or the server closed the connection")
    }

    /// The next message of kind `wanted` (or any kind when `wanted` is empty); other messages are skipped.
    fn until(&mut self, wanted: &str) -> Value {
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
            assert!(
                Instant::now() < end,
                "no {wanted} within 60 s, last {message}"
            );
        }
    }

    /// Reads until a message of kind `Error` or of one of `wanted`, and returns it.
    fn until_reply(&mut self, wanted: &[&str]) -> Value {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let message = self.read();
            if kind(&message) == "Error" || wanted.contains(&kind(&message)) {
                return message;
            }
            assert!(Instant::now() < end, "no reply within 60 s");
        }
    }

    /// Every message that arrives within `wait`.
    fn quiet(&mut self, wait: Duration) -> Vec<Value> {
        let mut out = Vec::new();
        while let Some(message) = self.try_read(wait) {
            out.push(message);
        }
        out
    }

    fn reply(&mut self, message: Value, wanted: &[&str]) -> Value {
        self.send(&message);
        self.until_reply(wanted)
    }
}

/// Messages that show a change of the working copy or of the run.
const CHANGE_KINDS: [&str; 5] = ["Hello", "Reset", "Library", "StockDelta", "State"];

fn changes(messages: &[Value]) -> Vec<&Value> {
    messages
        .iter()
        .filter(|m| CHANGE_KINDS.contains(&kind(m)))
        .collect()
}

fn copy_dir(from: &Path, to: &Path) {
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

/// A scratch folder with its own copy of `config/`: `(folder, config)`.
fn config_copy(name: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    (dir, config)
}

fn snapshot(base: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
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

/// A recorded run on `3axis-lines` (the stream of spec b9zd), with an optional library by name.
fn start_recorded(dir: &Path, config: &Path, tools: Option<&str>) -> Server {
    let events = fixture("3axis-lines.events.txt.gz");
    let mut args = vec![
        "--config".to_string(),
        config.display().to_string(),
        "--events".to_string(),
        events.display().to_string(),
    ];
    if let Some(tools) = tools {
        args.push("--tools".to_string());
        args.push(tools.to_string());
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    Server::start(dir, &refs)
}

/// The `Hello` of a fresh connection, and the connection.
fn connect_hello(server: &mut Server) -> (Raw, Value) {
    let mut raw = connect(server);
    let hello = raw.until("Hello");
    (raw, hello)
}

fn hello_tools(hello: &Value) -> Vec<Value> {
    hello["tools"].as_array().unwrap().clone()
}

fn set_tools(title: &str, tools: &[Value]) -> Value {
    json!({"t": "SetTools", "library": {"name": title, "tools": tools}})
}

fn base_tools() -> Vec<Value> {
    vec![
        json!({"number": 1, "name": "Flat end mill 6 mm", "kind": "flat", "diameter": 6, "flutes": 2, "length": 22, "gauge_length": 0}),
        json!({"number": 2, "name": "V-bit 60 degrees", "kind": "v", "diameter": 10, "angle": 60, "flutes": 2, "length": 10, "gauge_length": 0}),
    ]
}

fn with(mut tools: Vec<Value>, index: usize, key: &str, value: Value) -> Vec<Value> {
    tools[index][key] = value;
    tools
}

fn without(mut tools: Vec<Value>, index: usize, key: &str) -> Vec<Value> {
    tools[index].as_object_mut().unwrap().remove(key);
    tools
}

/// The file form of a library, as a hand-written file would have it: keys in the order of `docs/config-formats.md`.
fn library_toml(title: &str, tools: &[Value]) -> String {
    let mut text = format!("format_version = 1\nname = {}\n", json!(title));
    for tool in tools {
        text.push_str("\n[[tool]]\n");
        for key in [
            "number",
            "name",
            "kind",
            "diameter",
            "angle",
            "flutes",
            "length",
            "gauge_length",
        ] {
            if let Some(value) = tool.get(key).filter(|v| !v.is_null()) {
                let rendered = match value {
                    Value::String(s) => json!(s).to_string(),
                    other => other.to_string(),
                };
                writeln!(text, "{key} = {rendered}").unwrap();
            }
        }
    }
    text
}

struct Case {
    label: &'static str,
    key: &'static str,
    title: String,
    tools: Vec<Value>,
}

fn case(label: &'static str, key: &'static str, tools: Vec<Value>) -> Case {
    Case {
        label,
        key,
        title: "Hobby tools".to_string(),
        tools,
    }
}

/// The invalid values of criterion 3, each one tool or title wrong and everything else valid.
fn invalid_cases() -> Vec<Case> {
    let long_name = "n".repeat(65);
    let long_title = "t".repeat(65);
    let mut cases = vec![
        case(
            "number 0",
            "number",
            with(base_tools(), 0, "number", json!(0)),
        ),
        case(
            "number 100",
            "number",
            with(base_tools(), 0, "number", json!(100)),
        ),
        case(
            "duplicate number",
            "number",
            with(base_tools(), 1, "number", json!(1)),
        ),
        case(
            "diameter 0",
            "diameter",
            with(base_tools(), 0, "diameter", json!(0)),
        ),
        case(
            "diameter 100.5",
            "diameter",
            with(base_tools(), 0, "diameter", json!(100.5)),
        ),
        case(
            "V without angle",
            "angle",
            without(base_tools(), 1, "angle"),
        ),
        case("angle 9", "angle", with(base_tools(), 1, "angle", json!(9))),
        case(
            "angle 171",
            "angle",
            with(base_tools(), 1, "angle", json!(171)),
        ),
        case(
            "angle on a flat tool",
            "angle",
            with(base_tools(), 0, "angle", json!(60)),
        ),
        case(
            "flutes 0",
            "flutes",
            with(base_tools(), 0, "flutes", json!(0)),
        ),
        case(
            "flutes 21",
            "flutes",
            with(base_tools(), 0, "flutes", json!(21)),
        ),
        case(
            "flute length 0",
            "length",
            with(base_tools(), 0, "length", json!(0)),
        ),
        case(
            "flute length 500.1",
            "length",
            with(base_tools(), 0, "length", json!(500.1)),
        ),
        case(
            "flute length -1",
            "length",
            with(base_tools(), 0, "length", json!(-1)),
        ),
        case(
            "gauge length -1",
            "gauge_length",
            with(base_tools(), 0, "gauge_length", json!(-1)),
        ),
        case(
            "gauge length 500.1",
            "gauge_length",
            with(base_tools(), 0, "gauge_length", json!(500.1)),
        ),
        case(
            "name empty",
            "name",
            with(base_tools(), 0, "name", json!("")),
        ),
        case(
            "name 65 characters",
            "name",
            with(base_tools(), 0, "name", json!(long_name)),
        ),
        case(
            "name with a line break",
            "name",
            with(base_tools(), 0, "name", json!("a\nb")),
        ),
        case("no tool", "", Vec::new()),
    ];
    cases.push(Case {
        label: "title empty",
        key: "name",
        title: String::new(),
        tools: base_tools(),
    });
    cases.push(Case {
        label: "title 65 characters",
        key: "name",
        title: long_title,
        tools: base_tools(),
    });
    cases
}

#[test]
fn c1_hello_names_the_library_and_its_dirty_flag() {
    let (dir, config) = config_copy("a9j7-hello");
    let mut server = start_recorded(&dir, &config, Some("hobby-tools"));
    let (_raw, hello) = connect_hello(&mut server);
    let library = &hello["library"];
    assert_eq!(library["name"], json!("hobby-tools"), "{hello}");
    assert_eq!(library["title"], json!("Hobby tools"), "{hello}");
    assert_eq!(library["dirty"], json!(false), "{hello}");
    assert_eq!(hello["format_version"], json!(17), "{hello}");

    let dir = scratch("a9j7-hello-none");
    let mut bare = Server::start(
        &dir,
        &[
            "--config",
            config.to_str().unwrap(),
            "--events",
            fixture("3axis-lines.events.txt.gz").to_str().unwrap(),
        ],
    );
    let (_raw, hello) = connect_hello(&mut bare);
    assert_eq!(hello["library"], Value::Null, "no library is null: {hello}");
}

#[test]
fn c2_saved_libraries_equal_the_goldens_byte_for_byte() {
    for (file, golden) in [
        ("hobby-tools", "hobby-tools.canonical.toml"),
        ("atc-tools", "atc-tools.canonical.toml"),
        ("probe-tools", "probe-tools.canonical.toml"),
    ] {
        let (dir, config) = config_copy(&format!("a9j7-g-{file}"));
        let mut server = start_recorded(&dir, &config, Some(file));
        let (mut raw, _hello) = connect_hello(&mut server);
        let name = format!("copy-{file}");
        let saved = raw.reply(
            json!({"t": "SaveTools", "name": name, "replace": false}),
            &["Library"],
        );
        assert_eq!(kind(&saved), "Library", "{file}: {saved}");
        let written = std::fs::read_to_string(config.join(format!("tools/{name}.toml"))).unwrap();
        let expected = std::fs::read_to_string(fixture_tool(golden)).unwrap();
        assert_eq!(
            written, expected,
            "{file}: the written form differs from {golden}"
        );
    }

    // The V-bit with every key (criterion 2): the golden has one tool and the title "Every key".
    let (dir, config) = config_copy("a9j7-g-vbit");
    let mut server = start_recorded(&dir, &config, Some("hobby-tools"));
    let (mut raw, _hello) = connect_hello(&mut server);
    let vbit = json!({"number": 3, "name": "V-bit 60 degrees", "kind": "v", "diameter": 12.5, "angle": 60, "flutes": 2, "length": 10.25, "gauge_length": 31.75});
    let set = raw.reply(set_tools("Every key", &[vbit]), &["Hello"]);
    assert_eq!(kind(&set), "Hello", "{set}");
    let saved = raw.reply(
        json!({"t": "SaveTools", "name": "every-key", "replace": false}),
        &["Library"],
    );
    assert_eq!(kind(&saved), "Library", "{saved}");
    let written = std::fs::read_to_string(config.join("tools/every-key.toml")).unwrap();
    let expected = std::fs::read_to_string(fixture_tool("v-bit-every-key.canonical.toml")).unwrap();
    assert_eq!(written, expected, "the V-bit form differs from its golden");
}

#[test]
fn c3_invalid_values_answer_the_same_text_as_the_file_reader() {
    let (dir, config) = config_copy("a9j7-cases");
    let mut server = start_recorded(&dir, &config, Some("hobby-tools"));
    let (mut raw, _hello) = connect_hello(&mut server);
    for case in invalid_cases() {
        let text = library_toml(&case.title, &case.tools);
        let file_error = match parse_tools("case.toml", &text) {
            Ok(_) => panic!("{}: the file reader accepts it", case.label),
            Err(error) => error.to_string(),
        };
        let reply = raw.reply(set_tools(&case.title, &case.tools), &["Hello", "Library"]);
        assert_eq!(kind(&reply), "Error", "{}: {reply}", case.label);
        assert_eq!(reply["code"], json!("tools"), "{}: {reply}", case.label);
        let wire = reply["text"].as_str().unwrap();
        assert!(
            wire.contains(case.key),
            "{}: the text names {:?}: {wire}",
            case.label,
            case.key
        );
        // The same key and the same limit; the words differ (the wire has `T<n> <key>: `, the file a location and backticks).
        match file_error.find("allowed") {
            Some(at) => assert!(
                wire.ends_with(&file_error[at..]) && wire.contains(case.key),
                "{}: the file says {file_error:?}, the wire {wire:?}",
                case.label
            ),
            None => assert!(
                wire.contains(case.key) || wire.contains("tool"),
                "{}: the file says {file_error:?}, the wire {wire:?}",
                case.label
            ),
        }
        let after = raw.quiet(Duration::from_millis(250));
        assert!(
            changes(&after).is_empty(),
            "{}: a refused SetTools changed the run or the copy: {after:?}",
            case.label
        );
    }
}

#[test]
fn c4_a_changed_diameter_restarts_the_recorded_run_at_zero() {
    let (dir, config) = config_copy("a9j7-rec");
    let mut server = start_recorded(&dir, &config, Some("hobby-tools"));
    let (mut raw, hello0) = connect_hello(&mut server);
    let mut tools = hello_tools(&hello0);
    tools[0]["diameter"] = json!(10);
    raw.send(&set_tools("Hobby tools", &tools));
    let restarted = raw.until("Hello");
    assert_eq!(restarted["library"]["dirty"], json!(true), "{restarted}");
    assert_eq!(
        restarted["tools"][0]["diameter"],
        json!(10.0),
        "{restarted}"
    );
    raw.until("Reset");
    raw.until("StockDelta");
    let state = raw.until("State");
    assert_eq!(state["playing"], json!(false), "{state}");
    assert_eq!(state["at_ns"], json!(0), "{state}");
}

#[test]
fn c4_an_edit_while_the_recording_plays_restarts_it_at_zero() {
    let (dir, config) = config_copy("a9j7-play");
    let mut server = start_recorded(&dir, &config, Some("hobby-tools"));
    let (mut raw, hello0) = connect_hello(&mut server);
    raw.send(&json!({"t": "Play"}));
    let _ = raw.quiet(Duration::from_millis(300));
    let mut tools = hello_tools(&hello0);
    tools[0]["diameter"] = json!(8);
    raw.send(&set_tools("Hobby tools", &tools));
    raw.until("Hello");
    raw.until("Reset");
    let state = raw.until("State");
    assert_eq!(state["at_ns"], json!(0), "{state}");
}

#[test]
fn c5_a_title_change_sends_one_library_message_and_an_equal_one_sends_nothing() {
    let (dir, config) = config_copy("a9j7-title");
    let mut server = start_recorded(&dir, &config, Some("hobby-tools"));
    let (mut raw, hello0) = connect_hello(&mut server);
    let loaded = hello_tools(&hello0);
    raw.send(&set_tools("Hobby tools two", &loaded));
    let library = raw.until("Library");
    assert_eq!(library["library"]["dirty"], json!(true), "{library}");
    let after = raw.quiet(Duration::from_millis(400));
    assert!(
        changes(&after)
            .iter()
            .all(|m| kind(m) != "Reset" && kind(m) != "Hello"),
        "a title change restarted the run: {after:?}"
    );
    raw.send(&set_tools("Hobby tools two", &loaded));
    let equal = raw.quiet(Duration::from_millis(400));
    assert!(
        changes(&equal).is_empty(),
        "equal values were answered: {equal:?}"
    );
}

#[test]
fn c6_live_setup_restarts_and_a_running_run_refuses() {
    let (dir, config) = config_copy("a9j7-live");
    let gcode = fixture("grblhal-3axis.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--config",
            config.to_str().unwrap(),
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--firmware",
            stand_in().to_str().unwrap(),
            "--tools",
            "hobby-tools",
        ],
    );
    let (mut raw, hello0) = connect_hello(&mut server);
    let mut tools = hello_tools(&hello0);
    tools[1]["gauge_length"] = json!(35);
    raw.send(&set_tools("Hobby tools", &tools));
    let restarted = raw.until("Hello");
    assert_eq!(
        restarted["tools"][1]["gauge_length"],
        json!(35.0),
        "{restarted}"
    );
    raw.send(&json!({"t": "Start"}));
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let message = raw.read();
        if kind(&message) == "LiveState" && message["state"] == json!("running") {
            break;
        }
        assert!(Instant::now() < end, "the run never started");
    }
    let refused = raw.reply(set_tools("Hobby tools", &tools), &["Hello"]);
    assert_eq!(refused["code"], json!("running"), "{refused}");
    assert!(
        refused["text"]
            .as_str()
            .unwrap()
            .contains("stop the run to change the tools"),
        "{refused}"
    );
    let refused = raw.reply(json!({"t": "NewTools"}), &["Hello"]);
    assert_eq!(refused["code"], json!("running"), "{refused}");
}

#[test]
fn c7_new_tools_starts_one_flat_tool_and_set_tools_needs_a_library_first() {
    let (dir, config) = config_copy("a9j7-new");
    let mut server = start_recorded(&dir, &config, None);
    let (mut raw, hello0) = connect_hello(&mut server);
    assert_eq!(hello0["library"], Value::Null, "{hello0}");
    let refused = raw.reply(set_tools("Anything", &base_tools()), &["Hello"]);
    assert_eq!(refused["code"], json!("tools"), "{refused}");
    assert_eq!(
        refused["text"],
        json!("no library: start one with New"),
        "{refused}"
    );
    raw.send(&json!({"t": "NewTools"}));
    let new = raw.until("Hello");
    assert_eq!(new["library"]["name"], Value::Null, "{new}");
    assert_eq!(new["library"]["title"], json!("New library"), "{new}");
    assert_eq!(new["library"]["dirty"], json!(true), "{new}");
    let tools = hello_tools(&new);
    assert_eq!(tools.len(), 1, "{new}");
    assert_eq!(tools[0]["number"], json!(1), "{new}");
    assert_eq!(tools[0]["kind"], json!("flat"), "{new}");
    assert_eq!(tools[0]["diameter"], json!(6.0), "{new}");
    assert_eq!(tools[0]["name"], json!("Flat end mill 6 mm"), "{new}");
}

#[test]
fn c8_save_creates_the_file_and_lists_it_and_configure_loads_equal_values() {
    let (dir, config) = config_copy("a9j7-save");
    let mut server = start_recorded(&dir, &config, Some("hobby-tools"));
    let (mut raw, hello0) = connect_hello(&mut server);
    let before = snapshot(&config);
    let saved = raw.reply(
        json!({"t": "SaveTools", "name": "my-tools", "replace": false}),
        &["Library"],
    );
    assert_eq!(kind(&saved), "Library", "{saved}");
    assert_eq!(saved["library"]["name"], json!("my-tools"), "{saved}");
    assert_eq!(saved["library"]["dirty"], json!(false), "{saved}");
    let listed: Vec<&str> = saved["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(listed.contains(&"my-tools"), "{saved}");
    let mut sorted = listed.clone();
    sorted.sort_unstable();
    assert_eq!(listed, sorted, "available.tools is sorted: {saved}");
    let after = snapshot(&config);
    assert!(
        after.keys().all(
            |k| Path::new(k).extension().is_some_and(|e| e == "toml") || before.contains_key(k)
        ),
        "a temporary file is left behind: {:?}",
        after.keys().collect::<Vec<_>>()
    );
    let written = std::fs::read_to_string(config.join("tools/my-tools.toml")).unwrap();
    assert!(written.starts_with("format_version = 1\n"), "{written}");
    raw.send(&json!({"t": "Configure", "tools": "my-tools"}));
    let loaded = raw.until("Hello");
    assert_eq!(loaded["library"]["name"], json!("my-tools"), "{loaded}");
    assert_eq!(hello_tools(&loaded), hello_tools(&hello0), "values differ");
    assert_eq!(loaded["library"]["dirty"], json!(false), "{loaded}");
}

#[test]
fn c8_names_outside_the_rule_write_nothing_and_an_unwritable_folder_keeps_the_copy_dirty() {
    let (dir, config) = config_copy("a9j7-names");
    let mut server = start_recorded(&dir, &config, Some("hobby-tools"));
    let (mut raw, hello0) = connect_hello(&mut server);
    let loaded = hello_tools(&hello0);
    let before = snapshot(&config);
    for name in ["../x", "My Tools", "", &"a".repeat(65)] {
        let reply = raw.reply(
            json!({"t": "SaveTools", "name": name, "replace": false}),
            &["Library"],
        );
        assert_eq!(kind(&reply), "Error", "name {name:?}: {reply}");
        assert_eq!(reply["code"], json!("save"), "name {name:?}: {reply}");
    }
    assert_eq!(snapshot(&config), before, "a refused name wrote a file");

    // Unwritable folder: needs a user who is not root; the folder is restored afterwards.
    let tools_dir = config.join("tools");
    raw.send(&set_tools("Edited", &loaded));
    raw.until("Library");
    let mode = std::fs::metadata(&tools_dir).unwrap().permissions();
    std::fs::set_permissions(&tools_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let reply = raw.reply(
        json!({"t": "SaveTools", "name": "blocked", "replace": false}),
        &["Library"],
    );
    std::fs::set_permissions(&tools_dir, mode).unwrap();
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let uid = status
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap()
        .to_string();
    if uid == "0" {
        // Root writes into a read-only folder; the refusal cannot be shown here.
        return;
    }
    assert_eq!(kind(&reply), "Error", "{reply}");
    assert_eq!(reply["code"], json!("save"), "{reply}");
    assert!(
        !tools_dir.join("blocked.toml").exists(),
        "a file was written into the unwritable folder"
    );
    let job = raw.reply(json!({"t": "SaveJob", "name": "after-block"}), &["Job"]);
    assert_eq!(
        job["code"],
        json!("save"),
        "the copy is no longer dirty: {job}"
    );
}

#[test]
fn c9_an_existing_file_refuses_without_replace_even_when_created_after_hello() {
    let (dir, config) = config_copy("a9j7-exists");
    let mut server = start_recorded(&dir, &config, Some("hobby-tools"));
    let (mut raw, _hello) = connect_hello(&mut server);
    let first = raw.reply(
        json!({"t": "SaveTools", "name": "my-tools", "replace": false}),
        &["Library"],
    );
    assert_eq!(kind(&first), "Library", "{first}");
    let second = raw.reply(
        json!({"t": "SaveTools", "name": "my-tools", "replace": false}),
        &["Library"],
    );
    assert_eq!(second["code"], json!("save"), "{second}");
    assert!(
        second["text"]
            .as_str()
            .unwrap()
            .ends_with("the file exists"),
        "{second}"
    );

    std::fs::write(config.join("tools/later.toml"), "not a library\n").unwrap();
    let late = raw.reply(
        json!({"t": "SaveTools", "name": "later", "replace": false}),
        &["Library"],
    );
    assert_eq!(late["code"], json!("save"), "{late}");
    assert!(
        late["text"].as_str().unwrap().ends_with("the file exists"),
        "{late}"
    );
    assert_eq!(
        std::fs::read_to_string(config.join("tools/later.toml")).unwrap(),
        "not a library\n",
        "a refused save changed the file"
    );
    let replaced = raw.reply(
        json!({"t": "SaveTools", "name": "later", "replace": true}),
        &["Library"],
    );
    assert_eq!(kind(&replaced), "Library", "{replaced}");
    assert!(
        std::fs::read_to_string(config.join("tools/later.toml"))
            .unwrap()
            .starts_with("format_version = 1\n"),
        "replace true did not write the library"
    );
}

#[test]
fn c10_a_dirty_or_unnamed_library_refuses_save_job_and_save_setup() {
    let (dir, config) = config_copy("a9j7-job");
    let mut server = start_recorded(&dir, &config, Some("hobby-tools"));
    let (mut raw, hello0) = connect_hello(&mut server);
    raw.send(&set_tools("Edited", &hello_tools(&hello0)));
    raw.until("Library");
    for message in [
        json!({"t": "SaveJob", "name": "job-a"}),
        json!({"t": "SaveSetup", "name": "setup-a", "replace": false}),
    ] {
        let reply = raw.reply(message.clone(), &["Job", "SetupSaved"]);
        assert_eq!(reply["code"], json!("save"), "{message}: {reply}");
        assert!(
            reply["text"]
                .as_str()
                .unwrap()
                .contains("the tool library has unsaved changes: save it first"),
            "{message}: {reply}"
        );
    }
    assert!(
        !config.join("jobs/job-a.toml").exists(),
        "a refused job was written"
    );
    assert!(
        !config.join("scenarios/setup-a.toml").exists(),
        "a refused setup was written"
    );
    let saved = raw.reply(
        json!({"t": "SaveTools", "name": "my-tools", "replace": false}),
        &["Library"],
    );
    assert_eq!(kind(&saved), "Library", "{saved}");
    raw.send(&json!({"t": "SaveJob", "name": "job-a"}));
    // The first `Job` may be the one that follows the library's new name (the job now names it); the saved job has the name.
    let job = loop {
        let message = raw.until_reply(&["Job"]);
        assert_eq!(kind(&message), "Job", "{message}");
        if message["job"]["name"] == json!("job-a") {
            break message;
        }
    };
    assert_eq!(job["job"]["dirty"], json!(false), "{job}");
    let text = std::fs::read_to_string(config.join("jobs/job-a.toml")).unwrap();
    assert!(text.contains("tools = \"my-tools\""), "{text}");
}

#[test]
fn c10_a_library_never_saved_refuses_save_job() {
    let (dir, config) = config_copy("a9j7-unnamed");
    let mut server = start_recorded(&dir, &config, None);
    let (mut raw, _hello) = connect_hello(&mut server);
    raw.send(&json!({"t": "NewTools"}));
    raw.until("Hello");
    let reply = raw.reply(json!({"t": "SaveJob", "name": "unnamed"}), &["Job"]);
    assert_eq!(reply["code"], json!("save"), "{reply}");
    assert!(
        reply["text"]
            .as_str()
            .unwrap()
            .contains("the tool library has unsaved changes: save it first"),
        "{reply}"
    );
    assert!(!config.join("jobs/unnamed.toml").exists());
}

#[test]
fn c11_reload_and_configure_replace_a_dirty_copy_by_the_files() {
    let (dir, config) = config_copy("a9j7-reload");
    let mut server = start_recorded(&dir, &config, Some("hobby-tools"));
    let (mut raw, hello0) = connect_hello(&mut server);
    raw.send(&set_tools("Edited", &hello_tools(&hello0)));
    raw.until("Library");
    raw.send(&json!({"t": "Reload"}));
    let reloaded = raw.until("Hello");
    assert_eq!(reloaded["library"]["dirty"], json!(false), "{reloaded}");
    assert_eq!(
        reloaded["library"]["title"],
        json!("Hobby tools"),
        "{reloaded}"
    );
    assert_eq!(hello_tools(&reloaded), hello_tools(&hello0), "{reloaded}");

    raw.send(&set_tools("Edited again", &hello_tools(&hello0)));
    raw.until("Library");
    raw.send(&json!({"t": "Configure", "tools": "hobby-tools"}));
    let configured = raw.until("Hello");
    assert_eq!(configured["library"]["dirty"], json!(false), "{configured}");
    assert_eq!(
        configured["library"]["title"],
        json!("Hobby tools"),
        "{configured}"
    );
}

#[test]
fn c19_a_save_onto_the_shipped_file_changes_only_the_changed_value() {
    let (dir, config) = config_copy("a9j7-probe");
    let original = std::fs::read_to_string(config.join("tools/probe-tools.toml")).unwrap();
    let mut server = start_recorded(&dir, &config, Some("probe-tools"));
    let (mut raw, hello0) = connect_hello(&mut server);
    let mut tools = hello_tools(&hello0);
    tools[0]["diameter"] = json!(8);
    raw.send(&set_tools("Probe tools", &tools));
    raw.until("Hello");
    let saved = raw.reply(
        json!({"t": "SaveTools", "name": "probe-tools", "replace": true}),
        &["Library"],
    );
    assert_eq!(kind(&saved), "Library", "{saved}");
    let written = std::fs::read_to_string(config.join("tools/probe-tools.toml")).unwrap();
    let golden = std::fs::read_to_string(fixture_tool("probe-tools.diameter-8.toml")).unwrap();
    assert_eq!(
        written, golden,
        "the diameter-8 save differs from the golden"
    );
    let old: Vec<&str> = original.lines().collect();
    let new: Vec<&str> = written.lines().collect();
    assert_eq!(old.len(), new.len(), "the line count changed");
    let changed: Vec<(&str, &str)> = old
        .iter()
        .zip(new.iter())
        .filter(|(a, b)| a != b)
        .map(|(a, b)| (*a, *b))
        .collect();
    assert_eq!(changed.len(), 1, "more than one line changed: {changed:?}");
    assert!(changed[0].1.contains("diameter = 8"), "{changed:?}");
    assert!(
        written.contains("# gauge_length: from the spindle's gauge line"),
        "a comment was lost"
    );

    // A deleted tool: its table and the comments directly above it go.
    let mut tools = hello_tools(&hello0);
    tools.remove(0);
    raw.send(&set_tools("Probe tools", &tools));
    raw.until("Hello");
    let saved = raw.reply(
        json!({"t": "SaveTools", "name": "probe-tools", "replace": true}),
        &["Library"],
    );
    assert_eq!(kind(&saved), "Library", "{saved}");
    let deleted = std::fs::read_to_string(config.join("tools/probe-tools.toml")).unwrap();
    let golden = std::fs::read_to_string(fixture_tool("probe-tools.deleted-t1.toml")).unwrap();
    assert_eq!(
        deleted, golden,
        "the deleted-T1 save differs from the golden"
    );

    // An added tool: appended after the last tool, every byte before it kept.
    let mut tools = hello_tools(&hello0);
    tools.remove(0);
    tools.push(json!({"number": 3, "name": "Flat end mill 4 mm", "kind": "flat", "diameter": 4, "flutes": 2, "length": 12, "gauge_length": 0}));
    raw.send(&set_tools("Probe tools", &tools));
    raw.until("Hello");
    let saved = raw.reply(
        json!({"t": "SaveTools", "name": "probe-tools", "replace": true}),
        &["Library"],
    );
    assert_eq!(kind(&saved), "Library", "{saved}");
    let added = std::fs::read_to_string(config.join("tools/probe-tools.toml")).unwrap();
    assert!(
        added.starts_with(&deleted),
        "the earlier text is not kept:\n{added}"
    );
    assert!(added.contains("number = 3"), "{added}");
}

fn fixture_tool(name: &str) -> PathBuf {
    root().join("tests/fixtures/tool-library").join(name)
}

#[test]
fn c19_comments_above_inline_and_at_the_end_survive_a_save() {
    let (dir, config) = config_copy("a9j7-comments");
    let text = "format_version = 1\nname = \"Commented\"\n\n# above tool 1\n[[tool]]\nnumber = 1  # inline on number\nname = \"Flat 6\"\nkind = \"flat\"\ndiameter = 6  # inline on diameter\nflutes = 2\n\n[[tool]]\nnumber = 2\nname = \"Flat 3\"\nkind = \"flat\"\ndiameter = 3\n\n# the end comment\n";
    std::fs::write(config.join("tools/commented.toml"), text).unwrap();
    let mut server = start_recorded(&dir, &config, Some("commented"));
    let (mut raw, hello0) = connect_hello(&mut server);
    let mut tools = hello_tools(&hello0);
    tools[0]["diameter"] = json!(8);
    raw.send(&set_tools("Commented", &tools));
    raw.until("Hello");
    let saved = raw.reply(
        json!({"t": "SaveTools", "name": "commented", "replace": true}),
        &["Library"],
    );
    assert_eq!(kind(&saved), "Library", "{saved}");
    let written = std::fs::read_to_string(config.join("tools/commented.toml")).unwrap();
    for comment in ["# above tool 1", "# inline on number", "# the end comment"] {
        assert!(written.contains(comment), "{comment} is lost:\n{written}");
    }
    let changed: Vec<(&str, &str)> = text
        .lines()
        .zip(written.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(text.lines().count(), written.lines().count(), "{written}");
    assert_eq!(changed.len(), 1, "{changed:?}");
    assert!(changed[0].1.contains("diameter = 8"), "{changed:?}");
    assert!(
        changed[0].1.contains("# inline on diameter"),
        "the inline comment moved: {changed:?}"
    );
}

#[test]
fn c19_a_file_edited_on_disk_is_replaced_by_a_save_the_app_made() {
    let (dir, config) = config_copy("a9j7-disk");
    let mut server = start_recorded(&dir, &config, Some("hobby-tools"));
    let (mut raw, hello) = connect_hello(&mut server);
    let path = config.join("tools/hobby-tools.toml");
    let mut edited = std::fs::read_to_string(&path).unwrap();
    edited.push_str("# edited in a text editor after the load\n");
    std::fs::write(&path, edited).unwrap();
    raw.send(&set_tools("Hobby 2", &hello_tools(&hello)));
    raw.until("Library");
    let saved = raw.reply(
        json!({"t": "SaveTools", "name": "hobby-tools", "replace": true}),
        &["Library"],
    );
    assert_eq!(
        kind(&saved),
        "Library",
        "a save of the own name was refused: {saved}"
    );
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(written.contains("name = \"Hobby 2\""), "{written}");
}

#[test]
fn c23_a_99_tool_library_streams_within_the_cpu_ceiling_at_max_speed() {
    let (dir, config) = config_copy("a9j7-cpu");
    let mut text = String::from("format_version = 1\nname = \"Big\"\n");
    for number in 1..=99 {
        write!(
            text,
            "\n[[tool]]\nnumber = {number}\nname = \"Tool {number}\"\nkind = \"flat\"\ndiameter = 3\nflutes = 2\nlength = 10\n"
        )
        .unwrap();
    }
    std::fs::write(config.join("tools/big-tools.toml"), text).unwrap();
    let events = fixture("3axis-fast-a.events.txt.gz");
    let mut server = Server::start(
        &dir,
        &[
            "--config",
            config.to_str().unwrap(),
            "--events",
            events.to_str().unwrap(),
            "--tools",
            "big-tools",
        ],
    );
    let (mut raw, hello0) = connect_hello(&mut server);
    assert_eq!(hello_tools(&hello0).len(), 99, "{hello0}");
    raw.send(&json!({"t": "Speed", "factor": "max"}));
    let before = server.cpu_seconds();
    raw.send(&json!({"t": "Play"}));
    raw.until("Ended");
    let used = server.cpu_seconds() - before;
    assert!(
        used <= 4.4,
        "streaming 99 tools took {used:.2} s of server CPU, the ceiling is 4.4 s"
    );
}

#[test]
fn c21_the_config_formats_document_says_the_app_writes_the_tool_library() {
    let text = std::fs::read_to_string(root().join("docs/config-formats.md")).unwrap();
    let lower = text.to_lowercase();
    assert!(text.contains("Tool library"), "no Tool library section");
    assert!(
        lower.contains("the app writes") || lower.contains("written by the app"),
        "the document does not say that the app writes the library"
    );
}
