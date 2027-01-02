//! Spec zr2q part A-i for the server: a live Start sends 0xA3 before `~` for `$341=3` and the setter's `G10 L2 P9` line after
//! the settings, refuses `$341` 1 and 2 for a program, and the stand-in logs the bytes it was sent.

use machsim_core::stream::{ClientMessage, ErrorCode, ServerMessage};

use crate::support::{Server, root, scratch, stand_in};

/// A live run of `tests/fixtures/tool-change-mode3.nc` on the stand-in with the scenario of the demo and `extra` flags.
fn live(name: &str, extra: &[&str]) -> Server {
    let dir = scratch(name);
    let scenario = root().join("tests/fixtures/scenarios/tool-change-mode3.toml");
    let gcode = root().join("tests/fixtures/tool-change-mode3.nc");
    let firmware = stand_in();
    let mut args = vec![
        "--live",
        "--scenario",
        scenario.to_str().unwrap(),
        "--gcode",
        gcode.to_str().unwrap(),
        "--firmware",
        firmware.to_str().unwrap(),
    ];
    args.extend(extra);
    Server::start(&dir, &args)
}

/// A file the stand-in of the first run of this server wrote next to its events.
fn logged(server: &Server, suffix: &str) -> Vec<String> {
    let file = std::env::temp_dir()
        .join(format!("machsim-server-{}-1", server.child.id()))
        .join(format!("events.txt{suffix}"));
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn c06_c07_a_live_start_with_mode_3_sends_g59_3_and_0xa3_before_the_tilde() {
    let mut server = live("zr2q-a1-mode3", &[]);
    let mut client = server.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    client.send(&ClientMessage::Start);
    loop {
        if matches!(client.read(), ServerMessage::Ended { .. }) {
            break;
        }
    }
    assert_eq!(logged(&server, ".realtime"), ["0xA3", "~"]);
    let received = logged(&server, ".received");
    let at = |text: &str| received.iter().position(|line| line == text).unwrap();
    assert!(at("$341=0") < at("$341=3"));
    assert!(at("$341=3") < at("G10 L2 P9 X250.000 Y150.000 Z-40.000"));
    assert!(at("G10 L2 P9 X250.000 Y150.000 Z-40.000") < at("N4 G90 G0 X100 Y60 Z-20"));
}

#[test]
fn c06_c07_a_live_start_with_mode_0_sends_the_tilde_alone_and_no_g59_3_line() {
    let mut server = live("zr2q-a1-mode0", &["--setup", "$341=0"]);
    let mut client = server.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    client.send(&ClientMessage::Start);
    loop {
        if matches!(client.read(), ServerMessage::Ended { .. }) {
            break;
        }
    }
    assert_eq!(logged(&server, ".realtime"), ["~"]);
    assert!(
        logged(&server, ".received")
            .iter()
            .all(|line| !line.starts_with("G10 L2 P9"))
    );
}

#[test]
fn c07_a_live_start_with_the_manual_touch_off_modes_is_refused_in_one_line() {
    for mode in ["$341=1", "$341=2"] {
        let mut server = live(
            &format!("zr2q-a1-refused-{}", &mode[1..]),
            &["--setup", mode],
        );
        let mut client = server.connect();
        assert!(matches!(client.read(), ServerMessage::Hello { .. }));
        client.send(&ClientMessage::Start);
        loop {
            if let ServerMessage::Error { code, text, .. } = client.read() {
                assert_eq!(code, ErrorCode::Config);
                assert!(text.contains(mode) && text.contains("$TPW"), "{text}");
                assert_eq!(text.lines().count(), 1, "{text}");
                break;
            }
        }
        // Nothing started: the firmware never ran.
        assert!(logged(&server, ".received").is_empty(), "{mode}");
    }
}

/// The server's output when it refuses to start with `settings` on the machine `machine` of the shipped config.
fn refused_at_load(name: &str, machine: &str, settings: &str) -> (String, String) {
    let dir = scratch(name);
    let scenario = dir.join("s.toml");
    let text = format!(
        "format_version = 1\nconfig = \"{}\"\nmachine = \"{machine}\"\nsettings = [{settings}]\n",
        root().join("config").display()
    );
    std::fs::write(&scenario, &text).unwrap();
    let gcode = root().join("tests/fixtures/tool-change-mode3.nc");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .args(["--live", "--scenario"])
        .arg(&scenario)
        .arg("--gcode")
        .arg(gcode)
        .arg("--socket")
        .arg(dir.join("t.sock"))
        .current_dir(root())
        .output()
        .unwrap();
    assert!(!out.status.success(), "the server started");
    (
        String::from_utf8_lossy(&out.stderr).into_owned(),
        scenario.display().to_string(),
    )
}

/// Criterion 6 and 8: the load fails naming the `$341` setting's file, line and column (and the machine), not only at `Start`.
#[test]
fn c06_c08_a_mode_the_machine_file_cannot_serve_fails_at_load_naming_the_setting() {
    // A machine without a tool setter, and a magazine without a macro.
    for (machine, key) in [("limits-router", "tool_setter"), ("atc-router", "magazine")] {
        let (stderr, scenario) = refused_at_load(
            &format!("zr2q-a1-load-{machine}"),
            machine,
            "\"$22=9\", \"$341=3\"",
        );
        let line = 4;
        let column = "settings = [\"$22=9\", ".len() + 1;
        assert!(
            stderr.contains(&format!("{scenario}:{line}:{column}")),
            "{machine} ({key}): {stderr}"
        );
        assert!(stderr.contains("$341=3"), "{stderr}");
        assert!(stderr.contains(machine), "{stderr}");
    }
}

// ----------------------------------------------------------------------------------------------- spec zr2q part A-iii

#[test]
fn c16_a_live_run_in_mode_3_reads_the_w_lines_of_the_stand_in_and_ends_as_before() {
    let mut server = live("zr2q-a3-live", &[]);
    let mut client = server.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    client.send(&ClientMessage::Start);
    loop {
        match client.read() {
            ServerMessage::Ended { .. } => break,
            ServerMessage::Error { text, .. } => panic!("the live run failed: {text}"),
            _ => {}
        }
    }
    // The stand-in wrote the `[MSG:]` of `$H` as a `W` line (mode 3), and the server's follower of the file went past it.
    assert!(logged(&server, "").iter().any(|line| line.ends_with(" W ")));
}

#[test]
fn c16_a_recording_with_w_lines_plays_to_its_end_and_the_stream_stays_at_format_18() {
    let mut server = Server::recorded(
        &scratch("zr2q-a3-recorded"),
        "tool-change-mode3.events.txt.gz",
    );
    let mut client = server.connect();
    let ServerMessage::Hello { format_version, .. } = client.read() else {
        panic!("the first message is not Hello");
    };
    // The stream does not carry messages (nothing in the app shows them): its version is the one of part A-ii.
    assert_eq!(format_version, 18);
    client.max_and_play();
    let messages = client.until_ended();
    assert!(
        messages
            .iter()
            .any(|message| matches!(message, ServerMessage::Tool { tool, .. } if tool.0 == 2)),
        "the change to T2 is in the stream"
    );
}

/// Spec zr2q part B (criteria 18, 19): a live Start of a macro changer sends no `$341` (not the server's own `$341=0` either), the
/// rack's parameter lines after the settings and before the program, and a `$341` of the setup is refused at load.
#[test]
fn part_b_a_live_start_of_a_macro_changer_sends_the_parameter_lines_and_no_341() {
    let dir = scratch("zr2q-b-macro");
    let scenario = root().join("tests/fixtures/scenarios/tool-change-macro.toml");
    let gcode = root().join("tests/fixtures/tool-change-macro.nc");
    let firmware = stand_in();
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--scenario",
            scenario.to_str().unwrap(),
            "--gcode",
            gcode.to_str().unwrap(),
            "--firmware",
            firmware.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    client.send(&ClientMessage::Start);
    loop {
        if matches!(client.read(), ServerMessage::Ended { .. }) {
            break;
        }
    }
    let received = logged(&server, ".received");
    assert!(
        received.iter().all(|line| !line.starts_with("$341")),
        "{received:?}"
    );
    let first = received
        .iter()
        .position(|line| line == "#<_tc_rack_x>=150")
        .unwrap();
    assert_eq!(
        received[first..first + 10],
        [
            "#<_tc_rack_x>=150",
            "#<_tc_rack_y>=380",
            "#<_tc_rack_z>=0",
            "#<_tc_pitch>=50",
            "#1001=1",
            "#1002=2",
            "#1003=3",
            "#1004=4",
            "#1005=5",
            "#1006=6"
        ]
    );
    assert!(received[first + 10].starts_with("N1 "), "{received:?}");
}

#[test]
fn part_b_a_341_on_a_macro_changer_is_refused_at_load_and_starts_nothing() {
    let scenario = root().join("tests/fixtures/scenarios/tool-change-macro.toml");
    let gcode = root().join("tests/fixtures/tool-change-macro.nc");
    let dir = scratch("zr2q-b-341");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .args(["--live", "--scenario", scenario.to_str().unwrap()])
        .args(["--gcode", gcode.to_str().unwrap(), "--setup", "$341=3"])
        .arg("--socket")
        .arg(dir.join("s.sock"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(
        text.contains("--setup $341=3") && text.contains("macro") && text.contains("atc-router"),
        "{text}"
    );
    assert!(!dir.join("s.sock").exists(), "nothing was started");
}

/// The parameter lines come from the magazine in force, not the machine file's: the customer's slot edits reach the firmware,
/// so the macro goes where the scene and the stream say a tool is.
#[test]
fn review_a_live_start_sends_the_slots_the_customer_assigned() {
    let dir = scratch("zr2q-b-edited-slots");
    let scenario = root().join("tests/fixtures/scenarios/tool-change-macro.toml");
    let gcode = root().join("tests/fixtures/tool-change-macro.nc");
    let firmware = stand_in();
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--scenario",
            scenario.to_str().unwrap(),
            "--gcode",
            gcode.to_str().unwrap(),
            "--firmware",
            firmware.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    let slot = |slot, tool| machsim_core::changer::Slot {
        slot,
        tool: machsim_core::ToolNumber(tool),
    };
    client.send(&ClientMessage::SetSlots {
        slots: vec![slot(2, 5), slot(5, 2)],
    });
    loop {
        if matches!(client.read(), ServerMessage::Hello { .. }) {
            break;
        }
    }
    client.send(&ClientMessage::Start);
    loop {
        if matches!(client.read(), ServerMessage::Ended { .. }) {
            break;
        }
    }
    let received = logged(&server, ".received");
    assert!(
        received.iter().any(|line| line == "#1002=5"),
        "{received:?}"
    );
    assert!(
        received.iter().any(|line| line == "#1005=2"),
        "{received:?}"
    );
}

/// A `macro` machine on another controller is refused at load, in one line, as `machsim-ctl` does.
#[test]
fn review_a_macro_machine_on_another_controller_is_refused_at_load() {
    let scenario = root().join("tests/fixtures/scenarios/tool-change-macro.toml");
    let gcode = root().join("tests/fixtures/tool-change-macro.nc");
    for controller in ["fluidnc", "linuxcnc", "g2core"] {
        let dir = scratch("zr2q-b-other-controller");
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_machsim-server"))
            .args(["--live", "--controller", controller])
            .args(["--scenario", scenario.to_str().unwrap()])
            .args(["--gcode", gcode.to_str().unwrap()])
            .arg("--socket")
            .arg(dir.join("s.sock"))
            .output()
            .unwrap();
        assert!(!output.status.success(), "{controller} was accepted");
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(
            text.contains("`macro` is a grblHAL tool changer"),
            "{controller}: {text}"
        );
        assert!(!dir.join("s.sock").exists(), "{controller}: started");
    }
}
