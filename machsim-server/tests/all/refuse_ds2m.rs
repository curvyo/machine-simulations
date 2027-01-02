//! Spec ds2m part A, criterion 12 for the server: a machine with a stall limit and a controller that is not grblHAL is refused
//! with one line naming the key and the controller, and no firmware starts. The refusal comes before the firmware is looked for,
//! so the idle server of these tests never starts one.

use std::time::Duration;

use serde_json::json;

use super::acceptance_s9ke_b::{Idle, config_copy, connect_hello, hello_or_error, send};
use super::support::{root, scratch};
use super::tester_2vw2_support::of_type;

/// An idle server whose config also has the fixture machine `model` (`max_rate` on X and Y).
fn idle_with_model(name: &str) -> Idle {
    let dir = scratch(name);
    let config = config_copy(&dir);
    std::fs::copy(
        root().join("tests/fixtures/lost-steps-config/machines/model.toml"),
        config.join("machines/model.toml"),
    )
    .unwrap();
    Idle::spawn(&dir, &config, &[])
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
        assert!(
            text.contains("`max_rate`") && text.contains("fluidnc"),
            "{label}: {text}"
        );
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
