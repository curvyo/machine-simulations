//! Tester's black-box edge checks of spec qrdr Part A and Part B, for `machsim-ctl` against the built grblHAL Simulator
//! (`#[ignore]`, named by the edge). Covered: S above `$30`; S0 with M3 on; M4 at standstill; M5 in the middle of a move; `$32=0`
//! on a laser; feed hold and resume with the beam; soft reset with the beam on; every laser catalog entry; a laser program on
//! a mill; FluidNC with a laser (the `$` lines must not go there); sender mode with a laser (`$$`); the laser scenario file.
//! Written from the specification and the shipped files; the expected values are the spec's rules, not the code's output.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value
)]

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::Value;

const TICKS_PER_SECOND: u64 = 16_000_000;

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
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut words = line.split_whitespace();
            let tick = words.next().unwrap().parse::<u64>().unwrap();
            let kind = words.next().unwrap().to_owned();
            Ev {
                tick,
                kind,
                fields: words.map(str::to_owned).collect(),
            }
        })
        .collect()
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tester-qrdr-edges-{name}"));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

/// `machsim-ctl run` on a program, as fast as possible; returns (success, stderr, events, dump).
fn run(
    dir: &Path,
    machine: &str,
    program: &Path,
    setup: &[&str],
) -> (bool, String, Vec<Ev>, Value) {
    let mut command = Command::new("timeout");
    command
        .arg("900")
        .arg(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .arg("--events")
        .arg(dir.join("events.txt"))
        .arg("--gcode")
        .arg(program)
        .arg("--config")
        .arg(root().join("config"))
        .arg("--machine")
        .arg(machine)
        .args(["--speed", "0", "--exit-when-idle"])
        .arg("--dump")
        .arg(dir.join("dump.json"));
    for line in setup {
        command.arg("--setup").arg(line);
    }
    let output = command.output().unwrap();
    let events = fs::read_to_string(dir.join("events.txt")).unwrap_or_default();
    let dump = fs::read_to_string(dir.join("dump.json"))
        .map_or(Value::Null, |text| serde_json::from_str(&text).unwrap());
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        parse(&events),
        dump,
    )
}

fn q_values(events: &[Ev]) -> Vec<f64> {
    events
        .iter()
        .filter(|e| e.kind == "Q")
        .map(|e| e.fields[0].parse::<f64>().unwrap())
        .collect()
}

fn x_steps(events: &[Ev]) -> usize {
    events
        .iter()
        .filter(|e| e.kind == "S")
        .filter(|e| e.fields[0].parse::<u32>().unwrap() & 1 == 1)
        .count()
}

fn setting(dump: &Value, key: &str) -> String {
    dump["firmware"]["settings"]["values"][key]
        .as_str()
        .unwrap_or_else(|| panic!("setting ${key} is not in the dump"))
        .to_owned()
}

/// The ticks of the step lines after `L <n>` up to the next `L` line.
fn steps_of_line(events: &[Ev], n: u32) -> Vec<u64> {
    let start = events
        .iter()
        .position(|e| e.kind == "L" && e.fields[0] == n.to_string())
        .unwrap_or_else(|| panic!("no L {n} line"));
    events[start + 1..]
        .iter()
        .take_while(|e| e.kind != "L")
        .filter(|e| e.kind == "S")
        .map(|e| e.tick)
        .collect()
}

// ---- S above $30 and S0 -----------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator (edge: S above $30)"]
fn edge_s_above_30_never_gives_more_power_than_the_setting() {
    let dir = scratch("s-above-30");
    let program = write(&dir, "p.nc", "G21 G90 F600\nM4 S30000\nG1 X1\nM5\n");
    let (ok, stderr, events, _) = run(&dir, "diode-laser-10w", &program, &["$32=1"]);
    assert!(ok, "{stderr}");
    let qs = q_values(&events);
    assert!(!qs.is_empty(), "the laser fires");
    assert!(
        qs.iter().all(|&s| s <= 1000.0 + 1e-9),
        "no Q above $30 = 1000: {qs:?}"
    );
    assert!(
        qs.iter().any(|&s| (s - 1000.0).abs() < 1e-9),
        "the firmware clamps to 1000.000: {qs:?}"
    );
}

#[test]
#[ignore = "needs the built grblHAL Simulator (edge: S0 with M3 on)"]
fn edge_s0_with_m3_on_moves_but_fires_nothing() {
    let dir = scratch("s0-m3");
    let program = write(&dir, "p.nc", "G21 G90 F600\nM3 S0\nG1 X1\nM5\n");
    let (ok, stderr, events, _) = run(&dir, "diode-laser-10w", &program, &["$32=1"]);
    assert!(ok, "{stderr}");
    assert!(
        events.iter().any(|e| e.body() == "M 1 0 0.000"),
        "M3 S0 sets the beam on at power 0"
    );
    assert!(
        q_values(&events).iter().all(|&s| s == 0.0),
        "no Q above 0 for S0"
    );
    assert_eq!(x_steps(&events), 250, "the X move still steps");
}

#[test]
#[ignore = "needs the built grblHAL Simulator (edge: M4 at standstill)"]
fn edge_m4_at_standstill_gives_no_power() {
    let dir = scratch("m4-still");
    let program = write(&dir, "p.nc", "G21 G90 F600\nM4 S500\nG4 P0.5\nM5\n");
    let (ok, stderr, events, _) = run(&dir, "diode-laser-10w", &program, &["$32=1"]);
    assert!(ok, "{stderr}");
    assert!(
        events.iter().any(|e| e.body() == "M 1 1 0.000"),
        "M4 S500 sets M 1 1 with power 0 at standstill"
    );
    assert!(
        q_values(&events).iter().all(|&s| s == 0.0),
        "M4 at standstill gives no power: {:?}",
        q_values(&events)
    );
}

#[test]
#[ignore = "needs the built grblHAL Simulator (edge: M5 in the middle of a move)"]
fn edge_m5_between_two_moves_ends_the_beam_before_the_next_steps() {
    let dir = scratch("m5-move");
    let program = write(
        &dir,
        "p.nc",
        "G21 G90 F600\nM3 S500\nG1 X1\nG1 X2 F600\nM5\nG1 X3\n",
    );
    let (ok, stderr, events, _) = run(&dir, "diode-laser-10w", &program, &["$32=1"]);
    assert!(ok, "{stderr}");
    let last_x2 = *steps_of_line(&events, 4).last().unwrap();
    let first_x3 = steps_of_line(&events, 6)[0];
    let m5 = events
        .iter()
        .find(|e| e.body() == "M 0 0 0.000" && e.tick > last_x2)
        .expect("M5 after the last step of G1 X2");
    assert!(
        m5.tick < first_x3,
        "M5 must come before the first step of G1 X3"
    );
    assert!(
        q_values(&events)
            .iter()
            .zip(events.iter().filter(|e| e.kind == "Q"))
            .all(|(&s, e)| s == 0.0 || e.tick < m5.tick),
        "no power above 0 is set after M5"
    );
    assert_eq!(x_steps(&events), 750, "X 3 mm at 250 steps/mm");
}

// ---- $32=0 on a laser -------------------------------------------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator (edge: $32=0 on a laser)"]
fn edge_32_0_on_a_laser_is_spindle_mode_with_no_q_lines() {
    let dir = scratch("32-0");
    let program = root().join("tests/fixtures/laser-mode.nc");
    let (ok, stderr, events, dump) = run(&dir, "diode-laser-10w", &program, &["$32=0"]);
    assert!(ok, "{stderr}");
    assert!(
        events.iter().all(|e| e.kind != "Q"),
        "no Q lines with $32=0"
    );
    assert!(
        events.iter().any(|e| e.body() == "M 1 0 500.000"),
        "the M3 S500 still gives its S"
    );
    assert_eq!(setting(&dump, "32"), "0");
}

// ---- a laser program on a mill, and a mill job on a laser --------------------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator (edge: laser program on a mill)"]
fn edge_a_laser_program_on_a_mill_fires_no_q_and_keeps_32_0() {
    let dir = scratch("laser-on-mill");
    let program = root().join("tests/fixtures/laser-mode.nc");
    let (ok, stderr, events, dump) = run(&dir, "hobby-router", &program, &[]);
    assert!(ok, "{stderr}");
    assert!(
        events.iter().all(|e| e.kind != "Q"),
        "a mill gets no Q lines"
    );
    assert_eq!(setting(&dump, "32"), "0", "a mill is not put in laser mode");
}

// ---- feed hold, resume and soft reset with the beam (sender mode, real time) -------------------------------------------

struct Sim(Child);

impl Drop for Sim {
    fn drop(&mut self) {
        // The command line starts the grblHAL Simulator as its child: kill the whole process group (see `process_group`
        // at the spawns), or the simulator outlives the test.
        let _ = Command::new("kill")
            .arg("-KILL")
            .arg(format!("-{}", self.0.id()))
            .status();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn connect(port: u16) -> TcpStream {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Ok(stream) = TcpStream::connect(("127.0.0.1", port)) {
            // A reply that never comes fails the test instead of hanging the run.
            stream
                .set_read_timeout(Some(Duration::from_secs(60)))
                .unwrap();
            return stream;
        }
        assert!(
            Instant::now() < deadline,
            "the simulator does not listen on {port}"
        );
        sleep(Duration::from_millis(100));
    }
}

/// Sends one line and reads the replies up to its `ok` (or the first `error:` line).
fn send_line(stream: &mut TcpStream, reader: &mut BufReader<TcpStream>, line: &str) -> Vec<String> {
    stream.write_all(format!("{line}\n").as_bytes()).unwrap();
    let mut replies = Vec::new();
    loop {
        let mut reply = String::new();
        reader.read_line(&mut reply).unwrap();
        let reply = reply.trim_end().to_owned();
        let done = reply == "ok" || reply.starts_with("error:");
        replies.push(reply);
        if done {
            return replies;
        }
    }
}

/// Starts a real-time sender run on the 10 W laser with `$32=1` and returns the process, its event file and its port.
fn start_sender(dir: &Path) -> (Sim, PathBuf, u16) {
    let port = free_port();
    let events = dir.join("events.txt");
    let child = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .process_group(0)
        .arg("run")
        .arg("--events")
        .arg(&events)
        .arg("--tcp")
        .arg(format!("127.0.0.1:{port}"))
        .arg("--config")
        .arg(root().join("config"))
        .arg("--machine")
        .arg("diode-laser-10w")
        .args(["--setup", "$32=1", "--speed", "1", "--exit-when-idle"])
        .stdout(File::create(dir.join("out.txt")).unwrap())
        .stderr(File::create(dir.join("err.txt")).unwrap())
        .spawn()
        .unwrap();
    (Sim(child), events, port)
}

/// Waits for the simulator to exit (idle) or fails after `limit`.
fn wait_for_exit(sim: &mut Sim, limit: Duration) {
    let deadline = Instant::now() + limit;
    loop {
        if sim.0.try_wait().unwrap().is_some() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the run did not end within {limit:?}"
        );
        sleep(Duration::from_millis(200));
    }
}

#[test]
#[ignore = "needs the built grblHAL Simulator; real-time sender run of about 10 s (edge: feed hold and resume with the beam)"]
fn edge_feed_hold_turns_the_beam_off_and_resume_turns_it_back_on() {
    let dir = scratch("hold");
    let (mut sim, events_path, port) = start_sender(&dir);
    let mut stream = connect(port);
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    send_line(&mut stream, &mut reader, "G21 G90 F300");
    send_line(&mut stream, &mut reader, "M4 S500");
    send_line(&mut stream, &mut reader, "G1 X50");
    sleep(Duration::from_secs(2));
    stream.write_all(b"!").unwrap();
    sleep(Duration::from_secs(2));
    stream.write_all(b"~").unwrap();
    sleep(Duration::from_millis(500));
    send_line(&mut stream, &mut reader, "M5");
    // The simulator exits when no sender is connected: the reader holds a clone of the socket too.
    drop(reader);
    drop(stream);
    wait_for_exit(&mut sim, Duration::from_secs(120));
    drop(sim);

    let events = parse(&fs::read_to_string(events_path).unwrap());
    let steps: Vec<u64> = events
        .iter()
        .filter(|e| e.kind == "S")
        .map(|e| e.tick)
        .collect();
    let gap = steps
        .windows(2)
        .enumerate()
        .find(|(_, pair)| pair[1] - pair[0] >= TICKS_PER_SECOND)
        .map(|(i, _)| i)
        .expect("the hold leaves a gap of at least 1 s between two steps");
    let (before, after) = (steps[gap], steps[gap + 1]);
    let last_q_before = events.iter().rfind(|e| e.kind == "Q" && e.tick <= before);
    assert!(
        last_q_before.is_some_and(|e| e.fields[0] == "0.000"),
        "the last power before the hold must be 0: {:?}",
        last_q_before.map(Ev::body)
    );
    assert!(
        events
            .iter()
            .any(|e| e.kind == "Q" && e.tick >= after && e.fields[0].parse::<f64>().unwrap() > 0.0),
        "the beam comes back on after the resume"
    );
}

#[test]
#[ignore = "needs the built grblHAL Simulator; real-time sender run (edge: soft reset while the beam is on)"]
fn edge_soft_reset_with_the_beam_on_turns_it_off_and_stops_the_motion() {
    let dir = scratch("reset");
    let (mut sim, events_path, port) = start_sender(&dir);
    let mut stream = connect(port);
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    send_line(&mut stream, &mut reader, "G21 G90 F300");
    send_line(&mut stream, &mut reader, "M4 S500");
    send_line(&mut stream, &mut reader, "G1 X50");
    sleep(Duration::from_secs(2));
    stream.write_all(&[0x18]).unwrap();
    drop(reader);
    drop(stream);
    wait_for_exit(&mut sim, Duration::from_secs(120));
    drop(sim);

    let events = parse(&fs::read_to_string(events_path).unwrap());
    // The power in effect is the S of the latest M or Q line; after the reset the latest one must be 0 and the beam off.
    let last_power = events
        .iter()
        .rfind(|e| e.kind == "M" || e.kind == "Q")
        .expect("an M or Q line");
    // M lines are `M <on> <ccw> <S>`, Q lines are `Q <S> <duty> <period>`.
    let power = if last_power.kind == "M" {
        &last_power.fields[2]
    } else {
        &last_power.fields[0]
    };
    assert_eq!(
        power,
        "0.000",
        "after the soft reset the power in effect is 0: {}",
        last_power.body()
    );
    let last_m = events.iter().rfind(|e| e.kind == "M").unwrap();
    assert_eq!(
        last_m.fields[0], "0",
        "after the soft reset the last M line says beam off"
    );
    assert!(
        x_steps(&events) < 50 * 250,
        "the soft reset stops the 50 mm move early: {} steps",
        x_steps(&events)
    );
}

// ---- every laser catalog entry, sender mode, and the laser scenario ----------------------------------------------------

#[test]
#[ignore = "needs the built grblHAL Simulator (edge: every laser catalog entry runs with the laser setup lines)"]
fn edge_every_laser_catalog_entry_runs_with_the_laser_setup_lines() {
    let listing = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("machines")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&listing.stdout).into_owned();
    let lasers: Vec<String> = text
        .lines()
        .filter(|l| {
            l.starts_with("db:")
                && l.split_whitespace().nth(1) == Some("laser")
                && !l.contains("known, not yet described")
                && !l.contains("work area not known")
        })
        .map(|l| l.split_whitespace().next().unwrap().to_owned())
        .collect();
    assert!(
        lasers.len() >= 9,
        "the catalog lists its laser entries: {lasers:?}"
    );
    for machine in lasers {
        let dir = scratch(&format!("catalog-{}", machine.replace([':', '-'], "_")));
        let program = write(&dir, "p.nc", "G21 G90 F600\nM4 S500\nG1 X1\nM5\n");
        let (ok, stderr, _, dump) = run(&dir, &machine, &program, &[]);
        assert!(ok, "{machine}: {stderr}");
        assert_eq!(setting(&dump, "32"), "1", "{machine}: $32=1");
        assert_eq!(setting(&dump, "31"), "0.000", "{machine}: $31=0");
    }
}

#[test]
#[ignore = "needs the built grblHAL Simulator (edge: FluidNC with a laser, the $ lines must not go to FluidNC)"]
fn edge_fluidnc_with_a_laser_gets_no_dollar_lines_and_runs() {
    let dir = scratch("fluid-laser");
    // Not `laser-mode.nc`: it uses M4, which FluidNC's default config rejects with error:20 (no reversible spindle); that is
    // the controller's own word set, not the setup lines under test. M3 is accepted.
    let program = dir.join("program.nc");
    std::fs::write(&program, "G21 G90 F600\nM3 S500\nG1 X1\nG4 P0.1\nM5\n").unwrap();
    let output = Command::new("timeout")
        .arg("900")
        .arg(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("run")
        .arg("--events")
        .arg(dir.join("events.txt"))
        .arg("--gcode")
        .arg(&program)
        .arg("--config")
        .arg(root().join("config"))
        .arg("--machine")
        .arg("diode-laser-10w")
        .args([
            "--controller",
            "fluidnc",
            "--speed",
            "0",
            "--exit-when-idle",
        ])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        !stderr.contains("firmware rejected setup line"),
        "the laser setup lines (spec: grblHAL only) must not be sent to FluidNC: {stderr}"
    );
    assert!(output.status.success(), "{stderr}");
}

#[test]
#[ignore = "needs the built grblHAL Simulator (edge: sender mode with a laser answers $$ with the setup lines)"]
fn edge_sender_mode_on_a_laser_lists_the_laser_setup_lines_in_dollar_dollar() {
    let dir = scratch("sender-dollar");
    let (mut sim, _events, port) = start_sender(&dir);
    let mut stream = connect(port);
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let replies = send_line(&mut stream, &mut reader, "$$");
    for expected in ["$32=1", "$30=1000.000", "$31=0.000"] {
        assert!(
            replies.iter().any(|r| r == expected),
            "$$ must list {expected}: {replies:?}"
        );
    }
    drop(stream);
    drop(reader);
    sim.0.kill().ok();
}

#[test]
#[ignore = "needs the built grblHAL Simulator (edge: the laser scenario file runs and sets the laser lines)"]
fn edge_the_laser_scenario_file_sets_the_laser_lines_and_its_own_setting() {
    let dir = scratch("scenario");
    let text = fs::read_to_string(root().join("tests/fixtures/scenarios/laser.toml")).unwrap();
    let absolute = text.replace(
        "config = \"../../../config\"",
        &format!("config = \"{}\"", root().join("config").display()),
    );
    let scenario = write(&dir, "laser.toml", &absolute);
    let control = dir.join("control.sock");
    let mut child = Sim(Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .process_group(0)
        .arg("run")
        .arg("--scenario")
        .arg(&scenario)
        .arg("--events")
        .arg(dir.join("events.txt"))
        .arg("--control")
        .arg(&control)
        .stdout(File::create(dir.join("out.txt")).unwrap())
        .stderr(File::create(dir.join("err.txt")).unwrap())
        .spawn()
        .unwrap());
    let deadline = Instant::now() + Duration::from_secs(120);
    while !control.exists() {
        assert!(
            Instant::now() < deadline,
            "the scenario run has no control socket"
        );
        sleep(Duration::from_millis(200));
    }
    let dump_output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .arg("dump")
        .arg("--control")
        .arg(&control)
        .output()
        .unwrap();
    child.0.kill().ok();
    let dump: Value = serde_json::from_slice(&dump_output.stdout).unwrap();
    assert_eq!(setting(&dump, "32"), "1", "the scenario run is a laser run");
    assert_eq!(
        setting(&dump, "110"),
        "5000.000",
        "the scenario's own $110 line is kept"
    );
}
