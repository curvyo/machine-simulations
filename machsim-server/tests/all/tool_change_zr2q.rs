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
