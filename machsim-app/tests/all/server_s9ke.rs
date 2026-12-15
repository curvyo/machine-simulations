//! Spec s9ke part A (criteria 1 to 12): the app starts its own server. The child process code is called directly, with a
//! shell script as the server where only the process matters and with the real `machsim-server` where the stream does.

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use machsim_app::cli::{self, Command as Cli};
use machsim_app::model::{Connection, Sim};
use machsim_app::net::{self, NetConfig, NetEvent};
use machsim_app::readout;
use machsim_app::server_child::{self, Started};
use machsim_app::server_host::{Host, Spec};
use machsim_app::server_log::{self, Tail};
use machsim_app::server_state::{self, Card, ServerNote};
use machsim_app::{AppConfig, ServerMode};
use machsim_core::stream::ServerMessage;

use crate::reap;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// An empty folder below the target directory; short, because a socket path has 107 bytes at most.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("s9ke-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A shell script that stands in for the server.
fn script(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("fake-server");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// The real server, built next to the app by the workspace build.
fn real_server() -> PathBuf {
    let app = Path::new(env!("CARGO_BIN_EXE_machsim-app"));
    let bin = server_child::server_binary(None, Some(app));
    assert!(
        bin.is_file(),
        "{} is missing: build the workspace first",
        bin.display()
    );
    bin
}

fn spec(dir: &Path, bin: &Path, flags: &[&str]) -> Spec {
    Spec {
        bin: bin.to_path_buf(),
        flags: flags.iter().map(|flag| (*flag).to_owned()).collect(),
        dir: dir.join("app"),
        log_dir: dir.join("logs"),
        ready_within: Duration::from_secs(15),
    }
}

fn wait_until(what: &str, seconds: u64, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(seconds);
    while !done() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn polled(host: &mut Host, what: &str, mut done: impl FnMut(&Host) -> bool) {
    wait_until(what, 20, || {
        host.poll(false);
        done(host)
    });
}

fn strings(args: &[OsString]) -> Vec<String> {
    args.iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

fn parse(args: &[&str]) -> Result<Cli, String> {
    cli::parse(args.iter().map(|arg| (*arg).to_owned()))
}

fn config(args: &[&str]) -> AppConfig {
    match parse(args) {
        Ok(Cli::Run(config)) => *config,
        other => panic!("{args:?}: {other:?}"),
    }
}

// ---- criterion 1: the arguments, the same Hello -------------------------------------------------------------------------

#[test]
fn c1_the_child_gets_its_socket_the_lifeline_flag_and_the_passed_flags_in_order() {
    let flags: Vec<String> = ["--events", "x.gz", "--machine", "atc-router"]
        .map(String::from)
        .to_vec();
    let args = strings(&server_child::server_args(
        Path::new("/p/server.sock"),
        &flags,
    ));
    assert_eq!(
        args,
        [
            "--socket",
            "/p/server.sock",
            "--exit-on-stdin-eof",
            "--events",
            "x.gz",
            "--machine",
            "atc-router"
        ]
    );
}

#[test]
fn c1_the_flags_after_two_dashes_are_taken_unchanged_and_in_order() {
    let config = config(&[
        "--serve",
        "--",
        "--events",
        "a.gz",
        "--machine",
        "atc-router",
        "--cell",
        "2",
    ]);
    assert_eq!(
        config.server,
        ServerMode::Serve {
            flags: ["--events", "a.gz", "--machine", "atc-router", "--cell", "2"]
                .map(String::from)
                .to_vec(),
            server_bin: None
        }
    );
    // Without flags after `--` the server starts idle (part B); nothing is invented here.
    assert_eq!(
        config_of(&["--serve"]),
        ServerMode::Serve {
            flags: Vec::new(),
            server_bin: None
        }
    );
}

fn config_of(args: &[&str]) -> ServerMode {
    config(args).server
}

/// The first message of a link to `socket`, after it connected.
fn first_message(socket: &Path) -> ServerMessage {
    let link = net::spawn(NetConfig {
        socket: socket.to_path_buf(),
        retry: Duration::from_millis(50),
    });
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if let Ok(NetEvent::Message(message)) = link.events.recv_timeout(Duration::from_millis(100))
        {
            return message;
        }
    }
    panic!("no message from {}", socket.display());
}

#[test]
fn c1_the_app_connects_and_gets_the_hello_of_a_server_started_by_hand() {
    let dir = scratch("c1-hello");
    let events = root().join("tests/fixtures/3axis-lines.events.txt.gz");
    let config_dir = root().join("config");
    let flags = [
        "--events",
        events.to_str().unwrap(),
        "--config",
        config_dir.to_str().unwrap(),
        "--machine",
        "atc-router",
    ];
    let mut host = Host::new(spec(&dir, &real_server(), &flags));
    host.start();
    assert_eq!(host.note, ServerNote::Starting);
    let owned = first_message(&host.socket());

    let by_hand_socket = dir.join("hand.sock");
    let mut by_hand = Command::new(real_server())
        .args(flags)
        .arg("--socket")
        .arg(&by_hand_socket)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let by_hand_hello = first_message(&by_hand_socket);
    reap::kill_tree(&mut by_hand);
    assert!(matches!(owned, ServerMessage::Hello { .. }), "{owned:?}");
    assert_eq!(owned, by_hand_hello);
}

// ---- criterion 2: the binary --------------------------------------------------------------------------------------------

#[test]
fn c2_the_binary_is_the_named_one_else_the_one_next_to_the_app() {
    assert_eq!(
        server_child::server_binary(
            Some(Path::new("/x/machsim-server")),
            Some(Path::new("/a/b/machsim-app"))
        ),
        Path::new("/x/machsim-server")
    );
    assert_eq!(
        server_child::server_binary(None, Some(Path::new("/a/b/machsim-app"))),
        Path::new("/a/b/machsim-server")
    );
    assert_eq!(
        config_of(&["--serve", "--server-bin", "/x/machsim-server"]),
        ServerMode::Serve {
            flags: Vec::new(),
            server_bin: Some("/x/machsim-server".into())
        }
    );
}

#[test]
fn c2_a_missing_binary_is_the_chip_in_the_error_colour_and_nothing_is_started() {
    let dir = scratch("c2-missing");
    let mut host = Host::new(spec(&dir, Path::new("/nonexistent/machsim-server"), &[]));
    host.start();
    let text = "machsim-server not found: /nonexistent/machsim-server";
    assert_eq!(host.note, ServerNote::Missing(text.to_owned()));
    assert!(host.pid().is_none());
    assert!(!dir.join("app").exists(), "no folder, no socket, no child");
    let mut sim = Sim::new(dir.join("s.sock"));
    sim.server = host.note.clone();
    assert_eq!(readout::status(&sim), text);
    assert_eq!(server_state::chip(&sim), Some((text.to_owned(), true)));
    assert_eq!(server_state::card(&sim), None, "nothing to start: no card");
}

// ---- criterion 3: the private folder ------------------------------------------------------------------------------------

#[test]
fn c3_the_private_folder_is_0700_with_the_socket_in_it_and_two_apps_have_their_own() {
    let dir = scratch("c3-private");
    let events = root().join("tests/fixtures/stdin-min.events.txt");
    let flags = ["--events", events.to_str().unwrap()];
    let default = server_child::private_dir(None, 1000, 42);
    assert_eq!(default, Path::new("/tmp/machsim-app-1000-42"));
    assert_eq!(
        server_child::private_dir(Some("/run/user/1000".into()), 1000, 42),
        Path::new("/run/user/1000/machsim-app-42")
    );

    let default_socket = machsim_app::default_socket();
    let before = default_socket.exists();
    let mut first = Host::new(Spec {
        dir: dir.join("one"),
        ..spec(&dir, &real_server(), &flags)
    });
    let mut second = Host::new(Spec {
        dir: dir.join("two"),
        ..spec(&dir, &real_server(), &flags)
    });
    first.start();
    second.start();
    for host in [&first, &second] {
        let mode = std::fs::metadata(host.dir()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        assert!(matches!(
            first_message(&host.socket()),
            ServerMessage::Hello { .. }
        ));
        assert!(host.socket().starts_with(host.dir()));
    }
    assert_ne!(first.socket(), second.socket());
    assert_eq!(
        default_socket.exists(),
        before,
        "the default socket is left alone"
    );
}

// ---- criterion 4: the conflicts -----------------------------------------------------------------------------------------

#[test]
fn c4_socket_and_serve_exclude_each_other_in_both_spellings() {
    for args in [
        &["--socket", "a", "--serve"][..],
        &["--serve", "--", "--socket", "b"][..],
    ] {
        let error = parse(args).unwrap_err();
        assert!(error.contains("--socket"), "{error}");
        assert!(error.contains("usage:"), "{error}");
        assert_eq!(error.lines().count(), 1, "one line: {error}");
    }
}

#[test]
fn c4_the_binary_exits_2_with_one_line_and_starts_nothing() {
    for args in [
        &["--socket", "a", "--serve"][..],
        &["--serve", "--", "--socket", "b"][..],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_machsim-app"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(stderr.trim().lines().count(), 1, "{stderr}");
        assert!(
            stderr.contains("--socket") && stderr.contains("usage:"),
            "{stderr}"
        );
    }
}

#[test]
fn c4_flags_after_two_dashes_need_serve_and_the_other_modes_are_told_apart() {
    assert!(parse(&["--", "--events", "x"]).is_err());
    assert_eq!(config_of(&["--socket", "s"]), ServerMode::Attach);
    assert_eq!(config_of(&[]), ServerMode::Offer { server_bin: None });
}

// ---- criteria 5 and 6: the end of the app ------------------------------------------------------------------------------

/// A live server with the stand-in, and a client that started its run, so that a firmware process exists.
fn live_host(dir: &Path) -> (Host, std::os::unix::net::UnixStream) {
    use std::io::{BufRead, BufReader, Write};
    let gcode = root().join("tests/fixtures/long-wait.nc");
    let stand_in = root().join("tests/stand-in/grblhal_stand_in.py");
    let mut host = Host::new(spec(
        dir,
        &real_server(),
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--firmware",
            stand_in.to_str().unwrap(),
        ],
    ));
    host.start();
    let socket = host.socket();
    wait_until("the server listens", 20, || socket.exists());
    let mut stream = std::os::unix::net::UnixStream::connect(&socket).unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.contains("\"Hello\""), "{line}");
    writeln!(
        stream,
        "{}",
        machsim_core::stream::encode_client(&machsim_core::stream::ClientMessage::Start)
    )
    .unwrap();
    let pid = host.pid().unwrap();
    wait_until("the firmware runs", 20, || {
        !reap::descendants(pid).is_empty()
    });
    // Keep reading so that the server never blocks on a full socket.
    std::thread::spawn(move || {
        let mut sink = String::new();
        while reader.read_line(&mut sink).is_ok_and(|n| n > 0) {
            sink.clear();
        }
    });
    (host, stream)
}

fn gone(pid: u32) -> bool {
    !Path::new(&format!("/proc/{pid}")).exists()
}

#[test]
fn c5_closing_the_window_stops_the_server_the_firmware_and_removes_the_folder() {
    let dir = scratch("c5-close");
    let (mut host, _client) = live_host(&dir);
    let server = host.pid().unwrap();
    let tree = reap::descendants(server);
    assert!(!tree.is_empty(), "the stand-in runs");
    let folder = host.dir().to_path_buf();
    let started = Instant::now();
    host.shutdown();
    assert!(
        started.elapsed() < Duration::from_secs(6),
        "{:?}",
        started.elapsed()
    );
    wait_until("server and firmware gone", 1, || {
        gone(server) && tree.iter().all(|pid| gone(*pid))
    });
    assert!(!folder.exists());
}

/// The helper of the SIGKILL test: when `S9KE_HELPER` names a folder, this "app" starts a server there, prints its pid and
/// waits to be killed. Without the variable it does nothing and passes.
#[test]
fn c6_helper_app_that_waits_to_be_killed() {
    let Some(dir) = std::env::var_os("S9KE_HELPER") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let events = root().join("tests/fixtures/stdin-min.events.txt");
    let mut host = Host::new(Spec {
        dir: dir.join(format!("machsim-app-{}", std::process::id())),
        ..spec(
            &dir,
            &real_server(),
            &["--events", events.to_str().unwrap()],
        )
    });
    host.start();
    println!("READY {} {}", host.pid().unwrap(), host.socket().display());
    std::thread::sleep(Duration::from_secs(120));
}

#[test]
fn c6_killing_the_app_with_sigkill_stops_the_server_and_the_next_start_removes_the_folder() {
    use std::io::{BufRead, BufReader};
    // A short name: the socket is `<dir>/machsim-app-<pid>/server.sock` and a Unix socket path holds 107 bytes.
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("k6");
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "server_s9ke::c6_helper_app_that_waits_to_be_killed",
            "--nocapture",
        ])
        .env("S9KE_HELPER", &dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(app.stdout.take().unwrap()).lines();
    let ready = loop {
        let line = lines.next().expect("the helper ended early").unwrap();
        if let Some(rest) = line.strip_prefix("READY ") {
            break rest.to_owned();
        }
    };
    let (pid, socket) = ready.split_once(' ').unwrap();
    let (pid, socket): (u32, PathBuf) = (pid.parse().unwrap(), socket.into());
    assert!(
        socket.as_os_str().len() <= 107,
        "socket path too long for a Unix socket: {}",
        socket.display()
    );
    wait_until("the server listens", 20, || socket.exists());
    assert!(!gone(pid));
    reap::kill_all(&[app.id()]);
    drop(app.wait());
    wait_until("the server stopped after the app was killed", 6, || {
        gone(pid)
    });
    assert!(!socket.exists(), "the server removed its socket file");
    let folder = socket.parent().unwrap().to_path_buf();
    assert!(folder.exists(), "the dead app could not remove its folder");
    server_child::remove_stale(
        std::slice::from_ref(&dir),
        server_child::current_uid(),
        server_child::pid_alive,
    );
    assert!(!folder.exists(), "the next app start removes it");
}

// ---- criterion 7 is a server test (machsim-server/tests/all/lifeline_s9ke.rs) -------------------------------------------

// ---- criterion 8: the log files -----------------------------------------------------------------------------------------

#[test]
fn c8_the_log_folder_and_the_file_name() {
    assert_eq!(
        server_log::log_dir(Some("/state".into()), Some("/home/u".into())).as_deref(),
        Some(Path::new("/state/machsim/logs"))
    );
    assert_eq!(
        server_log::log_dir(None, Some("/home/u".into())).as_deref(),
        Some(Path::new("/home/u/.local/state/machsim/logs"))
    );
    // No shared `/tmp` name: without both variables there is no default folder (the host logs in its private one).
    assert_eq!(server_log::log_dir(None, None), None);
    assert_eq!(server_log::log_dir(Some("".into()), Some("".into())), None);
    let at = std::time::UNIX_EPOCH + Duration::from_secs(1_797_264_153);
    assert_eq!(
        server_log::file_name(at, 41822),
        "server-20261214-160233-41822.log"
    );
}

#[test]
fn c8_the_output_of_the_server_goes_to_a_new_log_file_and_twenty_files_remain() {
    let dir = scratch("c8-logs");
    let logs = dir.join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    for number in 0..25 {
        std::fs::write(
            logs.join(format!("server-20200101-0000{number:02}-1.log")),
            "old",
        )
        .unwrap();
    }
    std::fs::write(logs.join("notes.txt"), "mine").unwrap();
    let bin = script(&dir, "echo out-line; echo err-line >&2");
    let mut host = Host::new(spec(&dir, &bin, &[]));
    host.start();
    polled(&mut host, "the script ends", |host| {
        matches!(host.note, ServerNote::Stopped { .. })
    });
    let mut names: Vec<String> = std::fs::read_dir(&logs)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("server-"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 20, "{names:?}");
    assert_eq!(
        names[0], "server-20200101-000006-1.log",
        "the six oldest went: {names:?}"
    );
    assert!(logs.join("notes.txt").exists(), "other files stay");
    let text = std::fs::read_to_string(host.log_path.as_ref().unwrap()).unwrap();
    assert!(
        text.contains("out-line") && text.contains("err-line"),
        "{text}"
    );
    assert!(host.log_path.as_ref().unwrap().starts_with(&logs));
}

// ---- criterion 9: the tail ---------------------------------------------------------------------------------------------

#[test]
fn c9_the_tail_keeps_the_last_500_of_600_lines_in_order() {
    let mut tail = Tail::default();
    for number in 1..=600 {
        tail.push(format!("line {number}"));
    }
    let lines: Vec<&str> = tail.lines().collect();
    assert_eq!(lines.len(), 500);
    assert_eq!(lines[0], "line 101");
    assert_eq!(lines[499], "line 600");
    assert_eq!(tail.last(), Some("line 600"));
}

#[test]
fn c9_a_server_that_wrote_600_lines_has_the_last_500_in_the_host() {
    let dir = scratch("c9-lines");
    let bin = script(
        &dir,
        "i=1; while [ $i -le 600 ]; do echo \"line $i\"; i=$((i+1)); done",
    );
    let mut host = Host::new(spec(&dir, &bin, &[]));
    host.start();
    polled(&mut host, "the script ends", |host| {
        matches!(host.note, ServerNote::Stopped { .. })
    });
    let lines: Vec<&str> = host.tail.lines().collect();
    assert_eq!(lines.len(), 500);
    assert_eq!((lines[0], lines[499]), ("line 101", "line 600"));
    let file = std::fs::read_to_string(host.log_path.as_ref().unwrap()).unwrap();
    assert_eq!(file.lines().count(), 600, "the file has all of them");
}

// ---- criterion 10: a stopped server and Restart ------------------------------------------------------------------------

#[test]
fn c10_an_exit_code_is_the_chip_the_card_and_restart_starts_the_same_flags_again() {
    let dir = scratch("c10-code");
    let bin = script(
        &dir,
        "echo \"$@\"; echo 'firmware exited early' >&2; exit 1",
    );
    let mut host = Host::new(spec(&dir, &bin, &["--live", "--gcode", "x.nc"]));
    host.start();
    polled(&mut host, "the exit", |host| {
        matches!(host.note, ServerNote::Stopped { .. })
    });
    let ServerNote::Stopped { how, last_line } = host.note.clone() else {
        unreachable!()
    };
    assert_eq!(how, "exit code 1");
    assert_eq!(last_line.as_deref(), Some("firmware exited early"));
    let mut sim = Sim::new(dir.join("s.sock"));
    sim.server = host.note.clone();
    assert_eq!(readout::status(&sim), "Server stopped (exit code 1)");
    assert_eq!(
        server_state::card(&sim),
        Some(Card::Stopped {
            how: "Exit code 1".to_owned(),
            last_line: Some("firmware exited early".to_owned())
        })
    );
    let first_log = host.log_path.clone().unwrap();
    host.restart();
    assert_eq!(host.note, ServerNote::Starting);
    polled(&mut host, "the second exit", |host| {
        matches!(host.note, ServerNote::Stopped { .. })
    });
    let args = host.tail.lines().next().unwrap().to_owned();
    assert_eq!(
        args,
        format!(
            "--socket {} --exit-on-stdin-eof --live --gcode x.nc",
            host.socket().display()
        )
    );
    assert_ne!(
        host.log_path.as_ref().unwrap(),
        &first_log,
        "a new child, a new log file"
    );
}

#[test]
fn c10_a_signal_is_named_and_a_server_that_does_not_answer_in_time_is_stopped_for_the_card() {
    let dir = scratch("c10-signal");
    let bin = script(&dir, "kill -KILL $$");
    let mut host = Host::new(spec(&dir, &bin, &[]));
    host.start();
    polled(&mut host, "the signal", |host| {
        matches!(host.note, ServerNote::Stopped { .. })
    });
    let mut sim = Sim::new(dir.join("s.sock"));
    sim.server = host.note.clone();
    assert_eq!(readout::status(&sim), "Server stopped (signal 9)");

    let slow = script(&dir, "cat > /dev/null");
    let mut late = Host::new(Spec {
        ready_within: Duration::from_millis(300),
        ..spec(&dir, &slow, &[])
    });
    late.start();
    polled(&mut late, "no answer", |host| {
        matches!(host.note, ServerNote::Stopped { .. })
    });
    let ServerNote::Stopped { how, .. } = &late.note else {
        unreachable!()
    };
    assert!(how.starts_with("did not start within"), "{how}");
}

#[test]
fn c10_a_server_killed_by_hand_is_restarted_and_the_app_connects_to_the_new_one() {
    let dir = scratch("c10-restart");
    let events = root().join("tests/fixtures/stdin-min.events.txt");
    let mut host = Host::new(spec(
        &dir,
        &real_server(),
        &["--events", events.to_str().unwrap()],
    ));
    host.start();
    let link = net::spawn(NetConfig {
        socket: host.socket(),
        retry: Duration::from_millis(50),
    });
    let connected = |host: &mut Host| {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            host.poll(false);
            if matches!(
                link.events.recv_timeout(Duration::from_millis(50)),
                Ok(NetEvent::Connected)
            ) {
                return true;
            }
        }
        false
    };
    assert!(connected(&mut host), "connected to the first server");
    let first = host.pid().unwrap();
    reap::kill_all(&[first]);
    polled(&mut host, "the kill", |host| {
        matches!(host.note, ServerNote::Stopped { .. })
    });
    assert_eq!(
        host.note,
        ServerNote::Stopped {
            how: "signal 9".to_owned(),
            last_line: None
        }
    );
    host.restart();
    assert_ne!(host.pid().unwrap(), first);
    assert!(connected(&mut host), "connected to the restarted server");
}

#[test]
fn c10_starting_turns_to_running_when_the_link_is_connected() {
    let dir = scratch("c10-running");
    let bin = script(&dir, "cat > /dev/null");
    let mut host = Host::new(spec(&dir, &bin, &[]));
    host.start();
    host.poll(true);
    assert_eq!(host.note, ServerNote::Running);
    let mut sim = Sim::new(dir.join("s.sock"));
    sim.server = ServerNote::Starting;
    assert_eq!(server_state::card(&sim), Some(Card::Starting));
    sim.connection = Connection::Connected;
    assert_eq!(server_state::card(&sim), None);
}

#[test]
fn c10_the_cards_of_the_no_server_state_depend_on_who_may_start_a_server() {
    let mut sim = Sim::new(PathBuf::from("/run/u/machsim.sock"));
    assert_eq!(
        server_state::card(&sim),
        Some(Card::NoServer { can_start: false }),
        "--socket"
    );
    sim.server = ServerNote::NotStarted;
    assert_eq!(
        server_state::card(&sim),
        Some(Card::NoServer { can_start: true })
    );
    assert!(server_state::card(&sim).unwrap().has_button());
    sim.connection = Connection::Disconnected;
    assert_eq!(
        server_state::card(&sim),
        None,
        "a server that went away is b9zd's Disconnected"
    );
}

// ---- criterion 11: another stream format --------------------------------------------------------------------------------

#[test]
fn c11_the_format_message_names_the_server_binary_when_the_app_started_it() {
    let mut sim = Sim::new(PathBuf::from("/s.sock"));
    sim.connection = Connection::Unsupported {
        found: 5,
        supported: 6,
    };
    let plain = readout::status(&sim);
    assert_eq!(plain, "stream format 5 not supported, this app speaks 6");
    sim.server_bin = Some("/opt/bin/machsim-server".into());
    assert_eq!(
        readout::status(&sim),
        "stream format 5 not supported, this app speaks 6 (server binary /opt/bin/machsim-server)"
    );
}

// ---- criterion 12: the dependencies ------------------------------------------------------------------------------------

#[test]
fn c12_the_app_depends_on_bevy_bevy_egui_and_machsim_core_only() {
    let manifest =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let dependencies: Vec<&str> = manifest
        .split("[dependencies]")
        .nth(1)
        .unwrap()
        .split("\n[")
        .next()
        .unwrap()
        .lines()
        .filter_map(|line| line.split_once('=').map(|(name, _)| name.trim()))
        .collect();
    // `signal-hook` for SIGTERM: spec s9ke adrs.md, "Lead proposals, 2026-12-15" (Scope "Shutdown" needs it).
    assert_eq!(
        dependencies,
        ["bevy", "bevy_egui", "machsim-core", "signal-hook"]
    );
}

// ---- stopping: the lifeline, then the kill ------------------------------------------------------------------------------

#[test]
fn a_server_that_ignores_its_closed_stdin_is_killed_after_the_grace_time() {
    let dir = scratch("stop-kill");
    let bin = script(&dir, "trap '' TERM; sleep 100");
    let log_dir = dir.join("logs");
    let mut child = Started::spawn(&bin, &[], &log_dir).unwrap();
    let pid = child.pid();
    let started = Instant::now();
    child.stop(Duration::from_millis(200));
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(child.exited().is_some());
    reap::kill_all(&reap::descendants(pid));
}

#[test]
fn a_server_that_ends_at_end_of_stdin_is_not_killed() {
    let dir = scratch("stop-eof");
    let bin = script(&dir, "cat > /dev/null; exit 0");
    let mut child = Started::spawn(&bin, &[], &dir.join("logs")).unwrap();
    child.stop(Duration::from_secs(5));
    assert_eq!(child.exited(), Some(server_child::Exit::Code(0)));
}

// ---- review findings: the private folder, the logs, the readiness limit ---------------------------------------------------

#[test]
fn a_private_folder_that_exists_is_taken_only_when_it_is_the_users_own_with_mode_0700() {
    use std::os::unix::fs::DirBuilderExt;
    let dir = scratch("ensure");
    let uid = server_child::current_uid();
    let fresh = dir.join("fresh");
    server_child::ensure_private_dir(&fresh, uid).unwrap();
    assert_eq!(
        std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o7777,
        0o700
    );
    server_child::ensure_private_dir(&fresh, uid).expect("our own folder is taken again");

    let open = dir.join("open");
    std::fs::DirBuilder::new()
        .mode(0o777)
        .create(&open)
        .unwrap();
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
    let error = server_child::ensure_private_dir(&open, uid).unwrap_err();
    assert_eq!(
        error.kind(),
        std::io::ErrorKind::PermissionDenied,
        "{error}"
    );

    let link = dir.join("link");
    std::os::unix::fs::symlink(&fresh, &link).unwrap();
    assert!(
        server_child::ensure_private_dir(&link, uid).is_err(),
        "a link"
    );

    // Somebody else's folder: the same check with another uid.
    assert!(server_child::ensure_private_dir(&fresh, uid + 1).is_err());
}

#[test]
fn a_prepared_folder_is_not_used_by_the_host_and_not_removed() {
    use std::os::unix::fs::DirBuilderExt;
    let dir = scratch("prepared");
    let bin = script(&dir, "cat > /dev/null");
    let prepared = dir.join("app");
    std::fs::DirBuilder::new()
        .mode(0o777)
        .create(&prepared)
        .unwrap();
    std::fs::set_permissions(&prepared, std::fs::Permissions::from_mode(0o777)).unwrap();
    let mut host = Host::new(spec(&dir, &bin, &[]));
    host.start();
    assert!(
        host.pid().is_none(),
        "no child in a folder of unknown safety"
    );
    let ServerNote::Stopped { how, .. } = &host.note else {
        panic!("{:?}", host.note)
    };
    assert!(how.starts_with("could not start"), "{how}");
    host.shutdown();
    drop(host);
    assert!(prepared.exists(), "a folder the host did not make stays");
}

#[test]
fn a_start_that_fails_has_no_log_path_of_the_child_before() {
    use std::os::unix::fs::DirBuilderExt;
    let dir = scratch("nolog");
    let bin = script(&dir, "cat > /dev/null");
    let mut host = Host::new(spec(&dir, &bin, &[]));
    host.start();
    assert!(host.log_path.is_some(), "the first child has a log");
    host.shutdown();
    // The folder is now somebody else's, so the next start fails before it spawns anything.
    std::fs::DirBuilder::new()
        .mode(0o777)
        .create(host.dir())
        .unwrap();
    std::fs::set_permissions(host.dir(), std::fs::Permissions::from_mode(0o777)).unwrap();
    host.start();
    assert!(
        matches!(host.note, ServerNote::Stopped { .. }),
        "{:?}",
        host.note
    );
    assert!(host.log_path.is_none(), "{:?}", host.log_path);
}

#[test]
fn a_restart_with_the_binary_gone_has_no_log_path_of_the_child_before() {
    let dir = scratch("gonebin");
    let bin = script(&dir, "cat > /dev/null");
    let mut host = Host::new(spec(&dir, &bin, &[]));
    host.start();
    assert!(host.log_path.is_some(), "the first child has a log");
    host.shutdown();
    std::fs::remove_file(&bin).unwrap();
    host.start();
    assert!(
        matches!(host.note, ServerNote::Missing(_)),
        "{:?}",
        host.note
    );
    assert!(host.log_path.is_none(), "{:?}", host.log_path);
}

#[test]
fn the_log_file_is_private_and_so_is_the_folder_made_for_it() {
    let dir = scratch("logmode");
    let logs = dir.join("logs");
    let bin = script(&dir, "echo hi");
    let mut child = Started::spawn(&bin, &[], &logs).unwrap();
    assert_eq!(
        std::fs::metadata(&child.log_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        std::fs::metadata(&logs).unwrap().permissions().mode() & 0o777,
        0o700
    );
    child.stop(Duration::from_secs(5));
}

#[test]
fn a_server_that_does_not_answer_in_time_is_killed_so_the_card_is_true() {
    let dir = scratch("late");
    let slow = script(&dir, "cat > /dev/null");
    let mut host = Host::new(Spec {
        ready_within: Duration::from_millis(300),
        ..spec(&dir, &slow, &[])
    });
    host.start();
    let pid = host.pid().unwrap();
    polled(&mut host, "no answer", |host| {
        matches!(host.note, ServerNote::Stopped { .. })
    });
    assert!(host.pid().is_none());
    assert!(
        !Path::new(&format!("/proc/{pid}")).exists(),
        "the child is gone, not running behind a Stopped card"
    );
}
