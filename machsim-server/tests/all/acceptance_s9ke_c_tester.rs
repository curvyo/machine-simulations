//! Acceptance tests of spec s9ke part C on the server (criteria 38, 39, 41 and 42, and the switch of a sender run's
//! port of the dated notes): a `Configure` or an `Open` on a live setup, a sender run keeping its port, a switch during a
//! hold, two quick switches, and the nightly switch from grblHAL to LinuxCNC. Black box: the wire is the stream as JSON
//! (`t` tags, stream format 18). Written from the specification before the implementation was read.

use std::time::{Duration, Instant};

use machsim_core::stream::{ClientMessage, ControllerId, Pace};

use crate::support::{Server, fixture, root};
use crate::tester_2vw2_support::{Srv, Tx, free_port, hobby_args, start as start_live};

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// The path of a program of `tests/fixtures`, as the command line takes it.
fn gcode(name: &str) -> String {
    fixture(name).to_str().unwrap().to_owned()
}

/// A `Configure` that names only the machine (a file name or `db:<id>`).
fn configure(machine: &str) -> ClientMessage {
    ClientMessage::Configure {
        machine: Some(machine.to_owned()),
        tools: None,
        material: None,
        job: None,
    }
}

/// A live run of `hobby-router` on the grblHAL stand-in, started by hand with its run flags and the socket of the test.
fn live_hobby(name: &str, program: &str) -> Srv {
    let program = gcode(program);
    start_live(
        name,
        &[
            "--machine",
            "hobby-router",
            "--tools",
            "hobby-tools",
            "--gcode",
            program.as_str(),
        ],
    )
}

/// Polls `ok` for up to `wait`; true when it held.
fn settle(wait: Duration, mut ok: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + wait;
    loop {
        if ok() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

// ---- 38: one Configure on a live setup ---------------------------------------------------------------------------------------

/// Criterion 38 (and 95sn 21's part): a live run in setup gets the new machine by one `Configure`, its job values are kept,
/// the answer is a `Hello` with the new config, then `LiveState setup`, and the stream stays format 18. The server is
/// started by hand with its run flags and `--socket` (the test's own socket).
#[test]
fn c38_a_configure_on_a_live_setup_gives_the_new_machine_and_keeps_the_job() {
    let srv = live_hobby("s9c38", "grblhal-3axis.nc");
    let mut st = srv.stream();
    let before = st.hello();
    assert_eq!(before["format_version"], 18, "the stream stays format 18");
    assert_eq!(before["config"]["machine"], "hobby-router");
    st.send(&configure("atc-router"));
    let after = st
        .find(secs(30), |v| v["t"] == "Hello")
        .expect("a Hello answers the Configure");
    assert_eq!(after["config"]["machine"], "atc-router");
    for key in ["x", "y", "width", "length", "thickness"] {
        assert_eq!(
            after["job"]["values"]["stock"][key], before["job"]["values"]["stock"][key],
            "the stock {key} of the job is kept by a machine switch"
        );
    }
    assert_eq!(
        after["job"]["values"]["tools"], before["job"]["values"]["tools"],
        "the tool library of the job is kept"
    );
    let state = st
        .find(secs(30), |v| v["t"] == "LiveState")
        .expect("LiveState follows the Hello");
    assert_eq!(state["state"], "setup");
}

/// Criterion 39 (server half): an `Open` that changes only the pace and sends no job keeps the job values and the
/// machine; the new `Hello` carries the pace.
#[test]
fn c39_an_open_without_job_keeps_the_job_and_carries_the_new_pace() {
    let srv = live_hobby("s9c39", "grblhal-3axis.nc");
    let mut st = srv.stream();
    let before = st.hello();
    st.send(&ClientMessage::Open {
        machine: "hobby-router".to_owned(),
        controller: Some(ControllerId::Grblhal),
        program: Some("grblhal-3axis.nc".to_owned()),
        recording: None,
        sender: None,
        pace: Some(Pace::Fast),
        job: None,
        tools: None,
    });
    let after = st
        .find(secs(30), |v| v["t"] == "Hello")
        .expect("a Hello answers the Open");
    assert_eq!(after["run"]["pace"], "fast", "the new pace: {after}");
    assert_eq!(after["config"]["machine"], "hobby-router");
    assert_eq!(after["job"]["values"], before["job"]["values"], "job kept");
}

/// Criterion 38 with two quick switches: both `Configure`s are answered in order; the last `Hello` names the second
/// machine, and the server stays up.
#[test]
fn c38_two_quick_switches_end_on_the_second_machine() {
    let srv = live_hobby("s9c2q", "grblhal-3axis.nc");
    let mut st = srv.stream();
    st.hello();
    st.send(&configure("atc-router"));
    st.send(&configure("probe-router"));
    let messages = st.collect(secs(20));
    let hellos: Vec<_> = messages.iter().filter(|v| v["t"] == "Hello").collect();
    let last = hellos
        .last()
        .unwrap_or_else(|| panic!("no Hello answered the switches: {messages:?}"));
    assert_eq!(
        last["config"]["machine"], "probe-router",
        "the second switch wins; answers: {messages:?}"
    );
    assert!(srv.children().len() <= 1, "one firmware at most");
}

// ---- 42 and the switch during a start or a hold -------------------------------------------------------------------------------

/// A switch sent while the firmware starts (Start and Configure in one breath). A run that is running is not switched
/// under the customer (criterion 41's refusal): the answer is `Error running` or, if the start had not begun, a `Hello`
/// with the new machine; either way at most one firmware process of the server is left.
#[test]
fn switch_while_the_firmware_starts_leaves_one_firmware() {
    let srv = live_hobby("s9cfs", "grblhal-3axis.nc");
    let mut st = srv.stream();
    st.hello();
    st.send(&ClientMessage::Start);
    st.send(&configure("atc-router"));
    let answer = st
        .find(secs(30), |v| v["t"] == "Hello" || v["t"] == "Error")
        .expect("the server answers the switch");
    if answer["t"] == "Hello" {
        assert_eq!(answer["config"]["machine"], "atc-router");
    } else {
        assert_eq!(
            answer["code"], "running",
            "a running run refuses a switch: {answer}"
        );
    }
    assert!(
        settle(secs(10), || srv.children().len() <= 1),
        "at most one firmware child after the switch: {:?}",
        srv.children()
    );
}

/// A switch during a tool change hold (the M0 program holds): the server does not switch under the hold silently. Its
/// answer is a `Hello` with the new machine, or an `Error` (`running` as for `Open`); either way the server stays up.
#[test]
fn switch_during_a_hold_is_answered_and_the_server_stays_up() {
    let srv = live_hobby("s9chold", "m0-change.nc");
    let mut st = srv.stream();
    st.hello();
    st.send(&ClientMessage::Start);
    let held = st.find(secs(60), |v| v["t"] == "LiveState" && v["state"] == "held");
    assert!(held.is_some(), "the M0 program holds the run");
    st.send(&configure("atc-router"));
    let answer = st
        .find(secs(30), |v| v["t"] == "Hello" || v["t"] == "Error")
        .expect("the server answers the switch during the hold");
    if answer["t"] == "Hello" {
        assert_eq!(answer["config"]["machine"], "atc-router");
    } else {
        assert_eq!(
            answer["code"], "running",
            "a hold refuses like Open: {answer}"
        );
    }
    assert!(srv.children().len() <= 1);
}

// ---- switch from sender mode with a sender connected --------------------------------------------------------------------------

/// A sender run keeps its port over a machine switch: the new `Hello` names the same `sender.tcp` address and a sender can
/// connect to it again. The connected sender itself is disconnected: the switch restarts the firmware and a power-off
/// closes the TCP senders (2vw2 criterion 14); the ports stay bound (the s9ke part C dated note says so).
#[test]
fn a_switch_from_sender_mode_keeps_the_port_and_the_sender_can_reconnect() {
    let tcp = format!("127.0.0.1:{}", free_port());
    let srv_args = hobby_args(&tcp);
    let srv = start_live("s9csnd", &srv_args);
    let address = srv.tcp_line();
    let mut sender = Tx::connect(&address);
    let mut st = srv.stream();
    let before = st.hello();
    assert_eq!(
        before["sender"]["tcp"],
        address.as_str(),
        "the run holds the address"
    );
    st.send(&configure("atc-router"));
    let after = st
        .find(secs(30), |v| v["t"] == "Hello")
        .expect("a Hello answers the Configure");
    assert_eq!(after["config"]["machine"], "atc-router");
    assert_eq!(
        after["sender"]["tcp"],
        address.as_str(),
        "the switch keeps the port"
    );
    // The firmware's power-off disconnects the sender (2vw2 criterion 14); the bound port takes it again.
    assert!(
        sender.closed_within(secs(5)),
        "the sender of the old firmware is disconnected"
    );
    drop(Tx::connect(&address));
    srv.signal("TERM");
}

// ---- the refused switch keeps the old run (recorded) ---------------------------------------------------------------------------

/// An `Open` that names a recording the server does not have is refused with `Error open`; the old run is unchanged: its
/// next `Play` gives positions and no new `Hello` comes.
#[test]
fn an_open_the_server_refuses_keeps_the_old_run() {
    let dir = crate::support::scratch("s9cref");
    let config = root().join("config");
    let events = fixture("3axis-lines.events.txt.gz");
    let mut srv = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
        ],
    );
    let mut client = srv.connect();
    assert!(matches!(
        client.read(),
        machsim_core::stream::ServerMessage::Hello { .. }
    ));
    client.send(&ClientMessage::Open {
        machine: "atc-router".to_owned(),
        controller: None,
        program: None,
        recording: Some("no-such.events.txt.gz".to_owned()),
        sender: None,
        pace: None,
        job: None,
        tools: None,
    });
    let mut refused = false;
    let mut seen = Vec::new();
    for _ in 0..400 {
        let next = client.read_within(secs(5));
        seen.push(format!("{next:?}").chars().take(80).collect::<String>());
        match next {
            Some(machsim_core::stream::ServerMessage::Error {
                code: machsim_core::stream::ErrorCode::Open,
                ..
            }) => {
                refused = true;
                break;
            }
            Some(_) => {}
            None => break,
        }
    }
    assert!(
        refused,
        "Error open for the unknown recording; messages: {seen:?}"
    );
    client.max_and_play();
    let mut positions = 0;
    for _ in 0..200 {
        match client.read_within(secs(5)) {
            Some(machsim_core::stream::ServerMessage::Position { .. }) => {
                positions += 1;
                if positions >= 3 {
                    break;
                }
            }
            Some(machsim_core::stream::ServerMessage::Hello { .. }) => {
                panic!("a refused Open must not send a new Hello")
            }
            Some(_) => {}
            None => break,
        }
    }
    assert!(
        positions >= 3,
        "the old run plays on: {positions} positions"
    );
}

/// Nightly (LinuxCNC built): a switch from grblHAL to LinuxCNC on a live run in setup. The idle server takes the grblHAL
/// setup, then an `Open` with LinuxCNC; the `Hello` names LinuxCNC; Start runs the program with positions.
#[test]
#[ignore = "needs a built LinuxCNC and grblHAL simulator: run with --run-ignored only"]
fn c42_a_switch_from_grblhal_to_linuxcnc_on_a_live_setup_runs_on_linuxcnc() {
    let config = root().join("config");
    let mut srv = Server::start(
        &crate::support::scratch("s9c42"),
        &["--config", config.to_str().unwrap()],
    );
    let mut client = srv.connect();
    assert!(matches!(
        client.read(),
        machsim_core::stream::ServerMessage::Hello { .. }
    ));
    let open = |controller| ClientMessage::Open {
        machine: "hobby-router".to_owned(),
        controller: Some(controller),
        program: Some("grblhal-3axis.nc".to_owned()),
        recording: None,
        sender: None,
        pace: None,
        job: None,
        tools: None,
    };
    client.send(&open(ControllerId::Grblhal));
    let setup = wait_hello(&mut client, "grblhal", 120);
    assert!(setup, "the grblHAL setup is up");
    client.send(&open(ControllerId::Linuxcnc));
    assert!(
        wait_hello(&mut client, "linuxcnc", 120),
        "the Hello names LinuxCNC after the switch"
    );
    client.send(&ClientMessage::Start);
    let mut positions = 0;
    let end = Instant::now() + secs(120);
    while Instant::now() < end && positions < 3 {
        if let Some(machsim_core::stream::ServerMessage::Position { .. }) =
            client.read_within(secs(5))
        {
            positions += 1;
        }
    }
    assert!(
        positions >= 3,
        "LinuxCNC runs the program: {positions} positions"
    );
}

/// Waits for a `Hello` whose run names `controller` (`grblhal` or `linuxcnc`), up to `wait_s` seconds.
fn wait_hello(client: &mut crate::support::Client, controller: &str, wait_s: u64) -> bool {
    let end = Instant::now() + secs(wait_s);
    while Instant::now() < end {
        if let Some(machsim_core::stream::ServerMessage::Hello { run: Some(run), .. }) =
            client.read_within(secs(5))
            && format!("{:?}", run.controller)
                .to_lowercase()
                .contains(controller)
        {
            return true;
        }
    }
    false
}
