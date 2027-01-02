//! Acceptance tests of spec ed3f part A (`specs/ed3f-configuration-files-and-tool-changer/`) through the
//! `machsim-server` binary and its JSON lines stream only. Written from the spec and the shipped files
//! before reading the implementation; expected values are written by hand. Criterion numbers refer to
//! the spec. Every server line is also decoded with `machsim_core::stream::decode_server` at format 3.
//! Not here: criteria 8 and 22 (CPU timing), the live part of 17 and 20 (needs the firmware), 23 to 29
//! (the app), and criterion 4's line numbers for the `travel_min >= travel_max` case (see that test).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::needless_pass_by_value
)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use machsim_core::stream::decode_server;
use serde_json::{Value, json};

const PINE: &str = r##"format_version = 1
name = "Pine"
color = "#d8b27a"

[stock]
x0 = 0
y0 = 0
x1 = 100
y1 = 60
thickness = 20
cell = 0.5
# Spec mr92 part B: a blank without `top_z` lies on the table (here Z -100); the program cuts at Z 0, so the blank says so.
top_z = 0
"##;

// Lines: 1 format_version, 5 x steps, 7 x travel_max, 14 [axis.z], 20 kind, 21 change_time_s.
const MANUAL5: &str = r#"format_version = 1
name = "test-machine"

[axis.x]
steps_per_mm = 250
travel_min = 0
travel_max = 300

[axis.y]
steps_per_mm = 250
travel_min = 0
travel_max = 200

[axis.z]
steps_per_mm = 250
travel_min = -100
travel_max = 0

[changer]
kind = "manual"
change_time_s = 5
"#;

// Lines: 4 flat 6 (number 1), 10 number 2 flat 3.
const TOOLS: &str = r#"format_version = 1
name = "test-tools"

[[tool]]
number = 1
name = "flat 6"
kind = "flat"
diameter = 6

[[tool]]
number = 2
name = "flat 3"
kind = "flat"
diameter = 3
"#;

const MACHINE_NAME: &str = "test-machine.toml";
const TOOLS_NAME: &str = "test-tools.toml";
const MATERIAL_NAME: &str = "test-material.toml";

// Lines 27 to 36: the third slot repeats slot 2 on line 36.
const MAGAZINE: &str = r#"format_version = 1
name = "test-machine"

[axis.x]
steps_per_mm = 250
travel_min = 0
travel_max = 600

[axis.y]
steps_per_mm = 250
travel_min = 0
travel_max = 400

[axis.z]
steps_per_mm = 250
travel_min = -120
travel_max = 0

[changer]
kind = "magazine"
change_time_s = 8
rack_x = 150
rack_y = 380
rack_z = -40
pitch = 50

[[changer.slot]]
slot = 1
tool = 1

[[changer.slot]]
slot = 2
tool = 2

[[changer.slot]]
slot = 2
tool = 3
"#;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn stdin_min() -> PathBuf {
    repo().join("tests/fixtures/stdin-min.events.txt")
}

fn fixture_gz(name: &str) -> PathBuf {
    repo().join("tests/fixtures").join(name)
}

fn shipped() -> PathBuf {
    repo().join("config")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ed3f-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A config folder with the three test files under the names `test-machine`, `test-tools`, `test-material`.
fn config_dir(name: &str, machine: &str, tools: &str, material: &str) -> PathBuf {
    let cfg = scratch(name).join("config");
    write(&cfg.join("machines/test-machine.toml"), machine);
    write(&cfg.join("tools/test-tools.toml"), tools);
    write(&cfg.join("materials/test-material.toml"), material);
    cfg
}

fn events_file(dir: &Path, name: &str, lines: &[String]) -> PathBuf {
    let path = dir.join(name);
    write(&path, &(lines.join("\n") + "\n"));
    path
}

fn argv(cfg: &Path, machine: &str, tools: &str, material: &str, events: &Path) -> Vec<String> {
    vec![
        "--config".into(),
        cfg.display().to_string(),
        "--machine".into(),
        machine.into(),
        "--tools".into(),
        tools.into(),
        "--material".into(),
        material.into(),
        "--events".into(),
        events.display().to_string(),
    ]
}

fn test_argv(cfg: &Path, events: &Path) -> Vec<String> {
    argv(cfg, "test-machine", "test-tools", "test-material", events)
}

fn mutate(base: &str, from: &str, to: &str) -> String {
    assert_eq!(
        base.matches(from).count(),
        1,
        "mutation target {from:?} must occur once"
    );
    base.replacen(from, to, 1)
}

/// A `machsim-server` process; killed when dropped.
struct Srv {
    child: Child,
    socket: PathBuf,
}

impl Srv {
    fn start(dir: &Path, args: &[String]) -> Srv {
        let socket = dir.join("s.sock");
        let child = Command::new(env!("CARGO_BIN_EXE_machsim-server"))
            .args(args)
            .arg("--socket")
            .arg(&socket)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Srv { child, socket }
    }

    fn connect(&mut self) -> Raw {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(stream) = UnixStream::connect(&self.socket) {
                return Raw::new(stream);
            }
            assert!(
                self.child.try_wait().unwrap().is_none(),
                "the server exited early"
            );
            assert!(Instant::now() < end, "the server never listened");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Connects after a client has left, and returns the new connection with its first message. The server ends the old
    /// session when it notices the leaving, and answers `Error busy` until then: that is its one-client rule, so the
    /// answer is waited out here (#74: this race made `c19` fail under load).
    fn connect_after_leaving(&mut self) -> (Raw, Value) {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let mut raw = self.connect();
            let first = raw.next();
            if !(first["t"] == "Error" && first["code"] == "busy") {
                return (raw, first);
            }
            assert!(Instant::now() < end, "the server stayed busy");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits for the process to exit; returns its status and stderr.
    fn wait_exit(&mut self) -> (ExitStatus, String) {
        let end = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < end, "the server did not exit");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut stderr = String::new();
        std::io::Read::read_to_string(self.child.stderr.as_mut().unwrap(), &mut stderr).unwrap();
        (status, stderr)
    }
}

impl Drop for Srv {
    fn drop(&mut self) {
        crate::reap::kill_tree(&mut self.child);
    }
}

/// A socket client that speaks raw JSON lines. Every line must also decode at format 3.
struct Raw {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
}

impl Raw {
    fn new(stream: UnixStream) -> Raw {
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        Raw {
            reader: BufReader::new(stream.try_clone().unwrap()),
            writer: stream,
        }
    }

    fn send(&mut self, message: &Value) {
        self.writer
            .write_all(format!("{message}\n").as_bytes())
            .unwrap();
    }

    fn next_within(&mut self, wait: Duration) -> Option<Value> {
        self.reader.get_ref().set_read_timeout(Some(wait)).unwrap();
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => {
                let decoded = decode_server(3, &line);
                assert!(
                    decoded.is_ok(),
                    "the server line does not decode at format 3: {line} ({:?})",
                    decoded.err()
                );
                Some(serde_json::from_str(&line).unwrap())
            }
        }
    }

    fn next(&mut self) -> Value {
        self.next_within(Duration::from_secs(30))
            .expect("no message, or the server closed the connection")
    }

    /// Messages until `Ended`, the last one included.
    fn until_ended(&mut self) -> Vec<Value> {
        let mut out = Vec::new();
        loop {
            let message = self.next();
            let done = message["t"] == "Ended";
            out.push(message);
            if done {
                return out;
            }
        }
    }

    /// Everything that arrives within `wait`.
    fn collect_for(&mut self, wait: Duration) -> Vec<Value> {
        let end = Instant::now() + wait;
        let mut out = Vec::new();
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match self.next_within(left) {
                Some(message) => out.push(message),
                None => break,
            }
        }
        out
    }

    /// Messages until the first one of type `t`, that one included: waits for the answer, never for the clock.
    fn until_type(&mut self, t: &str) -> Vec<Value> {
        let mut out = Vec::new();
        loop {
            let message = self.next();
            let done = message["t"] == t;
            out.push(message);
            if done {
                return out;
            }
        }
    }

    fn play_max(&mut self) {
        self.send(&json!({"t": "Speed", "factor": "max"}));
        self.send(&json!({"t": "Play"}));
    }
}

fn of(messages: &[Value], t: &str) -> Vec<Value> {
    messages.iter().filter(|m| m["t"] == t).cloned().collect()
}

/// `(at_ns, [x, y, z])` of every Position message.
fn positions(messages: &[Value]) -> Vec<(i64, [f64; 3])> {
    of(messages, "Position")
        .iter()
        .map(|m| {
            (
                m["at_ns"].as_i64().unwrap(),
                [
                    m["x"].as_f64().unwrap(),
                    m["y"].as_f64().unwrap(),
                    m["z"].as_f64().unwrap(),
                ],
            )
        })
        .collect()
}

fn tokens(path: &str) -> Vec<String> {
    path.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn leaves(value: &Value, path: &str, out: &mut Vec<(String, Value)>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let next = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                leaves(child, &next, out);
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                leaves(child, &format!("{path}.{index}"), out);
            }
        }
        other => out.push((path.to_string(), other.clone())),
    }
}

/// The first leaf whose path names contain every word (`["changer", "kind"]` finds `changer.kind`,
/// `changer.change_time_ns`, `axis.x.travel_min`...). Tolerant to the nesting, strict on the words.
fn leaf(value: &Value, words: &[&str]) -> Option<Value> {
    let mut all = Vec::new();
    leaves(value, "", &mut all);
    all.into_iter()
        .find(|(path, _)| {
            let t = tokens(path);
            words.iter().all(|w| t.iter().any(|x| x == w))
        })
        .map(|(_, v)| v)
}

/// The object (anywhere below `value`) whose `number` is `n`.
fn tool_entry(hello: &Value, n: i64) -> Value {
    fn find(v: &Value, n: i64) -> Option<Value> {
        match v {
            Value::Object(map) if map.get("number").and_then(Value::as_i64) == Some(n) => {
                Some(v.clone())
            }
            Value::Object(map) => map.values().find_map(|c| find(c, n)),
            Value::Array(items) => items.iter().find_map(|c| find(c, n)),
            _ => None,
        }
    }
    find(&hello["tools"], n).unwrap_or_else(|| panic!("no tool {n} in Hello.tools: {hello}"))
}

fn ns_value(v: &Value) -> i64 {
    v.as_i64().unwrap_or_else(|| panic!("not an integer: {v}"))
}

fn tool_of(message: &Value) -> Option<i64> {
    leaf(message, &["tool"])
        .or_else(|| leaf(message, &["number"]))
        .and_then(|v| v.as_i64())
}

const SEC: i64 = 1_000_000_000;

// ---------- criteria 1 to 3: the shipped examples ----------

#[test]
fn c1_every_shipped_file_loads_in_every_combination() {
    let dir = scratch("c1-combos");
    for machine in ["hobby-router", "atc-router"] {
        for tools in ["hobby-tools", "atc-tools"] {
            for material in ["pine", "acrylic"] {
                let args = argv(&shipped(), machine, tools, material, &stdin_min());
                let mut srv = Srv::start(&dir, &args);
                let mut c = srv.connect();
                let hello = c.next();
                assert_eq!(hello["t"], "Hello", "{machine}/{tools}/{material}");
                assert_eq!(hello["config"]["machine"], machine);
                assert_eq!(hello["config"]["tools"], tools);
                assert_eq!(hello["config"]["material"], material);
            }
        }
    }
}

#[test]
fn c1_every_documented_key_occurs_in_a_shipped_file() {
    let doc = std::fs::read_to_string(repo().join("docs/config-formats.md")).unwrap();
    let mut shipped_text = String::new();
    for sub in ["machines", "tools", "materials", "jobs"] {
        for entry in std::fs::read_dir(shipped().join(sub)).unwrap() {
            shipped_text += &std::fs::read_to_string(entry.unwrap().path()).unwrap();
        }
    }
    let keys: Vec<String> = doc
        .lines()
        .filter(|l| l.starts_with("| `"))
        .map(|l| l.split('`').nth(1).unwrap().to_string())
        .collect();
    assert!(
        keys.len() >= 20,
        "the key tables of the doc were not found: {keys:?}"
    );
    let mut missing = Vec::new();
    for key in &keys {
        let table = shipped_text.contains(&format!("[{key}]"))
            || shipped_text.contains(&format!("[[{key}]]"));
        let assigned = shipped_text.lines().any(|l| {
            let l = l.trim_start();
            l.starts_with(&format!("{key} ")) || l.starts_with(&format!("{key}="))
        });
        if !(table || assigned) {
            missing.push(key.clone());
        }
    }
    assert!(
        missing.is_empty(),
        "documented keys no shipped file uses: {missing:?}"
    );
}

#[test]
fn c2_hobby_router_has_its_travel_and_a_manual_changer_without_wait() {
    let dir = scratch("c2-hobby");
    let args = argv(
        &shipped(),
        "hobby-router",
        "hobby-tools",
        "pine",
        &stdin_min(),
    );
    let mut srv = Srv::start(&dir, &args);
    let hello = srv.connect().next();
    let axes = &hello["machine"]["axes"];
    for (index, min, max) in [(0, 0.0, 300.0), (1, 0.0, 180.0), (2, -60.0, 0.0)] {
        assert_eq!(axes[index]["min"].as_f64(), Some(min), "axis {index} min");
        assert_eq!(axes[index]["max"].as_f64(), Some(max), "axis {index} max");
    }
    assert_eq!(leaf(&hello["changer"], &["kind"]).unwrap(), "manual");
    let change = leaf(&hello["changer"], &["change", "time"]).expect("a change time");
    assert!(
        change.as_f64() == Some(0.0),
        "change time of the manual example: {change}"
    );
}

#[test]
fn c2_atc_router_is_a_magazine_of_six_slots_with_8_s_change_time() {
    let dir = scratch("c2-atc");
    let args = argv(
        &crate::support::config_with_ed3f_atc("c2-atc-config"),
        "atc-router",
        "atc-tools",
        "acrylic",
        &stdin_min(),
    );
    let mut srv = Srv::start(&dir, &args);
    let hello = srv.connect().next();
    assert_eq!(leaf(&hello["changer"], &["kind"]).unwrap(), "magazine");
    let change = leaf(&hello["changer"], &["change", "time"]).expect("a change time");
    let seconds = change.as_f64().unwrap();
    assert!(
        (seconds - 8.0).abs() < 1e-9 || (seconds - 8e9).abs() < 1.0,
        "change time must be 8 s, got {change}"
    );
    let slots: Vec<i64> = {
        let mut all = Vec::new();
        leaves(&hello["changer"], "", &mut all);
        all.iter()
            .filter(|(p, _)| tokens(p).iter().any(|t| t == "tool"))
            .filter_map(|(_, v)| v.as_i64())
            .collect()
    };
    assert_eq!(
        slots,
        vec![1, 2, 3, 4, 5, 6],
        "six slots with the tools of the file"
    );
}

#[test]
fn c3_hobby_tools_and_pine_have_the_values_of_the_spec() {
    let dir = scratch("c3-values");
    let args = argv(
        &shipped(),
        "hobby-router",
        "hobby-tools",
        "pine",
        &stdin_min(),
    );
    let mut srv = Srv::start(&dir, &args);
    let hello = srv.connect().next();
    let t1 = tool_entry(&hello, 1);
    assert_eq!(
        (
            leaf(&t1, &["kind"]).unwrap(),
            leaf(&t1, &["diameter"]).unwrap().as_f64()
        ),
        (json!("flat"), Some(6.0))
    );
    let t2 = tool_entry(&hello, 2);
    assert_eq!(
        (
            leaf(&t2, &["kind"]).unwrap(),
            leaf(&t2, &["diameter"]).unwrap().as_f64()
        ),
        (json!("flat"), Some(3.0))
    );
    let t3 = tool_entry(&hello, 3);
    assert_eq!(
        (
            leaf(&t3, &["kind"]).unwrap(),
            leaf(&t3, &["diameter"]).unwrap().as_f64()
        ),
        (json!("ball"), Some(3.0))
    );
    let t4 = tool_entry(&hello, 4);
    assert_eq!(leaf(&t4, &["kind"]).unwrap(), "v");
    assert_eq!(leaf(&t4, &["diameter"]).unwrap().as_f64(), Some(10.0));
    assert_eq!(leaf(&t4, &["angle"]).unwrap().as_f64(), Some(60.0));

    let stock = &hello["stock"];
    // Spec mr92 part B: the pine blank lies on the hobby router's table (top at Z -60): it was Z -20..0.
    assert_eq!(
        stock["bottom_z"].as_f64(),
        Some(-60.0),
        "pine lies on the table"
    );
    assert_eq!(stock["top_z"].as_f64(), Some(-40.0), "pine is 20 mm thick");
    for (word, value) in [
        ("x0", 0.0),
        ("y0", 0.0),
        ("x1", 100.0),
        ("y1", 60.0),
        ("cell", 0.15),
    ] {
        assert_eq!(
            leaf(stock, &[word]).and_then(|v| v.as_f64()),
            Some(value),
            "pine {word}"
        );
    }
    let colour = leaf(&hello, &["color"])
        .or_else(|| leaf(&hello, &["colour"]))
        .expect("a colour");
    let text = colour.as_str().unwrap();
    assert!(
        text.len() == 7
            && text.starts_with('#')
            && text[1..].chars().all(|c| c.is_ascii_hexdigit()),
        "colour must be #rrggbb: {text}"
    );
    assert_eq!(text, "#d8b27a");
}

// ---------- criterion 4 and edge cases: invalid files fail with one line ----------

#[derive(Clone, Copy, Debug)]
enum Kind {
    Machine,
    Tools,
    Material,
}

struct Case {
    label: &'static str,
    kind: Kind,
    text: String,
    /// The line of the offending key (criterion 4); several where the spec leaves the key open.
    lines: &'static [usize],
    /// A word the message must name: the key or the limit.
    names: &'static str,
}

fn cases() -> Vec<Case> {
    let c = |label, kind, text, lines, names| Case {
        label,
        kind,
        text,
        lines,
        names,
    };
    let tools_dup =
        format!("{TOOLS}\n[[tool]]\nnumber = 2\nname = \"dup\"\nkind = \"flat\"\ndiameter = 4\n");
    let tools_v5 = format!(
        "{TOOLS}\n[[tool]]\nnumber = 4\nname = \"v\"\nkind = \"v\"\ndiameter = 10\nangle = 5\n"
    );
    let pine = |from: &str, to: &str| mutate(PINE, from, to);
    let mach = |from: &str, to: &str| mutate(MANUAL5, from, to);
    let tools = |from: &str, to: &str| mutate(TOOLS, from, to);
    vec![
        c(
            "machine syntax error",
            Kind::Machine,
            mach("travel_max = 300", "travel_max = = 300"),
            &[7],
            // Lead note 2026-12-12 (spec criterion 4): a syntax error has no key; it names file, line and column.
            "",
        ),
        c(
            "machine unknown key",
            Kind::Machine,
            mach(
                "name = \"test-machine\"\n",
                "name = \"test-machine\"\nextra = 1\n",
            ),
            &[3],
            "extra",
        ),
        c(
            "machine wrong type",
            Kind::Machine,
            mach("travel_max = 300", "travel_max = \"300\""),
            &[7],
            "travel_max",
        ),
        c(
            "machine missing key",
            Kind::Machine,
            mach("[axis.z]\nsteps_per_mm = 250\n", "[axis.z]\n"),
            &[14],
            "steps_per_mm",
        ),
        c(
            "machine steps_per_mm 0",
            Kind::Machine,
            mach(
                "steps_per_mm = 250\ntravel_min = 0\ntravel_max = 300",
                "steps_per_mm = 0\ntravel_min = 0\ntravel_max = 300",
            ),
            &[5],
            "steps_per_mm",
        ),
        c(
            "machine steps_per_mm negative",
            Kind::Machine,
            mach(
                "steps_per_mm = 250\ntravel_min = 0\ntravel_max = 300",
                "steps_per_mm = -250\ntravel_min = 0\ntravel_max = 300",
            ),
            &[5],
            "steps_per_mm",
        ),
        c(
            "machine change_time_s 601",
            Kind::Machine,
            mach("change_time_s = 5", "change_time_s = 601"),
            &[21],
            "change_time_s",
        ),
        c(
            "machine travel_min not below travel_max",
            Kind::Machine,
            mach("travel_max = 300", "travel_max = 0"),
            &[6, 7],
            "travel_max",
        ),
        c(
            "machine format_version 2",
            Kind::Machine,
            mach("format_version = 1", "format_version = 2"),
            &[1],
            "format_version",
        ),
        c(
            "magazine pitch 0",
            Kind::Machine,
            mutate(MAGAZINE, "pitch = 50", "pitch = 0"),
            &[25],
            "pitch",
        ),
        c(
            "magazine duplicate slot",
            Kind::Machine,
            MAGAZINE.to_string(),
            &[36],
            "slot",
        ),
        c(
            "tools number 100",
            Kind::Tools,
            tools("number = 1", "number = 100"),
            &[5],
            "number",
        ),
        c(
            "tools diameter 0",
            Kind::Tools,
            tools("diameter = 3", "diameter = 0"),
            &[14],
            "diameter",
        ),
        c(
            "tools diameter negative",
            Kind::Tools,
            tools("diameter = 6", "diameter = -6"),
            &[8],
            "diameter",
        ),
        c(
            "tools wrong type",
            Kind::Tools,
            tools("diameter = 6", "diameter = \"6\""),
            &[8],
            "diameter",
        ),
        c(
            "tools missing kind",
            Kind::Tools,
            tools("kind = \"flat\"\ndiameter = 6", "diameter = 6"),
            &[4],
            "kind",
        ),
        c(
            "tools duplicate number",
            Kind::Tools,
            tools_dup,
            &[17],
            "number",
        ),
        c("tools V angle 5", Kind::Tools, tools_v5, &[21], "angle"),
        c(
            "tools unknown key",
            Kind::Tools,
            tools(
                "name = \"test-tools\"\n",
                "name = \"test-tools\"\ncolour = \"red\"\n",
            ),
            &[3],
            "colour",
        ),
        c(
            "tools format_version 2",
            Kind::Tools,
            tools("format_version = 1", "format_version = 2"),
            &[1],
            "format_version",
        ),
        c(
            "material cell 6",
            Kind::Material,
            pine("cell = 0.5", "cell = 6"),
            &[11],
            "cell",
        ),
        c(
            "material cell 0",
            Kind::Material,
            pine("cell = 0.5", "cell = 0"),
            &[11],
            "cell",
        ),
        c(
            "material thickness 0",
            Kind::Material,
            pine("thickness = 20", "thickness = 0"),
            &[10],
            "thickness",
        ),
        c(
            "material thickness negative",
            Kind::Material,
            pine("thickness = 20", "thickness = -20"),
            &[10],
            "thickness",
        ),
        c(
            "material x1 not above x0",
            Kind::Material,
            pine("x1 = 100", "x1 = 0"),
            &[8],
            "x1",
        ),
        c(
            "material colour not #rrggbb",
            Kind::Material,
            pine("color = \"#d8b27a\"", "color = \"pink\""),
            &[3],
            "color",
        ),
        c(
            "material missing thickness",
            Kind::Material,
            pine("thickness = 20\n", ""),
            &[5],
            "thickness",
        ),
        c(
            "material format_version 2",
            Kind::Material,
            pine("format_version = 1", "format_version = 2"),
            &[1],
            "format_version",
        ),
    ]
}

#[test]
fn c4_each_invalid_file_fails_with_one_line_file_line_column_and_starts_nothing() {
    let mut failures = Vec::new();
    for case in cases() {
        let (machine, tools, material) = match case.kind {
            Kind::Machine => (case.text.as_str(), TOOLS, PINE),
            Kind::Tools => (MANUAL5, case.text.as_str(), PINE),
            Kind::Material => (MANUAL5, TOOLS, case.text.as_str()),
        };
        let dir = scratch(&format!("c4-{}", case.label.replace(' ', "-")));
        let cfg = config_dir(
            &format!("c4-{}", case.label.replace(' ', "-")),
            machine,
            tools,
            material,
        );
        let socket = dir.join("s.sock");
        let mut srv = Srv::start(&dir, &test_argv(&cfg, &stdin_min()));
        let (status, stderr) = srv.wait_exit();
        let file = match case.kind {
            Kind::Machine => MACHINE_NAME,
            Kind::Tools => TOOLS_NAME,
            Kind::Material => MATERIAL_NAME,
        };
        let lines: Vec<&str> = stderr.trim_end().lines().collect();
        let ok_shape = lines.len() == 1
            && case.lines.iter().any(|l| {
                lines[0]
                    .split_once(&format!("{file}:{l}:"))
                    .map(|(_, rest)| rest)
                    .is_some_and(|rest| {
                        let (col, msg) = rest.split_once(": ").unwrap_or(("", ""));
                        !col.is_empty()
                            && col.chars().all(|c| c.is_ascii_digit())
                            && msg.contains(case.names)
                    })
            });
        let quiet = !stderr.contains("panicked") && !socket.exists() && !status.success();
        if !(ok_shape && quiet) {
            failures.push(format!(
                "{}: status {status}, stderr {stderr:?}, expected lines {:?} naming {:?}",
                case.label, case.lines, case.names
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} case(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn c6_missing_file_names_the_file_the_folder_and_the_names_that_exist() {
    let dir = scratch("c6-missing");
    let cfg = config_dir("c6-missing", MANUAL5, TOOLS, PINE);
    let args = argv(
        &cfg,
        "no-such-machine",
        "test-tools",
        "test-material",
        &stdin_min(),
    );
    let socket = dir.join("s.sock");
    let mut srv = Srv::start(&dir, &args);
    let (status, stderr) = srv.wait_exit();
    assert!(!status.success());
    assert!(
        stderr.contains("no-such-machine"),
        "file name missing: {stderr}"
    );
    assert!(stderr.contains("machines"), "folder missing: {stderr}");
    assert!(
        stderr.contains("test-machine"),
        "existing name missing: {stderr}"
    );
    assert!(!socket.exists(), "a socket was left behind");
}

#[test]
fn c6_missing_config_folder_fails_without_a_socket() {
    let dir = scratch("c6-nofolder");
    let socket = dir.join("s.sock");
    let args = argv(
        &dir.join("does-not-exist"),
        "test-machine",
        "test-tools",
        "test-material",
        &stdin_min(),
    );
    let mut srv = Srv::start(&dir, &args);
    let (status, _) = srv.wait_exit();
    assert!(!status.success());
    assert!(!socket.exists());
}

// ---------- criterion 5 and 7: warnings, determinism ----------

#[test]
fn c5_unknown_slot_tool_is_a_warning_not_an_error() {
    let dir = scratch("c5-slot");
    let args = argv(
        &shipped(),
        "atc-router",
        "hobby-tools",
        "pine",
        &stdin_min(),
    );
    let mut srv = Srv::start(&dir, &args);
    let hello = srv.connect().next();
    assert_eq!(hello["t"], "Hello");
    let warnings = hello["warnings"].to_string();
    assert!(
        warnings.contains("unknown_slot_tool"),
        "warnings: {warnings}"
    );
    assert!(
        warnings.contains("atc-router"),
        "the machine file is not named: {warnings}"
    );
}

#[test]
fn c7_the_same_files_twice_give_the_same_values() {
    let mut first_hello = None;
    for run in ["c7-a", "c7-b"] {
        let dir = scratch(run);
        let args = argv(
            &shipped(),
            "atc-router",
            "atc-tools",
            "acrylic",
            &stdin_min(),
        );
        let mut srv = Srv::start(&dir, &args);
        let hello = srv.connect().next();
        match &first_hello {
            None => first_hello = Some(hello),
            Some(first) => {
                assert_eq!(first["machine"], hello["machine"]);
                assert_eq!(first["tools"], hello["tools"]);
                assert_eq!(first["stock"], hello["stock"]);
                assert_eq!(first["changer"], hello["changer"]);
            }
        }
    }
}

// ---------- criteria 9 to 13: the tool changer in the stream ----------

fn synthetic(lines: &[&str]) -> Vec<String> {
    lines.iter().map(ToString::to_string).collect()
}

#[test]
fn c9_a_change_stands_still_for_the_change_time_and_shifts_later_events() {
    let dir = scratch("c9");
    let cfg = config_dir("c9", MANUAL5, TOOLS, PINE);
    // T 2 at 10 s; one X step at 12 s. 16 MHz ticks: 160 000 000 = 10 s, 192 000 000 = 12 s.
    let events = events_file(
        &dir,
        "c9.events.txt",
        &synthetic(&["160000000 T 2", "192000000 S 1 0"]),
    );
    let mut srv = Srv::start(&dir, &test_argv(&cfg, &events));
    let mut c = srv.connect();
    let hello = c.next();
    assert_eq!(
        hello["duration_ns"].as_i64(),
        Some(17 * SEC),
        "12 s run plus 5 s change"
    );
    c.play_max();
    let msgs = c.until_ended();

    let changes = of(&msgs, "ToolChange");
    assert_eq!(changes.len(), 1, "one change: {changes:?}");
    assert_eq!(ns_value(&changes[0]["at_ns"]), 10 * SEC);
    assert_eq!(changes[0]["to"].as_i64(), Some(2));
    assert_eq!(ns_value(&changes[0]["duration_ns"]), 5 * SEC);

    let tools = of(&msgs, "Tool");
    assert_eq!(tools.len(), 1, "one Tool message: {tools:?}");
    assert_eq!(tool_of(&tools[0]), Some(2));
    assert_eq!(
        ns_value(&tools[0]["at_ns"]),
        15 * SEC,
        "the new tool when the change is done"
    );

    let pos = positions(&msgs);
    let during: Vec<_> = pos
        .iter()
        .filter(|(t, _)| *t >= 10 * SEC && *t < 15 * SEC)
        .collect();
    assert!(
        during.iter().all(|(_, p)| p[0] == 0.0),
        "the position moved during the change: {during:?}"
    );
    let first_move = pos
        .iter()
        .find(|(_, p)| p[0] != 0.0)
        .expect("the step at 17 s is streamed");
    assert!(
        first_move.0 >= 17 * SEC && first_move.0 <= 17 * SEC + 10_000_000,
        "the step at 12 s must come at 17 s, came at {} ns",
        first_move.0
    );
}

#[test]
fn c9_back_to_back_changes_to_the_same_tool_both_wait_the_full_time() {
    let dir = scratch("c9b");
    let cfg = config_dir("c9b", MANUAL5, TOOLS, PINE);
    // Two T 2 lines, 0.15 s apart in the file: the second is shifted by the first change.
    let events = events_file(
        &dir,
        "c9b.events.txt",
        &synthetic(&["160000000 T 2", "162400000 T 2"]),
    );
    let mut srv = Srv::start(&dir, &test_argv(&cfg, &events));
    let mut c = srv.connect();
    let _hello = c.next();
    c.play_max();
    let msgs = c.until_ended();
    let changes = of(&msgs, "ToolChange");
    assert_eq!(changes.len(), 2, "both changes are performed: {changes:?}");
    for change in &changes {
        assert_eq!(
            ns_value(&change["duration_ns"]),
            5 * SEC,
            "full change time: {change}"
        );
    }
    assert_eq!(
        ns_value(&changes[1]["at_ns"]),
        15 * SEC + 150_000_000,
        "second change shifted by the first"
    );
    let ended = msgs.last().unwrap();
    assert_eq!(
        ns_value(&ended["at_ns"]),
        20 * SEC + 150_000_000,
        "10.15 s run plus two 5 s changes"
    );
}

#[test]
fn c9_change_time_0_is_an_instant_change_and_the_run_is_not_longer() {
    let dir = scratch("c9-zero");
    let cfg = config_dir(
        "c9-zero",
        &mutate(MANUAL5, "change_time_s = 5", "change_time_s = 0"),
        TOOLS,
        PINE,
    );
    let events = events_file(
        &dir,
        "c9z.events.txt",
        &synthetic(&["160000000 T 2", "192000000 S 1 0"]),
    );
    let mut srv = Srv::start(&dir, &test_argv(&cfg, &events));
    let mut c = srv.connect();
    let hello = c.next();
    assert_eq!(hello["duration_ns"].as_i64(), Some(12 * SEC));
    c.play_max();
    let msgs = c.until_ended();
    let changes = of(&msgs, "ToolChange");
    // Spec ambiguity: with change time 0 a ToolChange (duration 0) may or may not be sent; both are accepted.
    assert!(changes.len() <= 1, "at most one ToolChange: {changes:?}");
    for change in &changes {
        assert_eq!(ns_value(&change["duration_ns"]), 0);
        assert_eq!(ns_value(&change["at_ns"]), 10 * SEC);
    }
    assert_eq!(ns_value(&of(&msgs, "Tool")[0]["at_ns"]), 10 * SEC);
}

#[test]
fn c10_magazine_slots_follow_the_tool_and_a_tool_outside_is_not_in_magazine() {
    let dir = scratch("c10-mag");
    let cfg = crate::support::config_with_ed3f_atc("c10-config");
    // T 2 is in slot 2; T 7 is in no slot and in no library: the swap happens with a warning.
    let events = events_file(
        &dir,
        "c10.events.txt",
        &synthetic(&["160000000 T 2", "176000000 T 7"]),
    );
    let mut srv = Srv::start(
        &dir,
        &argv(&cfg, "atc-router", "atc-tools", "pine", &events),
    );
    let mut c = srv.connect();
    let _hello = c.next();
    c.play_max();
    let msgs = c.until_ended();
    let changes = of(&msgs, "ToolChange");
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0]["slot"].as_i64(), Some(2));
    assert!(
        changes[1]["slot"].is_null(),
        "tool 7 is in no slot: {}",
        changes[1]
    );
    let warnings = of(&msgs, "Warning");
    let not_in = warnings
        .iter()
        .filter(|w| w["code"] == "not_in_magazine")
        .count();
    assert_eq!(
        not_in, 1,
        "one not_in_magazine per run and tool: {warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w["code"] == "not_in_magazine" && w.to_string().contains('7'))
    );
    assert_eq!(
        tool_of(of(&msgs, "Tool").last().unwrap()),
        Some(7),
        "the swap still happens"
    );
}

#[test]
fn c10_manual_machine_never_has_a_slot_nor_a_magazine_warning() {
    let dir = scratch("c10-manual");
    let cfg = config_dir("c10-manual", MANUAL5, TOOLS, PINE);
    let events = events_file(
        &dir,
        "c10m.events.txt",
        &synthetic(&["160000000 T 2", "192000000 T 1"]),
    );
    let mut srv = Srv::start(&dir, &test_argv(&cfg, &events));
    let mut c = srv.connect();
    let _hello = c.next();
    c.play_max();
    let msgs = c.until_ended();
    for change in of(&msgs, "ToolChange") {
        assert!(
            change["slot"].is_null(),
            "manual machine has no slot: {change}"
        );
    }
    assert!(
        !of(&msgs, "Warning")
            .iter()
            .any(|w| w.to_string().contains("not_in_magazine"))
    );
}

/// Plunge 2 mm at X 0 with tool `T 7`, then cut 10 mm along X.
fn plunge_and_cut(dir: &Path, name: &str) -> PathBuf {
    let mut lines = vec!["1000 T 7".to_string(), "1500 M 1 0 1000".to_string()];
    for i in 0..500 {
        lines.push(format!("{} S 4 4", 2_000_000 + i * 100_000));
    }
    for i in 0..2500 {
        lines.push(format!("{} S 1 0", 60_000_000 + i * 100_000));
    }
    events_file(dir, name, &lines)
}

#[test]
fn c11_unknown_tool_warns_once_and_cuts_like_a_flat_6_mm_end_mill() {
    let dir = scratch("c11");
    let events = plunge_and_cut(&dir, "c11.events.txt");
    let cfg_missing = config_dir("c11-missing", MANUAL5, TOOLS, PINE);
    let with_seven = format!(
        "{TOOLS}\n[[tool]]\nnumber = 7\nname = \"flat 6 b\"\nkind = \"flat\"\ndiameter = 6\n"
    );
    let cfg_present = config_dir("c11-present", MANUAL5, &with_seven, PINE);

    let mut srv = Srv::start(&dir, &test_argv(&cfg_missing, &events));
    let mut c = srv.connect();
    let _hello = c.next();
    c.play_max();
    let missing = c.until_ended();
    let warnings = of(&missing, "Warning");
    let unknown: Vec<_> = warnings
        .iter()
        .filter(|w| w["code"] == "unknown_tool")
        .collect();
    assert_eq!(
        unknown.len(),
        1,
        "one unknown_tool warning per number: {warnings:?}"
    );
    assert!(
        unknown[0].to_string().contains('7'),
        "the number is named: {}",
        unknown[0]
    );
    assert_eq!(
        ns_value(&unknown[0]["at_ns"]),
        ns_value(&of(&missing, "ToolChange")[0]["at_ns"])
    );
    let stock_missing = of(&missing, "StockDelta");
    assert!(!stock_missing.is_empty(), "the cut changed the stock");
    drop(srv);

    let mut srv = Srv::start(&dir, &test_argv(&cfg_present, &events));
    let mut c = srv.connect();
    let _hello = c.next();
    c.play_max();
    let present = c.until_ended();
    assert!(
        !of(&present, "Warning")
            .iter()
            .any(|w| w["code"] == "unknown_tool")
    );
    assert_eq!(
        of(&present, "StockDelta"),
        stock_missing,
        "T 7 without a library entry cuts exactly as a flat 6 mm end mill"
    );
}

#[test]
fn c13_a_seek_inside_a_change_shows_the_old_position_and_repeats_the_change() {
    let dir = scratch("c13-in");
    let cfg = config_dir("c13-in", MANUAL5, TOOLS, PINE);
    let events = events_file(
        &dir,
        "c13.events.txt",
        &synthetic(&["160000000 T 2", "192000000 S 1 0"]),
    );
    let mut srv = Srv::start(&dir, &test_argv(&cfg, &events));
    let mut c = srv.connect();
    let _hello = c.next();
    let _initial = c.collect_for(Duration::from_millis(300));
    c.send(&json!({"t": "Seek", "at_ns": 12 * SEC}));
    let msgs = c.collect_for(Duration::from_millis(500));
    assert!(
        msgs.iter().any(|m| m["t"] == "Reset"),
        "a seek starts with Reset: {msgs:?}"
    );
    let repeated = of(&msgs, "ToolChange");
    assert_eq!(
        repeated.len(),
        1,
        "the change is repeated inside the wait: {msgs:?}"
    );
    // Spec leaves open whether at_ns stays at the start (10 s) or moves to the seek (12 s, 3 s left);
    // either way the wait ends at 15 s.
    assert_eq!(repeated[0]["to"].as_i64(), Some(2));
    let end = ns_value(&repeated[0]["at_ns"]) + ns_value(&repeated[0]["duration_ns"]);
    assert_eq!(end, 15 * SEC, "the change ends at 15 s: {}", repeated[0]);
    let pos = positions(&msgs);
    assert!(!pos.is_empty(), "the position is sent after the seek");
    assert!(
        pos.iter().all(|(_, p)| p[0] == 0.0),
        "the position is the one before the change: {pos:?}"
    );
}

#[test]
fn c13_a_seek_after_the_wait_has_no_repeated_change_and_the_uninterrupted_position() {
    let dir = scratch("c13-after");
    let cfg = config_dir("c13-after", MANUAL5, TOOLS, PINE);
    let events = events_file(
        &dir,
        "c13a.events.txt",
        &synthetic(&["160000000 T 2", "192000000 S 1 0"]),
    );
    let mut srv = Srv::start(&dir, &test_argv(&cfg, &events));
    let mut c = srv.connect();
    let _hello = c.next();
    let _initial = c.collect_for(Duration::from_millis(300));
    c.send(&json!({"t": "Seek", "at_ns": 18 * SEC}));
    let msgs = c.collect_for(Duration::from_millis(500));
    assert!(
        of(&msgs, "ToolChange").is_empty(),
        "no change after the wait: {msgs:?}"
    );
    let pos = positions(&msgs);
    let last = pos.last().expect("a position after the seek");
    assert!(
        (last.1[0] - 1.0 / 250.0).abs() < 1e-6,
        "the step at 17 s is in the position: {last:?}"
    );
}

// ---------- criteria 15, 16, 18, 19, 21: the server, files, flags ----------

#[test]
fn c15_atc_example_with_a_fixture_delays_every_change_by_8_s() {
    let dir = scratch("c15");
    let base = {
        let mut srv = Srv::start(
            &dir,
            &[
                "--events".into(),
                fixture_gz("3axis-fast-a.events.txt.gz")
                    .display()
                    .to_string(),
            ],
        );
        srv.connect().next()["duration_ns"].as_i64().unwrap()
    };
    let args = argv(
        &crate::support::config_with_ed3f_atc("c15-config"),
        "atc-router",
        "atc-tools",
        "acrylic",
        &fixture_gz("3axis-fast-a.events.txt.gz"),
    );
    let mut srv = Srv::start(&dir, &args);
    let mut c = srv.connect();
    let hello = c.next();
    assert_eq!(hello["config"]["machine"], "atc-router");
    assert_eq!(hello["config"]["tools"], "atc-tools");
    assert_eq!(hello["config"]["material"], "acrylic");
    let available = hello["available"].to_string();
    for name in [
        "atc-router",
        "hobby-router",
        "atc-tools",
        "hobby-tools",
        "acrylic",
        "pine",
    ] {
        assert!(
            available.contains(name),
            "available lacks {name}: {available}"
        );
    }
    let acrylic = std::fs::read_to_string(shipped().join("materials/acrylic.toml")).unwrap();
    let colour = acrylic
        .lines()
        .find_map(|l| l.strip_prefix("color = "))
        .unwrap()
        .trim_matches('"')
        .to_string();
    assert!(
        hello.to_string().contains(&colour),
        "the material colour {colour} is not in Hello"
    );
    let duration = hello["duration_ns"].as_i64().unwrap();
    c.play_max();
    let msgs = c.until_ended();
    assert_eq!(msgs.last().unwrap()["t"], "Ended");
    let changes = of(&msgs, "ToolChange");
    assert!(!changes.is_empty(), "the fixture has tool changes");
    assert_eq!(
        duration - base,
        8 * SEC * i64::try_from(changes.len()).unwrap(),
        "every change adds 8 s"
    );
}

#[test]
fn c16_without_flags_the_config_is_null_and_the_machine_is_generic() {
    let dir = scratch("c16");
    let mut srv = Srv::start(
        &dir,
        &["--events".into(), stdin_min().display().to_string()],
    );
    let hello = srv.connect().next();
    assert_eq!(hello["format_version"], 18);
    for key in ["machine", "tools", "material"] {
        assert!(
            hello["config"][key].is_null(),
            "config.{key} must be null: {}",
            hello["config"]
        );
    }
    assert_eq!(leaf(&hello["machine"], &["name"]).unwrap(), "generic-3axis");
}

#[test]
fn c16_change_time_0_manual_machine_streams_the_same_positions_as_no_config() {
    let dir = scratch("c16-same");
    let mut plain = Srv::start(
        &dir,
        &["--events".into(), stdin_min().display().to_string()],
    );
    let mut c1 = plain.connect();
    let _ = c1.next();
    c1.play_max();
    let plain_positions = positions(&c1.until_ended());
    drop(c1);
    drop(plain);

    let args = argv(
        &shipped(),
        "hobby-router",
        "hobby-tools",
        "pine",
        &stdin_min(),
    );
    let mut configured = Srv::start(&dir, &args);
    let mut c2 = configured.connect();
    let _ = c2.next();
    c2.play_max();
    let configured_positions = positions(&c2.until_ended());
    assert!(!plain_positions.is_empty());
    assert_eq!(plain_positions, configured_positions);
}

#[test]
fn c18_configure_switches_the_run_and_a_bad_name_keeps_the_old_one() {
    let dir = scratch("c18");
    let args = argv(
        &shipped(),
        "hobby-router",
        "hobby-tools",
        "pine",
        &stdin_min(),
    );
    let mut srv = Srv::start(&dir, &args);
    let mut c = srv.connect();
    let _hello = c.next();
    let _initial = c.collect_for(Duration::from_millis(300));

    c.send(&json!({"t": "Configure", "machine": "atc-router"}));
    let msgs = c.collect_for(Duration::from_millis(800));
    let hello = of(&msgs, "Hello");
    assert_eq!(hello.len(), 1, "one Hello with the new config: {msgs:?}");
    assert_eq!(hello[0]["config"]["machine"], "atc-router");
    assert_eq!(of(&msgs, "Reset").len(), 1);
    assert!(
        !of(&msgs, "StockDelta").is_empty(),
        "a whole-grid StockDelta"
    );
    assert!(
        positions(&msgs).iter().all(|(t, _)| *t == 0),
        "the run restarts paused at 0"
    );

    c.send(&json!({"t": "Configure", "machine": "no-such"}));
    let msgs = c.collect_for(Duration::from_millis(500));
    let errors = of(&msgs, "Error");
    assert_eq!(errors.len(), 1, "the bad name gives Error: {msgs:?}");
    assert!(errors[0].to_string().contains("config"));
    assert!(errors[0].to_string().contains("no-such"));

    c.play_max();
    let after = positions(&c.until_ended());

    let fresh_dir = scratch("c18-fresh");
    let fresh_args = argv(
        &shipped(),
        "atc-router",
        "hobby-tools",
        "pine",
        &stdin_min(),
    );
    let mut fresh = Srv::start(&fresh_dir, &fresh_args);
    let mut f = fresh.connect();
    let _ = f.next();
    f.play_max();
    let fresh_moves: Vec<_> = positions(&f.until_ended())
        .into_iter()
        .filter(|(t, _)| *t > 0)
        .collect();
    let after_moves: Vec<_> = after.into_iter().filter(|(t, _)| *t > 0).collect();
    assert_eq!(
        after_moves, fresh_moves,
        "the run after a rejected Configure is the old one"
    );
}

#[test]
fn c19_reload_picks_up_a_changed_file_and_an_invalid_one_keeps_the_old_config() {
    let dir = scratch("c19");
    let cfg = config_dir("c19", MANUAL5, TOOLS, PINE);
    let material = cfg.join("materials/test-material.toml");
    let mut srv = Srv::start(&dir, &test_argv(&cfg, &stdin_min()));
    let mut c = srv.connect();
    let hello = c.next();
    assert_eq!(hello["stock"]["bottom_z"].as_f64(), Some(-20.0));
    // The rest of the first stream (Reset, grid, State) comes first on this connection; a fixed wait for the answer
    // to Reload flaked under load (#74), so every step reads up to the message that ends its answer.
    let _ = c.until_type("State");

    write(&material, &PINE.replace("thickness = 20", "thickness = 30"));
    c.send(&json!({"t": "Reload"}));
    let msgs = c.until_type("State");
    let hello = of(&msgs, "Hello");
    assert_eq!(hello.len(), 1, "Reload sends a Hello: {msgs:?}");
    assert_eq!(hello[0]["stock"]["bottom_z"].as_f64(), Some(-30.0));

    write(&material, &PINE.replace("cell = 0.5", "cell = 6"));
    c.send(&json!({"t": "Reload"}));
    let mut msgs = c.until_type("Error");
    // Nothing else may follow the Error; a miss under load cannot fail this, only a real extra message.
    msgs.extend(c.collect_for(Duration::from_millis(300)));
    let errors = of(&msgs, "Error");
    assert_eq!(errors.len(), 1, "the invalid file gives Error: {msgs:?}");
    assert!(
        errors[0].to_string().contains("test-material.toml:11:"),
        "file and line: {}",
        errors[0]
    );
    assert!(
        of(&msgs, "Hello").is_empty(),
        "the old config stays: no new Hello"
    );
    drop(c);

    let (_again, hello) = srv.connect_after_leaving();
    assert_eq!(
        hello["stock"]["bottom_z"].as_f64(),
        Some(-30.0),
        "the 30 mm config is still active"
    );
}

#[test]
fn edge_reload_during_playback_restarts_paused_at_zero() {
    let dir = scratch("edge-reload-play");
    let cfg = config_dir("edge-reload-play", MANUAL5, TOOLS, PINE);
    // One X step per second of simulated time for 200 s.
    let lines: Vec<String> = (1..=200)
        .map(|i| format!("{} S 1 0", i * 16_000_000i64))
        .collect();
    let events = events_file(&dir, "slow.events.txt", &lines);
    let mut srv = Srv::start(&dir, &test_argv(&cfg, &events));
    let mut c = srv.connect();
    let _hello = c.next();
    c.send(&json!({"t": "Play"}));
    let _running = c.collect_for(Duration::from_millis(700));
    c.send(&json!({"t": "Reload"}));
    let msgs = c.collect_for(Duration::from_millis(800));
    assert!(
        of(&msgs, "Hello").len() == 1 && of(&msgs, "Reset").len() == 1,
        "Hello and Reset: {msgs:?}"
    );
    let state = of(&msgs, "State").pop().expect("a State after the reload");
    let paused = leaf(&state, &["paused"]).and_then(|v| v.as_bool()) == Some(true)
        || leaf(&state, &["playing"]).and_then(|v| v.as_bool()) == Some(false);
    assert!(paused, "the run is paused after Reload: {state}");
    let later = c.collect_for(Duration::from_millis(800));
    assert!(
        positions(&later).iter().all(|(t, _)| *t == 0),
        "nothing plays on by itself: {later:?}"
    );
}

#[test]
fn c21_flags_win_over_files_and_the_other_flags_still_apply() {
    let dir = scratch("c21");
    let cfg = config_dir("c21", MANUAL5, TOOLS, PINE);

    let mut args = test_argv(&cfg, &stdin_min());
    args.extend(["--stock".into(), "0,0,50,50,10".into()]);
    let mut srv = Srv::start(&dir, &args);
    let hello = srv.connect().next();
    assert_eq!(
        leaf(&hello["stock"], &["x1"]).unwrap().as_f64(),
        Some(50.0),
        "the flag wins"
    );
    // Spec mr92 part B: the flag's box states no Z, it lies on the table (this machine's: Z -100).
    assert_eq!(hello["stock"]["bottom_z"].as_f64(), Some(-100.0));
    assert_eq!(
        hello["config"]["material"], "test-material",
        "the rest comes from the files"
    );
    drop(srv);

    let mut args = test_argv(&cfg, &stdin_min());
    args.push("--no-stock".into());
    let mut srv = Srv::start(&dir, &args);
    let hello = srv.connect().next();
    assert!(
        hello["stock"].is_null(),
        "--no-stock wins over the material: {}",
        hello["stock"]
    );
    drop(srv);

    let mut args = test_argv(&cfg, &stdin_min());
    args.extend(["--tool".into(), "2=ball:3".into()]);
    let mut srv = Srv::start(&dir, &args);
    let hello = srv.connect().next();
    let t2 = tool_entry(&hello, 2);
    assert_eq!(
        leaf(&t2, &["kind"]).unwrap(),
        "ball",
        "--tool overrides the library: {t2}"
    );
    assert_eq!(leaf(&t2, &["diameter"]).unwrap().as_f64(), Some(3.0));
}
