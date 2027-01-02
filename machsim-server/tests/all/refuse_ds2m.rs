//! Spec ds2m part A, criterion 12 for the server: a machine with a stall limit and a controller that is not grblHAL is refused
//! with one line naming the key and the controller, and no firmware starts. The refusal comes before the firmware is looked for,
//! so the idle server of these tests never starts one.

use std::time::Duration;

use machsim_core::stream::{ErrorCode, ServerMessage};
use serde_json::json;

use super::acceptance_s9ke_b::{Idle, config_copy, connect_hello, hello_or_error, send};
use super::support::{root, scratch};
use super::switch_s9ke_c::{answer, configure, fluidnc_run};
use super::tester_2vw2_support::of_type;

/// The line `machsim-ctl` prints for the same machine and controller.
const LINE: &str =
    "the machine key `max_rate` (lost steps) needs --controller grblhal, not fluidnc";

fn model_file() -> std::path::PathBuf {
    root().join("tests/fixtures/lost-steps-config/machines/model.toml")
}

/// An idle server whose config also has the fixture machine `model` (`max_rate` on X and Y).
fn idle_with_model(name: &str) -> Idle {
    let dir = scratch(name);
    let config = config_copy(&dir);
    std::fs::copy(model_file(), config.join("machines/model.toml")).unwrap();
    // `--controller` gives `--firmware` (the stand-in) to FluidNC: an `Open` is then not refused for a FluidNC that is not
    // built, as on the CI runner, before the machine is looked at.
    Idle::spawn(&dir, &config, &["--controller", "fluidnc"])
}

#[test]
fn c12_opened_runs_of_a_model_machine_on_another_controller_are_refused() {
    let opens = [
        (
            "sender",
            json!({"t": "Open", "machine": "model", "controller": "fluidnc", "sender": {"tcp": "127.0.0.1:0", "pty": false}}),
        ),
        (
            "program",
            json!({"t": "Open", "machine": "model", "controller": "fluidnc", "program": "plate-at-job.nc"}),
        ),
    ];
    for (label, open) in opens {
        let idle = idle_with_model(&format!("ds2m-c12-{label}"));
        let mut s = idle.stream();
        connect_hello(&mut s);
        send(&mut s, &open);
        let answer = hello_or_error(&mut s);
        assert_eq!(answer["t"], "Error", "{label}: {answer}");
        let text = answer["text"].as_str().unwrap_or_default();
        assert!(text.ends_with(LINE), "{label}: {text}");
        assert!(
            of_type(&s.collect(Duration::from_secs(1)), "Hello").is_empty(),
            "{label}: a Hello followed the refusal"
        );
        assert!(
            idle.children().is_empty(),
            "{label}: a firmware process was started"
        );
    }
}

#[test]
fn c12_a_live_run_of_a_model_machine_on_another_controller_ends_with_the_line() {
    let dir = scratch("ds2m-c12-run");
    let config = config_copy(&dir);
    std::fs::copy(model_file(), config.join("machines/model.toml")).unwrap();
    let program = dir.join("program.nc");
    std::fs::write(&program, "G21\nG0 X1\n").unwrap();
    let mut server = Idle::spawn(
        &dir,
        &config,
        &[
            "--live",
            "--gcode",
            program.to_str().unwrap(),
            "--controller",
            "fluidnc",
            "--machine",
            "model",
        ],
    );
    let status = server.exit_within(Duration::from_secs(20));
    let stderr = server.stderr();
    assert!(status.is_some_and(|status| !status.success()), "{stderr}");
    assert!(stderr.contains(LINE), "{stderr}");
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
}

#[test]
fn c12_a_live_switch_to_a_model_machine_on_another_controller_is_refused() {
    let (_server, mut client) = fluidnc_run("ds2m-c12-switch");
    // `fluidnc_run` serves its own copy of the config: the model machine is added to it after the start.
    let added = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("srv-ds2m-c12-switch/config/machines/model.toml");
    std::fs::copy(model_file(), added).unwrap();
    client.send(&configure("model"));
    let ServerMessage::Error { code, text } = answer(&mut client) else {
        panic!("a Hello followed: the switch was not refused")
    };
    assert_eq!(code, ErrorCode::Config);
    assert_eq!(text, LINE);
}
