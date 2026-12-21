//! Tester's black-box acceptance tests of spec hzak part A, criteria 1 to 5, 7 to 11 and 17, for the binary.
//! They talk the raw JSON lines of the stream (no typed client), use `Hello` as the only source of field names,
//! and work on their own copy of `config/` so that saving a job never touches the repository.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::support::{Server, fixture, root, scratch, stand_in};

/// A raw line client: sends JSON values, reads JSON values.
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
        if server.child.try_wait().unwrap().is_some() {
            let mut stderr = String::new();
            drop(std::io::Read::read_to_string(
                server.child.stderr.as_mut().unwrap(),
                &mut stderr,
            ));
            panic!("the server exited before it listened: {stderr}");
        }
        assert!(Instant::now() < end, "the server never listened");
        std::thread::sleep(Duration::from_millis(20));
    }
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
                // The `Catalog` follows every `Hello` (spec 95sn); these tests of the job do not look at it.
                if value["t"] == json!("Catalog") {
                    return self.try_read(wait);
                }
                Some(value)
            }
        }
    }

    fn read(&mut self) -> Value {
        self.try_read(Duration::from_secs(30))
            .expect("the server closed the connection or sent nothing for 30 s")
    }

    /// Reads up to and including the first message `stop` accepts.
    fn until(&mut self, stop: impl Fn(&Value) -> bool) -> Vec<Value> {
        let mut out = Vec::new();
        loop {
            let message = self.read();
            let done = stop(&message);
            out.push(message);
            if done {
                return out;
            }
        }
    }
}

fn kind(message: &Value) -> &str {
    message["t"].as_str().unwrap_or("")
}

fn expect_hello(client: &mut Raw) -> Value {
    let hello = client.read();
    assert_eq!(
        kind(&hello),
        "Hello",
        "the first line is not Hello: {hello}"
    );
    hello
}

/// Speed max and Play, then every message up to `Ended`.
fn play_out(client: &mut Raw) -> Vec<Value> {
    client.send(&json!({"t": "Speed", "factor": "max"}));
    client.send(&json!({"t": "Play"}));
    // A job with `confirm` (pine-sign) holds at every manual tool change (part C): the test goes on at once.
    let mut out = Vec::new();
    loop {
        let message = client.read();
        let done = kind(&message) == "Ended";
        if kind(&message) == "Hold" {
            client.send(&json!({"t": "Continue"}));
        }
        out.push(message);
        if done {
            return out;
        }
    }
}

fn positions(messages: &[Value]) -> Vec<Value> {
    messages
        .iter()
        .filter(|m| kind(m) == "Position")
        .cloned()
        .collect()
}

/// A copy of the repository's `config/` below the scratch folder `name`; returns (folder, config folder).
fn config_copy(name: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    (dir, config)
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

/// A recorded server on `3axis-lines` with the given config folder and extra flags.
fn start(dir: &Path, config: &Path, extra: &[&str]) -> Server {
    let events = fixture("3axis-lines.events.txt.gz")
        .to_str()
        .unwrap()
        .to_owned();
    let config = config.to_str().unwrap().to_owned();
    let mut args: Vec<&str> = vec!["--events", &events, "--config", &config];
    args.extend_from_slice(extra);
    Server::start(dir, &args)
}

fn connected(dir: &Path, config: &Path, extra: &[&str]) -> (Server, Raw, Value) {
    let mut server = start(dir, config, extra);
    let mut client = connect(&mut server);
    let hello = expect_hello(&mut client);
    (server, client, hello)
}

// Criterion 1

#[test]
fn c1_pine_sign_loads_with_the_example_values() {
    let (dir, config) = config_copy("hzak-a-c1-pine");
    let (_server, _client, hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    let job = &hello["job"];
    assert_eq!(job["name"], json!("pine-sign"));
    assert_eq!(job["dirty"], json!(false));
    assert_eq!(hello["config"]["job"], json!("pine-sign"));
    let values = &job["values"];
    assert_eq!(values["machine"], json!("hobby-router"));
    assert_eq!(values["tools"], json!("hobby-tools"));
    assert_eq!(values["material"], json!("pine"));
    assert_eq!(values["stock"]["x"], json!(50.0));
    assert_eq!(values["stock"]["y"], json!(40.0));
    assert_eq!(values["stock"]["length"], json!(160.0));
    assert_eq!(values["stock"]["width"], json!(90.0));
    assert_eq!(values["stock"]["thickness"], json!(18.0));
    // Spec mr92 part B (criterion 18): the 18 mm block lies on the hobby router's table (Z -60): -60..-42, it was -20..-2.
    assert_eq!(values["stock"]["top_z"], json!(-42.0));
    assert_eq!(values["anchor"], json!("front-left"));
    assert_eq!(values["start_tool"], json!(2));
    assert_eq!(values["confirm"], json!(true));
    assert_eq!(values["mounts"], json!([]));
    let stock = &hello["stock"];
    assert_eq!(stock["x0"], json!(50.0));
    assert_eq!(stock["x1"], json!(210.0));
    assert_eq!(stock["y0"], json!(40.0));
    assert_eq!(stock["y1"], json!(130.0));
    assert_eq!(stock["top_z"], json!(-42.0));
    assert_eq!(stock["bottom_z"], json!(-60.0));
    assert_eq!(stock["cell"], json!(0.15));
    assert_eq!(job["cell"], json!(0.15));
    assert_eq!(job["origin_point"]["x"], json!(50.0));
    assert_eq!(job["origin_point"]["y"], json!(40.0));
    assert_eq!(job["origin_point"]["z"], json!(-42.0));
}

#[test]
fn c1_probe_demo_loads_with_the_plate_and_setter_centres() {
    let (dir, config) = config_copy("hzak-a-c1-probe");
    let (_server, _client, hello) = connected(&dir, &config, &["--job", "probe-demo"]);
    let values = &hello["job"]["values"];
    assert_eq!(values["machine"], json!("probe-router"));
    assert_eq!(values["plate"]["x"], json!(80.0));
    assert_eq!(values["plate"]["y"], json!(40.0));
    assert_eq!(values["setter"]["x"], json!(250.0));
    assert_eq!(values["setter"]["y"], json!(150.0));
    assert_eq!(values["anchor"], json!("machine"));
    assert_eq!(values["start_tool"], json!(1));
}

// Criterion 2

const BASE: &str = "format_version = 1
machine = \"hobby-router\"
material = \"pine\"
[stock]
x = 50
y = 40
length = 160
width = 90
thickness = 18
";

/// Each broken file: its name, its text, the line the error must name (one of these) and a word the message must contain.
fn broken_jobs() -> Vec<(&'static str, String, Vec<u32>, &'static str)> {
    vec![
        (
            "unknown-key",
            format!("{BASE}colour = \"red\"\n"),
            vec![10],
            "colour",
        ),
        (
            "wrong-type",
            BASE.replace("length = 160", "length = \"160\""),
            vec![7],
            "length",
        ),
        (
            "length-zero",
            BASE.replace("length = 160", "length = 0"),
            vec![7],
            "length",
        ),
        (
            "thickness-1001",
            BASE.replace("thickness = 18", "thickness = 1001"),
            vec![9],
            "thickness",
        ),
        (
            "anchor-middle",
            format!("{BASE}[origin]\nanchor = \"middle\"\n"),
            vec![11],
            "anchor",
        ),
        (
            "start-tool-100",
            format!("{BASE}[tool_change]\nstart_tool = 100\n"),
            vec![11],
            "start_tool",
        ),
        (
            "mount-program-0",
            format!("{BASE}[[tool_change.mount]]\nprogram = 0\ntool = 3\n"),
            vec![11],
            "program",
        ),
        (
            "mounts-duplicate",
            format!(
                "{BASE}[[tool_change.mount]]\nprogram = 2\ntool = 3\n[[tool_change.mount]]\nprogram = 2\ntool = 4\n"
            ),
            vec![14],
            "program",
        ),
        (
            "format-version-2",
            BASE.replacen("format_version = 1", "format_version = 2", 1),
            vec![1],
            "format_version",
        ),
        (
            "no-such-machine",
            BASE.replace("machine = \"hobby-router\"", "machine = \"no-such\""),
            vec![2],
            "no-such",
        ),
        (
            "plate-without-plate",
            format!("{BASE}[touch_plate]\nx = 80\ny = 40\n"),
            vec![10, 11],
            "touch_plate",
        ),
    ]
}

#[test]
fn c2_each_broken_job_file_fails_with_one_error_line_naming_the_key() {
    let (dir, config) = config_copy("hzak-a-c2-errors");
    let mut failures = Vec::new();
    for (name, text, lines, word) in broken_jobs() {
        std::fs::write(config.join("jobs").join(format!("{name}.toml")), text).unwrap();
        let mut server = start(&dir, &config, &["--job", name]);
        let (status, stderr) = server.wait(20);
        if status.success() {
            failures.push(format!("{name}: the server started (status {status})"));
            continue;
        }
        let marker = format!("{name}.toml:");
        let hits: Vec<&str> = stderr.lines().filter(|l| l.contains(&marker)).collect();
        if hits.len() != 1 {
            failures.push(format!(
                "{name}: {} error lines, stderr: {stderr}",
                hits.len()
            ));
            continue;
        }
        let after = hits[0].split_once(&marker).unwrap().1;
        let mut parts = after.splitn(3, ':');
        let line: Option<u32> = parts.next().and_then(|l| l.parse().ok());
        let column: Option<u32> = parts.next().and_then(|c| c.trim().parse().ok());
        let message = parts.next().unwrap_or("");
        match (line, column) {
            (Some(l), Some(_)) if lines.contains(&l) => {}
            _ => failures.push(format!("{name}: expected line {lines:?}, got {after:?}")),
        }
        if !message.contains(word) {
            failures.push(format!(
                "{name}: message does not name {word:?}: {message:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// Criterion 3

#[test]
fn c3_a_600_by_400_block_gets_a_quarter_millimetre_cell_and_a_2400_by_1600_grid() {
    let (dir, config) = config_copy("hzak-a-c3-big");
    std::fs::write(
        config.join("jobs/big-block.toml"),
        "format_version = 1\nmachine = \"atc-router\"\nmaterial = \"acrylic\"\n[stock]\nx = 0\ny = 0\nlength = 600\nwidth = 400\nthickness = 10\n",
    )
    .unwrap();
    let (_server, _client, hello) = connected(&dir, &config, &["--job", "big-block"]);
    assert_eq!(hello["stock"]["cell"], json!(0.25));
    assert_eq!(hello["job"]["cell"], json!(0.25));
    assert_eq!(hello["stock"]["nx"], json!(2400));
    assert_eq!(hello["stock"]["ny"], json!(1600));
}

#[test]
fn c3_a_100_by_60_block_keeps_the_material_cell() {
    let (dir, config) = config_copy("hzak-a-c3-small");
    std::fs::write(
        config.join("jobs/small-block.toml"),
        "format_version = 1\nmachine = \"hobby-router\"\nmaterial = \"pine\"\n[stock]\nx = 50\ny = 40\nlength = 100\nwidth = 60\nthickness = 18\n",
    )
    .unwrap();
    let (_server, _client, hello) = connected(&dir, &config, &["--job", "small-block"]);
    assert_eq!(hello["stock"]["cell"], json!(0.15));
    let nx = hello["stock"]["nx"].as_f64().unwrap();
    let ny = hello["stock"]["ny"].as_f64().unwrap();
    assert!(
        (nx * 0.15 - 100.0).abs() < 0.15 && (nx - 1.0) * 0.15 < 100.0,
        "nx {nx}"
    );
    assert!(
        (ny * 0.15 - 60.0).abs() < 0.15 && (ny - 1.0) * 0.15 < 60.0,
        "ny {ny}"
    );
}

// Criterion 4

#[test]
fn c4_the_stock_flag_wins_over_the_job() {
    let (dir, config) = config_copy("hzak-a-c4-stock");
    let (_server, _client, hello) = connected(
        &dir,
        &config,
        &["--job", "pine-sign", "--stock", "0,0,50,50,10"],
    );
    assert_eq!(hello["stock"]["x0"], json!(0.0));
    assert_eq!(hello["stock"]["y0"], json!(0.0));
    assert_eq!(hello["stock"]["x1"], json!(50.0));
    assert_eq!(hello["stock"]["y1"], json!(50.0));
    assert_eq!(hello["config"]["job"], json!("pine-sign"));
}

#[test]
fn c4_the_machine_flag_wins_over_the_job_and_the_rest_comes_from_it() {
    let (dir, config) = config_copy("hzak-a-c4-machine");
    let (_server, _client, hello) = connected(
        &dir,
        &config,
        &["--job", "pine-sign", "--machine", "atc-router"],
    );
    assert_eq!(hello["config"]["machine"], json!("atc-router"));
    assert_eq!(hello["config"]["job"], json!("pine-sign"));
    assert_eq!(hello["stock"]["x0"], json!(50.0));
    assert_eq!(hello["stock"]["x1"], json!(210.0));
}

// Criterion 5

#[test]
fn c5_without_a_job_the_values_come_from_the_files() {
    let (dir, config) = config_copy("hzak-a-c5-nojob");
    let (_server, _client, hello) = connected(&dir, &config, &[]);
    assert_eq!(hello["format_version"], json!(15));
    assert!(
        hello["job"]["name"].is_null(),
        "name: {}",
        hello["job"]["name"]
    );
    assert_eq!(hello["job"]["dirty"], json!(false));
    assert_eq!(hello["job"]["values"]["anchor"], json!("machine"));
    assert_eq!(hello["job"]["values"]["confirm"], json!(false));
    assert!(hello["job"]["values"]["start_tool"].is_null());
    assert!(hello["job"]["origin_point"].is_null());
    assert!(hello["config"]["job"].is_null());
}

// Criterion 7

#[test]
fn c7_a_moved_stock_restarts_the_run_and_the_positions_do_not_change() {
    let (dir, config) = config_copy("hzak-a-c7-move");
    let (_server, mut client, hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    let before = play_out(&mut client);
    assert!(!positions(&before).is_empty());

    let mut values = hello["job"]["values"].clone();
    values["stock"]["x"] = json!(73.0);
    client.send(&json!({"t": "SetJob", "job": values}));
    let restart = client.until(|m| kind(m) == "State");
    let new_hello = restart
        .iter()
        .find(|m| kind(m) == "Hello")
        .expect("no Hello after SetJob");
    assert_eq!(new_hello["job"]["dirty"], json!(true));
    assert_eq!(new_hello["stock"]["x0"], json!(73.0));
    assert_eq!(new_hello["stock"]["x1"], json!(233.0));
    assert!(
        restart.iter().any(|m| kind(m) == "Reset"),
        "no Reset after SetJob"
    );
    let state = restart.last().unwrap();
    assert_eq!(state["playing"], json!(false));
    assert_eq!(state["at_ns"], json!(0));

    let after = play_out(&mut client);
    // The position at 0 can arrive with the restart, before `State`.
    let mut played = positions(&restart);
    played.extend(positions(&after));
    assert_eq!(played, positions(&before));
}

#[test]
fn c7_a_bad_length_or_position_gets_an_error_and_the_old_stream_stays() {
    let (dir, config) = config_copy("hzak-a-c7-bad");
    let (_server, mut client, hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    let good = hello["job"]["values"].clone();
    // Messages read while waiting for an Error; a position at 0 can come among them.
    let mut skipped: Vec<Value> = Vec::new();

    let mut zero = good.clone();
    zero["stock"]["length"] = json!(0.0);
    client.send(&json!({"t": "SetJob", "job": zero}));
    let mut waited = client.until(|m| kind(m) == "Error");
    let error = waited.pop().unwrap();
    skipped.extend(waited);
    assert_eq!(error["code"], json!("job"), "{error}");
    assert!(
        error["text"].as_str().unwrap_or("").contains("length"),
        "{error}"
    );

    let mut far = good.clone();
    far["stock"]["x"] = json!(200_000.0);
    client.send(&json!({"t": "SetJob", "job": far}));
    let mut waited = client.until(|m| kind(m) == "Error");
    let error = waited.pop().unwrap();
    skipped.extend(waited);
    assert_eq!(error["code"], json!("job"), "{error}");
    assert!(
        error["text"].as_str().unwrap_or("").contains('x'),
        "{error}"
    );

    let after = play_out(&mut client);
    assert!(
        after
            .iter()
            .all(|m| kind(m) != "Hello" && kind(m) != "Reset"),
        "a refused SetJob restarted the run"
    );

    // A second server that was never sent a bad SetJob gives the reference stream.
    let reference_dir = scratch("hzak-a-c7-bad-reference");
    let (_reference, mut reference, _hello) =
        connected(&reference_dir, &config, &["--job", "pine-sign"]);
    let before = play_out(&mut reference);
    assert!(!positions(&before).is_empty());
    let mut played = positions(&skipped);
    played.extend(positions(&after));
    assert_eq!(played, positions(&before));
}

// Criterion 8

#[test]
fn c8_a_change_of_confirm_alone_sends_one_job_message_and_no_reset() {
    let (dir, config) = config_copy("hzak-a-c8-confirm");
    let (_server, mut client, hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    let mut values = hello["job"]["values"].clone();
    values["confirm"] = json!(false);
    client.send(&json!({"t": "SetJob", "job": values}));
    let first = client
        .until(|m| kind(m) == "Job" || kind(m) == "Reset")
        .pop()
        .unwrap();
    assert_eq!(kind(&first), "Job", "{first}");
    assert_eq!(first["job"]["dirty"], json!(true));
    while let Some(next) = client.try_read(Duration::from_millis(500)) {
        assert_ne!(kind(&next), "Reset", "a Reset followed a confirm change");
    }
}

// Criterion 9

#[test]
fn c9_save_writes_a_job_that_loads_to_the_same_values_and_is_listed_sorted() {
    let (dir, config) = config_copy("hzak-a-c9-save");
    let (_server, mut client, hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    let mut values = hello["job"]["values"].clone();
    values["stock"]["x"] = json!(73.0);
    client.send(&json!({"t": "SetJob", "job": values}));
    let _ = client.until(|m| kind(m) == "State");

    client.send(&json!({"t": "SaveJob", "name": "my-sign"}));
    let reply = client
        .until(|m| kind(m) == "Job" || kind(m) == "Error")
        .pop()
        .unwrap();
    assert_eq!(kind(&reply), "Job", "{reply}");
    assert_eq!(reply["job"]["name"], json!("my-sign"));
    assert_eq!(reply["job"]["dirty"], json!(false));

    let file = config.join("jobs/my-sign.toml");
    let text = std::fs::read_to_string(&file).expect("the job file was not written");
    assert_eq!(text.lines().next(), Some("format_version = 1"));

    let other = scratch("hzak-a-c9-reload");
    let (_second, _c, reloaded) = connected(&other, &config, &["--job", "my-sign"]);
    assert_eq!(reloaded["job"]["values"], values, "the saved values differ");
    let listed: Vec<Value> = reloaded["available"]["jobs"].as_array().unwrap().clone();
    assert!(listed.contains(&json!("my-sign")), "{listed:?}");
    let mut sorted = listed.clone();
    sorted.sort_by(|a, b| a.as_str().unwrap().cmp(b.as_str().unwrap()));
    assert_eq!(listed, sorted, "available.jobs is not sorted");
}

#[test]
fn c9_bad_names_get_a_save_error_and_write_nothing() {
    let (dir, config) = config_copy("hzak-a-c9-names");
    let (_server, mut client, _hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    let jobs = config.join("jobs");
    let count_before = std::fs::read_dir(&jobs).unwrap().count();
    let long = "a".repeat(65);
    for name in ["../x", "My Sign", "", long.as_str()] {
        client.send(&json!({"t": "SaveJob", "name": name}));
        let reply = client
            .until(|m| kind(m) == "Job" || kind(m) == "Error")
            .pop()
            .unwrap();
        assert_eq!(kind(&reply), "Error", "name {name:?}: {reply}");
        assert_eq!(reply["code"], json!("save"), "name {name:?}: {reply}");
        assert!(
            reply["text"].as_str().unwrap_or("").contains("a-z"),
            "the rule is not named: {reply}"
        );
    }
    assert!(
        !config.join("x.toml").exists(),
        "../x wrote outside the jobs folder"
    );
    assert_eq!(std::fs::read_dir(&jobs).unwrap().count(), count_before);
}

#[test]
fn c9_an_unwritable_folder_gives_a_save_error() {
    let (dir, config) = config_copy("hzak-a-c9-readonly");
    let jobs = config.join("jobs");
    std::fs::set_permissions(&jobs, std::fs::Permissions::from_mode(0o555)).unwrap();
    let probe = jobs.join("probe-writable.toml");
    if std::fs::write(&probe, "").is_ok() {
        // Running as root: the folder cannot be made unwritable for this test.
        std::fs::remove_file(&probe).unwrap();
        std::fs::set_permissions(&jobs, std::fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("skipped: the test process can write to a read-only folder");
        return;
    }
    let (_server, mut client, _hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    client.send(&json!({"t": "SaveJob", "name": "locked"}));
    let reply = client
        .until(|m| kind(m) == "Job" || kind(m) == "Error")
        .pop()
        .unwrap();
    std::fs::set_permissions(&jobs, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(kind(&reply), "Error", "{reply}");
    assert_eq!(reply["code"], json!("save"), "{reply}");
    assert!(
        !reply["text"].as_str().unwrap_or("").is_empty(),
        "the system's reason is missing: {reply}"
    );
    assert!(!jobs.join("locked.toml").exists());
}

// Criterion 10

#[test]
fn c10_configure_with_a_job_uses_its_machine_tools_material_and_stock() {
    let (dir, config) = config_copy("hzak-a-c10-configure");
    let (_server, mut client, hello) = connected(&dir, &config, &[]);
    assert!(hello["config"]["job"].is_null());
    client.send(&json!({"t": "Configure", "job": "pine-sign"}));
    // A State of the old run may still be queued before the Hello of the new one.
    let mut restart = client.until(|m| kind(m) == "Hello");
    restart.extend(client.until(|m| kind(m) == "State"));
    let new_hello = restart
        .iter()
        .find(|m| kind(m) == "Hello")
        .expect("no Hello after Configure");
    assert_eq!(new_hello["config"]["job"], json!("pine-sign"));
    assert_eq!(new_hello["config"]["machine"], json!("hobby-router"));
    assert_eq!(new_hello["config"]["tools"], json!("hobby-tools"));
    assert_eq!(new_hello["config"]["material"], json!("pine"));
    assert_eq!(new_hello["stock"]["x0"], json!(50.0));
    assert!(restart.iter().any(|m| kind(m) == "Reset"));
    assert_eq!(restart.last().unwrap()["at_ns"], json!(0));
}

#[test]
fn c10_new_job_is_the_files_job_with_confirm_true_and_no_name() {
    let (dir, config) = config_copy("hzak-a-c10-new");
    let (_server, mut client, _hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    client.send(&json!({"t": "NewJob"}));
    let reply = client
        .until(|m| kind(m) == "Job" || kind(m) == "Hello")
        .pop()
        .unwrap();
    let job = &reply["job"];
    assert!(job["name"].is_null(), "{reply}");
    assert_eq!(job["dirty"], json!(true));
    assert_eq!(job["values"]["confirm"], json!(true));
    assert_eq!(job["values"]["anchor"], json!("machine"));
    assert!(job["values"]["start_tool"].is_null() || job["values"]["start_tool"] == json!(null));

    let base_dir = scratch("hzak-a-c10-base");
    let (_base, _c, base) = connected(
        &base_dir,
        &config,
        &[
            "--machine",
            "hobby-router",
            "--material",
            "pine",
            "--tools",
            "hobby-tools",
        ],
    );
    assert_eq!(
        job["values"]["stock"], base["job"]["values"]["stock"],
        "the new job's stock is not the material's blank"
    );
    assert_eq!(job["values"]["machine"], json!("hobby-router"));
}

// Criterion 11

#[test]
fn c11_a_live_run_with_a_job_refuses_set_job_while_running_and_still_saves() {
    let (dir, config) = config_copy("hzak-a-c11-live");
    let events_free = stand_in();
    let gcode = fixture("grblhal-3axis.nc");
    let config_s = config.to_str().unwrap().to_owned();
    let gcode_s = gcode.to_str().unwrap().to_owned();
    let firmware = events_free.to_str().unwrap().to_owned();
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--gcode",
            &gcode_s,
            "--firmware",
            &firmware,
            "--config",
            &config_s,
            "--job",
            "pine-sign",
        ],
    );
    let mut client = connect(&mut server);
    let hello = expect_hello(&mut client);
    assert_eq!(hello["job"]["name"], json!("pine-sign"));
    assert_eq!(hello["stock"]["x0"], json!(50.0));
    // Part B (Frage pke1): the run waits in Setup; once started it keeps its job.
    client.send(&json!({"t": "Start"}));

    let mut values = hello["job"]["values"].clone();
    values["stock"]["x"] = json!(73.0);
    client.send(&json!({"t": "SetJob", "job": values}));
    let refusal = client.until(|m| kind(m) == "Error").pop().unwrap();
    assert_eq!(refusal["code"], json!("running"), "{refusal}");

    client.send(&json!({"t": "SaveJob", "name": "live-save"}));
    let reply = client
        .until(|m| kind(m) == "Job" || kind(m) == "Error")
        .pop()
        .unwrap();
    assert_eq!(kind(&reply), "Job", "{reply}");
    assert_eq!(reply["job"]["name"], json!("live-save"));
    assert!(config.join("jobs/live-save.toml").exists());
}

// Criterion 17

#[test]
fn c17_a_stock_outside_the_travel_is_drawn_and_warned_once_for_the_axis() {
    let (dir, config) = config_copy("hzak-a-c17-outside");
    let text = std::fs::read_to_string(config.join("jobs/pine-sign.toml")).unwrap();
    std::fs::write(
        config.join("jobs/outside.toml"),
        text.replace("x = 50", "x = -50"),
    )
    .unwrap();
    let (_server, _client, hello) = connected(&dir, &config, &["--job", "outside"]);
    assert_eq!(hello["stock"]["x0"], json!(-50.0));
    let warnings: Vec<String> = hello["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(Value::to_string)
        .filter(|w| w.contains("stock_outside_travel"))
        .collect();
    assert_eq!(warnings.len(), 1, "{}", hello["warnings"]);
    assert!(
        warnings[0].contains('X'),
        "the axis is not named: {}",
        warnings[0]
    );
}

// Tester's edge tests (after reading the part A diff: the job file reader, the save path, the setup of values).

/// Starts the server with `--job name` for each file and checks that the start fails with one error line for the file.
/// `expect` is the line the error must name (`None`: any line) and a word the message must contain.
fn assert_startup_fails(
    dir: &Path,
    config: &Path,
    cases: &[(&str, String, Option<u32>, &str)],
) -> Vec<String> {
    let mut failures = Vec::new();
    for (name, text, line, word) in cases {
        std::fs::write(config.join("jobs").join(format!("{name}.toml")), text).unwrap();
        let mut server = start(dir, config, &["--job", name]);
        let (status, stderr) = server.wait(20);
        if status.success() {
            failures.push(format!("{name}: the server started"));
            continue;
        }
        let marker = format!("{name}.toml:");
        let hits: Vec<&str> = stderr.lines().filter(|l| l.contains(&marker)).collect();
        if hits.len() != 1 {
            failures.push(format!(
                "{name}: {} error lines for the file: {stderr}",
                hits.len()
            ));
            continue;
        }
        let after = hits[0].split_once(&marker).unwrap().1;
        let mut parts = after.splitn(3, ':');
        let got_line: Option<u32> = parts.next().and_then(|l| l.parse().ok());
        if line.is_some_and(|expected| got_line != Some(expected)) {
            failures.push(format!("{name}: expected line {line:?}, got {after:?}"));
        }
        if !after.contains(word) {
            failures.push(format!(
                "{name}: the error does not name {word:?}: {after:?}"
            ));
        }
    }
    failures
}

#[test]
fn edge_missing_job_file_fails_at_start_naming_the_job() {
    let (dir, config) = config_copy("hzak-a-edge-missing");
    let mut server = start(&dir, &config, &["--job", "no-such-job"]);
    let (status, stderr) = server.wait(20);
    assert!(!status.success(), "a missing job file started the server");
    assert!(stderr.contains("no-such-job"), "{stderr}");
}

#[test]
fn edge_empty_and_versionless_job_files_fail_at_start() {
    let (dir, config) = config_copy("hzak-a-edge-empty");
    let failures = assert_startup_fails(
        &dir,
        &config,
        &[
            ("empty-file", String::new(), None, "format_version"),
            (
                "no-version",
                BASE.replacen("format_version = 1\n", "", 1),
                None,
                "format_version",
            ),
        ],
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn edge_zero_negative_and_too_new_values_fail_at_start() {
    let (dir, config) = config_copy("hzak-a-edge-sizes");
    let failures = assert_startup_fails(
        &dir,
        &config,
        &[
            (
                "width-zero",
                BASE.replace("width = 90", "width = 0"),
                Some(8),
                "width",
            ),
            (
                "width-negative",
                BASE.replace("width = 90", "width = -5"),
                Some(8),
                "width",
            ),
            (
                "thickness-zero",
                BASE.replace("thickness = 18", "thickness = 0"),
                Some(9),
                "thickness",
            ),
            (
                "length-negative",
                BASE.replace("length = 160", "length = -5"),
                Some(7),
                "length",
            ),
            (
                "version-99",
                BASE.replacen("format_version = 1", "format_version = 99", 1),
                Some(1),
                "format_version",
            ),
        ],
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn edge_stock_larger_than_the_table_is_accepted_and_warned() {
    let (dir, config) = config_copy("hzak-a-edge-large");
    std::fs::write(
        config.join("jobs/too-long.toml"),
        BASE.replace("length = 160", "length = 2000"),
    )
    .unwrap();
    let (_server, _client, hello) = connected(&dir, &config, &["--job", "too-long"]);
    assert_eq!(hello["stock"]["x1"], json!(2050.0));
    let warnings = hello["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w.to_string().contains("stock_outside_travel"))
        .count();
    assert_eq!(warnings, 1, "{}", hello["warnings"]);
}

#[test]
fn edge_a_huge_block_gets_a_coarser_cell_and_never_fails() {
    let (dir, config) = config_copy("hzak-a-edge-huge");
    std::fs::write(
        config.join("jobs/huge.toml"),
        BASE.replace("length = 160", "length = 100000")
            .replace("width = 90", "width = 100000")
            .replace("thickness = 18", "thickness = 10"),
    )
    .unwrap();
    let (_server, _client, hello) = connected(&dir, &config, &["--job", "huge"]);
    let cell = hello["stock"]["cell"].as_f64().unwrap();
    let nx = hello["stock"]["nx"].as_f64().unwrap();
    let ny = hello["stock"]["ny"].as_f64().unwrap();
    assert!(cell >= 0.15, "cell {cell}");
    assert!(nx * ny <= 4_000_000.0, "{nx} x {ny} cells");
    assert!(
        (cell / 0.05 - (cell / 0.05).round()).abs() < 1e-9,
        "cell {cell} is not a multiple of 0.05"
    );
}

#[test]
fn edge_invalid_set_job_values_are_refused_and_the_run_goes_on() {
    let (dir, config) = config_copy("hzak-a-edge-setjob");
    let (_server, mut client, hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    let good = hello["job"]["values"].clone();
    let cases: Vec<(&str, Value)> = vec![
        ("width -5", {
            let mut v = good.clone();
            v["stock"]["width"] = json!(-5.0);
            v
        }),
        ("thickness 0", {
            let mut v = good.clone();
            v["stock"]["thickness"] = json!(0.0);
            v
        }),
        ("thickness 1001", {
            let mut v = good.clone();
            v["stock"]["thickness"] = json!(1001.0);
            v
        }),
        ("length 100001", {
            let mut v = good.clone();
            v["stock"]["length"] = json!(100_001.0);
            v
        }),
        ("anchor middle", {
            let mut v = good.clone();
            v["anchor"] = json!("middle");
            v
        }),
        ("start tool 100", {
            let mut v = good.clone();
            v["start_tool"] = json!(100);
            v
        }),
        ("start tool 0", {
            let mut v = good.clone();
            v["start_tool"] = json!(0);
            v
        }),
        ("unknown machine", {
            let mut v = good.clone();
            v["machine"] = json!("no-such");
            v
        }),
        ("plate on a machine without one", {
            let mut v = good.clone();
            v["plate"] = json!({"x": 80.0, "y": 40.0});
            v
        }),
        ("mount program 0", {
            let mut v = good.clone();
            v["mounts"] = json!([{"program": 0, "tool": 3}]);
            v
        }),
        ("two mounts for program 2", {
            let mut v = good.clone();
            v["mounts"] = json!([{"program": 2, "tool": 3}, {"program": 2, "tool": 4}]);
            v
        }),
    ];
    let mut failures = Vec::new();
    // The first burst after `Hello` (with the `Position` at 0) arrives while the loop waits for the first error; it is
    // kept so that the whole stream is compared to the reference at the end.
    let mut seen = Vec::new();
    for (label, values) in cases {
        client.send(&json!({"t": "SetJob", "job": values}));
        let mut burst = client.until(|m| kind(m) == "Error" || kind(m) == "Hello");
        let reply = burst.pop().unwrap();
        seen.extend(burst);
        if kind(&reply) != "Error" || reply["code"] != json!("job") {
            failures.push(format!("{label}: expected Error job, got {reply}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    seen.extend(play_out(&mut client));
    let after = seen;
    assert!(
        after
            .iter()
            .all(|m| kind(m) != "Hello" && kind(m) != "Reset"),
        "a refused SetJob restarted the run"
    );
    let reference_dir = scratch("hzak-a-edge-setjob-ref");
    let (_reference, mut reference, _hello) =
        connected(&reference_dir, &config, &["--job", "pine-sign"]);
    assert_eq!(positions(&after), positions(&play_out(&mut reference)));
}

#[test]
fn edge_a_set_job_during_playback_restarts_paused_at_zero() {
    let (dir, config) = config_copy("hzak-a-edge-playing");
    let (_server, mut client, hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    // pine-sign has `confirm`, which would hold the clock at the first manual change (spec hzak part C): switched off
    // first (a change of `confirm` alone sends `Job` and restarts nothing), so that the clock plays.
    let mut unconfirmed = hello["job"]["values"].clone();
    unconfirmed["confirm"] = json!(false);
    client.send(&json!({"t": "SetJob", "job": unconfirmed}));
    client.until(|m| kind(m) == "Job");
    client.send(&json!({"t": "Play"}));
    let mut seen = 0;
    while seen < 3 {
        if kind(&client.read()) == "Position" {
            seen += 1;
        }
    }
    let mut values = hello["job"]["values"].clone();
    values["stock"]["x"] = json!(73.0);
    client.send(&json!({"t": "SetJob", "job": values}));
    let all = client.until(|m| kind(m) == "State");
    // Positions that were already on their way when `SetJob` arrived come before the restart's `Hello`.
    let restart = &all[all
        .iter()
        .position(|m| kind(m) == "Hello")
        .expect("a Hello")..];
    assert!(
        restart.iter().any(|m| kind(m) == "Reset"),
        "no Reset while playing"
    );
    let state = restart.last().unwrap();
    assert_eq!(state["playing"], json!(false), "{state}");
    assert_eq!(state["at_ns"], json!(0), "{state}");
    assert!(
        restart
            .iter()
            .all(|m| kind(m) != "Position" || m["at_ns"] == json!(0)),
        "playback went on after the restart"
    );
}

#[test]
fn edge_a_client_with_stream_format_5_gets_a_decode_error_naming_7_and_5() {
    let (dir, config) = config_copy("hzak-a-edge-format5");
    let (_server, _client, mut hello) = connected(&dir, &config, &[]);
    hello["format_version"] = json!(5);
    let text = hello.to_string();
    let outcome = machsim_core::stream::decode_server(1, &text);
    let message = match outcome {
        Err(error) => error.to_string(),
        Ok(_) => panic!("a format 5 Hello decoded"),
    };
    assert!(message.contains("15") && message.contains('5'), "{message}");
}

#[test]
fn edge_save_replaces_the_file_and_leaves_no_temporary_file() {
    let (dir, config) = config_copy("hzak-a-edge-replace");
    let (_server, mut client, hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    let mut values = hello["job"]["values"].clone();
    values["stock"]["x"] = json!(60.0);
    client.send(&json!({"t": "SetJob", "job": values}));
    let _ = client.until(|m| kind(m) == "State");
    client.send(&json!({"t": "SaveJob", "name": "twice"}));
    let _ = client.until(|m| kind(m) == "Job" || kind(m) == "Error");
    values["stock"]["x"] = json!(70.0);
    client.send(&json!({"t": "SetJob", "job": values}));
    let _ = client.until(|m| kind(m) == "State");
    client.send(&json!({"t": "SaveJob", "name": "twice"}));
    let reply = client
        .until(|m| kind(m) == "Job" || kind(m) == "Error")
        .pop()
        .unwrap();
    assert_eq!(kind(&reply), "Job", "{reply}");
    let leftovers: Vec<String> = std::fs::read_dir(config.join("jobs"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| {
            n.starts_with('.')
                || std::path::Path::new(n)
                    .extension()
                    .is_some_and(|e| e == "tmp")
        })
        .collect();
    assert!(leftovers.is_empty(), "temporary files left: {leftovers:?}");
    let text = std::fs::read_to_string(config.join("jobs/twice.toml")).unwrap();
    assert!(text.contains("x = 70"), "{text}");
    assert!(!text.contains("x = 60"), "the old file survived: {text}");
}

#[test]
fn edge_configure_with_an_unknown_job_is_an_error_and_the_run_goes_on() {
    let (dir, config) = config_copy("hzak-a-edge-configure");
    let (_server, mut client, _hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    client.send(&json!({"t": "Configure", "job": "no-such"}));
    let reply = client
        .until(|m| kind(m) == "Error" || kind(m) == "Hello")
        .pop()
        .unwrap();
    assert_eq!(kind(&reply), "Error", "{reply}");
    // Spec: `job` for invalid values or files; the code `config` is what ed3f's Configure answers for an unknown name.
    assert!(
        reply["code"] == json!("job") || reply["code"] == json!("config"),
        "{reply}"
    );
    let after = play_out(&mut client);
    assert!(
        after
            .iter()
            .all(|m| kind(m) != "Hello" && kind(m) != "Reset")
    );
}

// Review findings (lead, 2026-12-13): choices on a job read from its file, names, the stock flag.

/// Waits for the `Hello` of a restart and its closing `State`.
fn restart_after(client: &mut Raw) -> Vec<Value> {
    let mut messages = client.until(|m| kind(m) == "Hello");
    messages.extend(client.until(|m| kind(m) == "State"));
    messages
}

fn hello_of(messages: &[Value]) -> &Value {
    messages
        .iter()
        .find(|m| kind(m) == "Hello")
        .expect("no Hello")
}

#[test]
fn review_a_machine_without_pads_can_be_chosen_for_a_job_read_from_its_file() {
    let (dir, config) = config_copy("hzak-a-review-machine");
    let (_server, mut client, hello) = connected(&dir, &config, &["--job", "probe-demo"]);
    assert_eq!(hello["job"]["values"]["plate"]["x"], json!(80.0));
    client.send(&json!({"t": "Configure", "machine": "hobby-router"}));
    let restart = restart_after(&mut client);
    let new_hello = hello_of(&restart);
    assert_eq!(new_hello["config"]["machine"], json!("hobby-router"));
    assert!(new_hello["job"]["values"]["plate"].is_null());
    assert!(new_hello["job"]["values"]["setter"].is_null());
    // The values differ from the file now: the job is unsaved, as after an edit.
    assert_eq!(new_hello["job"]["dirty"], json!(true));
}

#[test]
fn review_a_material_voids_the_stock_of_a_job_read_from_its_file() {
    let (dir, config) = config_copy("hzak-a-review-material");
    let (_server, mut client, _hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    client.send(&json!({"t": "Configure", "material": "acrylic"}));
    let restart = restart_after(&mut client);
    let new_hello = hello_of(&restart);
    assert_eq!(new_hello["config"]["material"], json!("acrylic"));
    // Acrylic's own blank, not the 160 x 90 x 18 block of the file.
    assert_ne!(new_hello["stock"]["x1"], json!(210.0));
    assert_eq!(new_hello["job"]["dirty"], json!(true));
}

#[test]
fn review_the_names_of_a_job_file_stay_the_files_after_an_edit() {
    let (dir, config) = config_copy("hzak-a-review-names");
    let (_server, mut client, hello) = connected(&dir, &config, &["--job", "pine-sign"]);
    let mut values = hello["job"]["values"].clone();
    values["stock"]["x"] = json!(73.0);
    client.send(&json!({"t": "SetJob", "job": values}));
    restart_after(&mut client);
    // The file now says acrylic; Reload reads the file again, as without the edit before.
    let path = config.join("jobs/pine-sign.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("material = \"pine\""));
    std::fs::write(
        &path,
        text.replace("material = \"pine\"", "material = \"acrylic\""),
    )
    .unwrap();
    client.send(&json!({"t": "Reload"}));
    let restart = restart_after(&mut client);
    assert_eq!(hello_of(&restart)["config"]["material"], json!("acrylic"));
}

#[test]
fn review_an_edit_of_a_stock_the_flag_fixes_is_an_error_not_a_silent_no_op() {
    let (dir, config) = config_copy("hzak-a-review-flag");
    let (_server, mut client, hello) = connected(
        &dir,
        &config,
        &["--job", "pine-sign", "--stock", "0,0,50,50,10"],
    );
    let mut values = hello["job"]["values"].clone();
    values["stock"]["x"] = json!(20.0);
    client.send(&json!({"t": "SetJob", "job": values}));
    let error = client.until(|m| kind(m) == "Error").pop().unwrap();
    assert_eq!(error["code"], json!("job"));
    assert!(error["text"].as_str().unwrap().contains("--stock"));
}
